//! La conversation avec un joueur : mêmes demandes et mêmes réponses que l'ancien serveur (net.gd, « comptes : serveur »),
//! plus la liste des serveurs de jeu et le ticket pour y entrer.
use crate::{comptes::{self, Compte}, courrier::{Courrier, Envoi}, serveurs::Serveur};
use anyhow::{Context, Result};
use axum::extract::ws::{Message, WebSocket};
use commun::{dico, langue::{LANGUES, Textes, m}, lien::{Debit, Entrees, Ordre, message, suivant}, noms::Noms, ticket::{Permis, Ticket}, variant::V};
use regex::Regex;
use sqlx::PgPool;
use std::{collections::HashMap, sync::{Arc, LazyLock, Mutex}, time::{Duration, Instant}};
use tracing::{debug, warn};

pub struct General {
    pub base: PgPool,
    pub textes: Textes,
    pub noms: Noms,
    pub courrier: Courrier,
    pub serveurs: Vec<Arc<Serveur>>,
    pub limites: Limites,
    pub entrees: Arc<Entrees>,
}

/// Combien de fois une adresse a fait une chose dans les dix dernières minutes. Une classe entière peut partager la même adresse.
#[derive(Default)]
pub struct Limites(Mutex<HashMap<Fait, (u32, Instant)>>);
/// Quoi, et l'adresse de qui.
type Fait = (&'static str, String);

impl Limites {
    /// Compte une fois de plus ; false au-delà de « max ».
    fn encore(&self, quoi: &'static str, qui: &str, max: u32) -> bool {
        let mut l = self.0.lock().unwrap();
        if l.len() > 10_000 { l.retain(|_, (_, t)| t.elapsed() < DIX_MINUTES) }
        let (n, t) = l.entry((quoi, qui.to_owned())).or_insert((0, Instant::now()));
        if t.elapsed() >= DIX_MINUTES { (*n, *t) = (0, Instant::now()) }
        *n += 1;
        *n <= max
    }
    fn trop(&self, quoi: &'static str, qui: &str, max: u32) -> bool {
        self.0.lock().unwrap().get(&(quoi, qui.to_owned())).is_some_and(|(n, t)| *n >= max && t.elapsed() < DIX_MINUTES)
    }
}

const DIX_MINUTES: Duration = Duration::from_secs(600);
const RATES_MAX: u32 = 100;
const COURRIERS_MAX: u32 = 40;
const COURRIERS_TOUS: u32 = 300;
const ELEVES_MAX: u32 = 100;
static IDENTIFIANT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9._-]{3,24}$").unwrap());
static EMAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[^@\s]+@[^@\s]+\.[^@\s]+$").unwrap());

struct Session { g: Arc<General>, ws: WebSocket, ip: String, compte: Option<String>, lg: String, jeu: String }

pub async fn accueillir(g: Arc<General>, ws: WebSocket, ip: String) {
    let mut s = Session { g, ws, ip, compte: None, lg: "fr".into(), jeu: "rero".into() };
    let mut debit = Debit::new(4.0, 30.0);
    while let Some(m) = suivant(&mut s.ws).await {
        if !debit.passe() { break }
        let ordre = match Ordre::lire(&m) { Ok(o) => o, Err(e) => { debug!("Message refusé : {e}"); break } };
        if let Err(e) = s.repondre(&ordre).await {
            // Le joueur est parti pendant la réponse, ou la base ne répond pas : son jeu se reconnectera.
            if !e.is::<axum::Error>() { warn!("{} : {e:#}", ordre.nom) }
            break;
        }
    }
    let _ = s.ws.send(Message::Close(None)).await;
}

impl Session {
    async fn dire(&mut self, ordre: &str, v: impl IntoIterator<Item = V>) -> Result<()> { Ok(self.ws.send(Message::Binary(message(ordre, v))).await?) }
    async fn auth(&mut self, etape: &str, t: &str) -> Result<()> { self.dire("s_auth", [etape.into(), t.into()]).await }
    async fn erreur(&mut self, code: &str) -> Result<()> { self.auth("error", &m(code, &[])).await }

    async fn repondre(&mut self, o: &Ordre) -> Result<()> {
        let base = self.g.base.clone();
        match o.nom.as_str() {
            "a_langue" => {
                if LANGUES.contains(&o.texte(0)) && matches!(o.texte(1), "rc" | "rero") {
                    (self.lg, self.jeu) = (o.texte(0).into(), o.texte(1).into());
                    self.garder_langue().await?;
                }
                Ok(())
            }
            "a_token" => match comptes::par_jeton(&base, o.texte(0)).await? {
                Some(c) if c.confirme => self.connecter(&c, Some(o.texte(0).into())).await,
                _ => self.auth("logged_out", "").await,
            },
            "a_login" => {
                if o.texte(1).len() > 1000 { return self.erreur("net.identifiant_ou_mot_de_passe").await }
                if self.g.limites.trop("rate", &self.ip, RATES_MAX) { return self.erreur("net.trop_d_essais_attends_une").await }
                let c = comptes::par_les_deux(&base, o.texte(0)).await?;
                if c.as_ref().is_some_and(|c| comptes::ici() < c.bloque_jusqua) { return self.erreur("net.trop_d_essais_attends_une").await }
                match c {
                    Some(c) if comptes::mdp_bon(&base, &c, o.texte(1)).await? => {
                        sqlx::query("update comptes set echecs = 0 where id = $1").bind(&c.id).execute(&base).await?;
                        if c.confirme { self.connecter(&c, None).await } else { self.envoyer_code(&c, "confirm").await }
                    }
                    c => {
                        self.g.limites.encore("rate", &self.ip, RATES_MAX);
                        if let Some(c) = c { comptes::rate(&base, &c.id).await? }
                        self.erreur("net.identifiant_ou_mot_de_passe").await
                    }
                }
            }
            "a_logout" => {
                self.compte = None;
                comptes::oublier_jeton(&base, o.texte(0)).await
            }
            "a_register" => self.inscrire(o).await,
            "a_confirm" => match comptes::par_les_deux(&base, o.texte(0)).await? {
                Some(c) if self.code_bon(&c.id, "confirm", o.texte(1)).await? => {
                    sqlx::query("update comptes set confirme = true where id = $1").bind(&c.id).execute(&base).await?;
                    self.connecter(&c, None).await
                }
                _ => self.erreur("net.code_incorrect_ou_trop_vieux").await,
            },
            "a_resend" => {
                let pour = if matches!(o.texte(1), "reset" | "email") { o.texte(1) } else { "confirm" };
                let c = if pour == "email" { self.moi().await? } else { comptes::par_les_deux(&base, o.texte(0)).await? };
                match c {
                    Some(c) if pour != "confirm" || !c.confirme => {
                        if comptes::ici() - c.code_envoye < comptes::CODE_ATTENTE { return self.erreur("net.attends_une_minute_avant_de").await }
                        self.envoyer_code(&c, pour).await
                    }
                    _ => Ok(()),
                }
            }
            "a_forgot" => match comptes::par_les_deux(&base, o.texte(0)).await? {
                None => self.erreur("net.aucun_compte_avec_cet").await,
                Some(c) if c.email.is_none() => self.erreur("net.pas_d_email_sur_ce_compte").await,
                Some(c) => self.envoyer_code(&c, "reset").await,
            },
            "a_reset" => {
                if !mdp_correct(o.texte(2)) { return self.erreur("net.le_mot_de_passe_doit_faire_au").await }
                match comptes::par_les_deux(&base, o.texte(0)).await? {
                    Some(c) if self.code_bon(&c.id, "reset", o.texte(1)).await? => {
                        comptes::changer_mdp(&base, &c.id, o.texte(2)).await?;
                        sqlx::query("update comptes set confirme = true, echecs = 0, bloque_jusqua = 0 where id = $1").bind(&c.id).execute(&base).await?;
                        self.connecter(&c, None).await
                    }
                    _ => self.erreur("net.code_incorrect_ou_trop_vieux").await,
                }
            }
            "a_set_email" => {
                let Some(c) = self.moi().await? else { return Ok(()) };
                let email = comptes::propre(o.texte(0));
                if !email_correct(&email) { return self.erreur("net.cet_email_n_est_pas_valide").await }
                if comptes::par_email(&base, &email).await?.is_some_and(|a| a.id != c.id) { return self.erreur("net.cet_email_est_deja_utilise_par").await }
                sqlx::query("update comptes set email_attente = $2 where id = $1").bind(&c.id).bind(&email).execute(&base).await?;
                self.envoyer_code(&Compte { email_attente: Some(email), code_envoye: 0, ..c }, "email").await
            }
            "a_confirm_email" => {
                let Some(c) = self.moi().await? else { return Ok(()) };
                if c.email_attente.is_none() { return Ok(()) }
                if !self.code_bon(&c.id, "email", o.texte(0)).await? { return self.erreur("net.code_incorrect_ou_trop_vieux").await }
                let r = sqlx::query("update comptes set email = email_attente, email_attente = null where id = $1").bind(&c.id).execute(&base).await;
                if deja_pris(&r) { return self.erreur("net.cet_email_est_deja_utilise_par").await }
                r?;
                let vue = self.moi().await?.context("compte disparu")?.vue();
                self.dire("s_account", [vue, "".into()]).await?;
                self.auth("info", &m("net.email_enregistre", &[])).await
            }
            "a_set_password" => {
                let Some(c) = self.moi().await? else { return Ok(()) };
                if comptes::ici() < c.bloque_jusqua { return self.erreur("net.trop_d_essais_attends_une").await }
                if !comptes::mdp_bon(&base, &c, o.texte(0)).await? {
                    comptes::rate(&base, &c.id).await?;
                    return self.erreur("net.ancien_mot_de_passe_incorrect").await;
                }
                if !mdp_correct(o.texte(1)) { return self.erreur("net.le_mot_de_passe_doit_faire_au").await }
                comptes::changer_mdp(&base, &c.id, o.texte(1)).await?;
                let jeton = comptes::nouveau_jeton(&base, &c.id).await?;
                self.dire("s_account", [c.vue(), jeton.into()]).await?;
                self.auth("info", &m("net.mot_de_passe_change", &[])).await
            }
            "a_serveurs" => self.donner_serveurs().await,   // même sans compte : la page « Choisis ton serveur »
            "a_entrer" => self.entrer(o.texte(0)).await,
            "a_eleve" => self.creer_eleve(o).await,
            "a_eleve_mdp" => {
                let Some((_, p)) = self.permis(o.texte(0)) else { return self.erreur("net.code_incorrect_ou_trop_vieux").await };
                let Some(c) = comptes::par_id(&base, &p.eleve).await? else { return Ok(()) };
                if !mdp_eleve(o.texte(1)) { return self.erreur("net.le_mot_de_passe_doit_faire_au_2").await }
                comptes::changer_mdp(&base, &c.id, o.texte(1)).await?;
                self.auth("info", &m("net.nouveau_mot_de_passe_pour", &[&c.nom, &c.identifiant])).await
            }
            autre => { debug!("Ordre inconnu : {}", autre.chars().take(40).collect::<String>()); Ok(()) }
        }
    }

    async fn moi(&mut self) -> Result<Option<Compte>> {
        match &self.compte { Some(id) => comptes::par_id(&self.g.base, id).await, None => Ok(None) }
    }

    async fn garder_langue(&mut self) -> Result<()> {
        if let Some(id) = &self.compte {
            sqlx::query("update comptes set langue = $2 where id = $1 and langue <> $2").bind(id).bind(&self.lg).execute(&self.g.base).await?;
        }
        Ok(())
    }

    async fn connecter(&mut self, c: &Compte, jeton: Option<String>) -> Result<()> {
        let jeton = match jeton { Some(j) => j, None => comptes::nouveau_jeton(&self.g.base, &c.id).await? };
        self.compte = Some(c.id.clone());
        self.garder_langue().await?;
        self.dire("s_account", [c.vue(), jeton.into()]).await?;
        self.donner_serveurs().await
    }

    async fn donner_serveurs(&mut self) -> Result<()> {
        let l = self.g.serveurs.iter().filter(|s| !s.cache).map(|s| s.vue(&self.lg)).collect::<Vec<_>>();
        self.dire("s_serveurs", [l.into()]).await
    }

    async fn entrer(&mut self, id: &str) -> Result<()> {
        let Some(c) = self.moi().await? else { return self.auth("logged_out", "").await };
        if !self.g.serveurs.iter().any(|s| s.id == id) {   // les groupes ne sont pas reliés
            return self.dire("s_entree", [dico! { "id" => id, "genre" => "", "adresse" => "", "ticket" => "" }]).await;
        }
        let Some(s) = self.g.serveurs.iter().find(|s| s.id == id && s.ouvert()).cloned() else {
            self.auth("error", if self.lg == "en" { "This server is closed at the moment." } else { "Ce serveur est fermé pour le moment." }).await?;
            return self.donner_serveurs().await;
        };
        let ticket = self.ticket(&s, c);
        self.dire("s_entree", [dico! { "id" => &s.id, "genre" => &s.genre, "adresse" => &s.adresse, "ticket" => ticket }]).await
    }

    fn ticket(&self, s: &Serveur, c: Compte) -> String {
        Ticket { serveur: s.id.clone(), compte: c.id, nom: c.nom, identifiant: c.identifiant, admin: c.admin, langue: self.lg.clone(), jeu: self.jeu.clone(),
            email: (s.genre == "godot").then(|| c.email.unwrap_or_default()), fin: 0, numero: String::new() }.signer(&s.cle)
    }

    /// Ce que le serveur des groupes permet à ce professeur, s'il est bien connecté ici.
    fn permis(&self, billet: &str) -> Option<(Arc<Serveur>, Permis)> {
        let (s, p) = self.g.serveurs.iter().filter(|s| s.genre == "godot").find_map(|s| Some((s.clone(), Permis::lire(billet, &s.cle).ok()?)))?;
        (self.compte.as_deref() == Some(p.professeur.as_str())).then_some((s, p))
    }

    /// Un professeur crée le compte d'un élève, sans e-mail. Il reçoit un ticket : son serveur de groupes sait alors qui ajouter.
    async fn creer_eleve(&mut self, o: &Ordre) -> Result<()> {
        let Some((s, p)) = self.permis(o.texte(0)) else { return self.erreur("net.code_incorrect_ou_trop_vieux").await };
        let nom: String = o.texte(1).trim().chars().take(24).collect();
        let (identifiant, mdp) = (comptes::propre(o.texte(2)), o.texte(3));
        if nom.is_empty() { return self.erreur("net.ecris_le_prenom_de_l_eleve").await }
        if !IDENTIFIANT.is_match(&identifiant) { return self.erreur("net.identifiant_3_a_24_lettres_sans").await }
        if !mdp_eleve(mdp) { return self.erreur("net.le_mot_de_passe_doit_faire_au_2").await }
        if !self.g.limites.encore("eleve", &p.professeur, ELEVES_MAX) { return self.erreur("net.trop_d_essais_attends_une").await }
        let base = self.g.base.clone();
        if comptes::par_identifiant(&base, &identifiant).await?.is_some() {
            let debut: String = identifiant.chars().take(21).collect();
            for n in 2..100 {
                let libre = format!("{debut}{n}");
                if comptes::par_identifiant(&base, &libre).await?.is_none() {
                    return self.auth("error", &m("net.l_identifiant_est_deja_pris", &[&identifiant, &libre])).await;
                }
            }
            return self.erreur("net.cet_identifiant_est_deja_pris").await;
        }
        let c = comptes::creer(&base, &nom, &identifiant, None, mdp, &self.lg).await?;
        let ticket = self.ticket(&s, c);
        self.dire("s_eleve", [ticket.into()]).await
    }

    async fn inscrire(&mut self, o: &Ordre) -> Result<()> {
        let nom: String = o.texte(0).trim().chars().take(24).collect();
        let (identifiant, email, mdp) = (comptes::propre(o.texte(1)), comptes::propre(o.texte(2)), o.texte(3));
        if nom.is_empty() { return self.erreur("net.ecris_ton_prenom").await }
        if let Some(refus) = self.g.noms.refus(&nom, &self.lg) { return self.auth("error", refus).await }
        if !IDENTIFIANT.is_match(&identifiant) { return self.erreur("net.identifiant_3_a_24_lettres_sans").await }
        if !email_correct(&email) { return self.erreur("net.cet_email_n_est_pas_valide").await }
        if !mdp_correct(mdp) { return self.erreur("net.le_mot_de_passe_doit_faire_au").await }
        if !o.texte(4).is_empty() { return self.erreur("net.code_professeur_incorrect").await }   // les classes sont sur l'ancien serveur
        if !self.g.limites.encore("inscription", &self.ip, COURRIERS_MAX) { return self.erreur("net.trop_d_essais_attends_une").await }
        let base = self.g.base.clone();
        let deja = comptes::par_email(&base, &email).await?;
        if deja.as_ref().is_some_and(|c| c.confirme) { return self.erreur("net.un_compte_existe_deja_avec_cet").await }
        if comptes::par_identifiant(&base, &identifiant).await?.is_some_and(|a| deja.as_ref().is_none_or(|c| c.id != a.id)) {
            return self.erreur("net.cet_identifiant_est_deja_pris").await;
        }
        let r = match &deja {
            Some(c) => comptes::refaire(&base, c, &nom, &identifiant, mdp).await.map(|()| c.id.clone()),
            None => comptes::creer(&base, &nom, &identifiant, Some(&email), mdp, &self.lg).await.map(|c| c.id),
        };
        match r {
            // Deux inscriptions au même instant : la base n'en accepte qu'une.
            Err(e) if e.downcast_ref::<sqlx::Error>().is_some_and(|e| e.as_database_error().is_some_and(|d| d.is_unique_violation())) =>
                self.erreur("net.cet_identifiant_est_deja_pris").await,
            r => {
                let c = comptes::par_id(&base, &r?).await?.context("compte disparu")?;
                self.envoyer_code(&c, "confirm").await
            }
        }
    }

    async fn code_bon(&mut self, id: &str, pour: &str, code: &str) -> Result<bool> { comptes::code_bon(&self.g.base, id, pour, code).await }

    /// Envoie un code, sauf si le même vient de partir. Le jeu reçoit l'adresse, pour dire où regarder.
    async fn envoyer_code(&mut self, c: &Compte, pour: &str) -> Result<()> {
        let Some(a) = (if pour == "email" { c.email_attente.clone() } else { c.email.clone() }) else {
            return self.erreur("net.pas_d_email_sur_ce_compte").await;
        };
        let encore_bon: bool = sqlx::query_scalar("select code is not null and code_pour = $2 and code_fin > $3 from comptes where id = $1")
            .bind(&c.id).bind(pour).bind(comptes::ici()).fetch_one(&self.g.base).await.unwrap_or(false);
        if !encore_bon || comptes::ici() - c.code_envoye >= comptes::CODE_ATTENTE {
            if !self.g.limites.encore("courrier", &self.ip, COURRIERS_MAX) || !self.g.limites.encore("courrier", "tous", COURRIERS_TOUS) {
                warn!("Trop d'e-mails demandés");
                return self.erreur("net.attends_une_minute_avant_de").await;
            }
            let code = comptes::nouveau_code(&self.g.base, &c.id, pour).await?;
            self.g.courrier.code(&self.g.textes, &Envoi { a: &a, lg: &self.lg, jeu: &self.jeu, nom: &c.nom, identifiant: &c.identifiant, pour, code: &code });
        }
        self.auth(pour, &a).await
    }
}

fn mdp_correct(mdp: &str) -> bool { mdp.chars().count() >= 6 && mdp.len() <= 1000 }
/// Choisi par le professeur pour un enfant : quatre caractères suffisent, comme avant.
fn mdp_eleve(mdp: &str) -> bool { mdp.chars().count() >= 4 && mdp.len() <= 1000 }
fn email_correct(e: &str) -> bool { e.len() <= 200 && EMAIL.is_match(e) }
fn deja_pris<T>(r: &std::result::Result<T, sqlx::Error>) -> bool {
    matches!(r, Err(e) if e.as_database_error().is_some_and(|d| d.is_unique_violation()))
}
