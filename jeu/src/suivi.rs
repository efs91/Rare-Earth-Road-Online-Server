//! Pour le site de suivi : qui joue, tous les personnages, et les cadeaux (objet, or, XP, SP).
//! Le site ne change rien lui-même : il demande, et c'est le monde qui donne. Ses pages ne répondent qu'avec la clé CLE_SUIVI.
use crate::{joueur::Joueur, monde::{Ordre, Sortie}, objets::{Des, est_une_piece}, perso::Objet, portes::Portes, registre, regles::{Regles, n, t}};
use anyhow::Result;
use axum::{Json, Router, extract::{Path, Query, State}, http::StatusCode, routing::get};
use commun::{langue::m, service, ticket::maintenant};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{collections::HashMap, fs, sync::{Arc, Mutex, atomic::Ordering}, time::{Duration, Instant}};
use tokio::{sync::oneshot, time::timeout};
use tracing::{info, warn};

/// RERO dit « je suis la 3D » juste après être entré : avant ce délai (secondes), on ne tranche pas entre lui et RERO 2D.
const DELAI_3D: u64 = 10;
const PLUS_MAX: i64 = 15;
const SCEAU_MAX: i64 = 3;     // Seal of Sun
/// Ces objets ne vont pas dans le sac n'importe comment.
const PAS_DONNES: [&str; 2] = ["quete", "marchandise"];

// ------------------------------------------------------------ les cadeaux

#[derive(Clone, Debug, Default, Serialize, Deserialize, sqlx::FromRow)]
#[serde(default)]
pub struct Cadeau {
    pub id: String,
    pub perso: String,
    pub nom: String,
    pub quand: i64,
    pub or: i64,
    pub xp: i64,
    pub sp: i64,
    pub objet: String,
    pub q: i64,
    pub plus: i64,
    pub rar: i64,
    /// Combien d'objets sont déjà dans son sac.
    pub donne: i64,
    /// attente, partiel (sac plein), donne, refuse
    pub etat: String,
    pub fin: i64,
}

impl Cadeau {
    pub fn attend(&self) -> bool { matches!(self.etat.as_str(), "attente" | "partiel") }
    fn finir(&mut self, etat: &str) { (self.etat, self.fin) = (etat.into(), maintenant() as i64) }

    /// Remis au propre : montants bornés, objet connu. Les mêmes règles que l'autre serveur (suivi.gd).
    fn verifier(mut self, r: &Regles) -> Self {
        let d = r.objet(&self.objet);
        let piece = est_une_piece(d);
        (self.or, self.xp, self.sp) = (self.or.clamp(0, 1_000_000_000), self.xp.clamp(0, 10_000_000_000), self.sp.clamp(0, 10_000_000));
        (self.nom, self.donne, self.fin, self.etat) = (self.nom.chars().take(40).collect(), 0, 0, "attente".into());
        if d.is_object() && !PAS_DONNES.contains(&t(&d["type"])) { self.q = self.q.clamp(1, if r.pile(&self.objet) > 1 { 10_000 } else { 30 }) } else { (self.objet, self.q) = (String::new(), 0) }
        (self.plus, self.rar) = if piece { (self.plus.clamp(0, PLUS_MAX), self.rar.clamp(0, SCEAU_MAX)) } else { (0, 0) };
        if self.objet.is_empty() && self.or + self.xp + self.sp == 0 { self.finir("refuse") }
        self
    }

    /// Les objets à mettre dans le sac. Un Seal of a ses stats et ses options tirées au hasard, comme sur un monstre : ils viennent un par un.
    fn exemplaire(&self, r: &Regles, des: &mut dyn Des) -> Objet {
        let mut o = Objet::simple(&self.objet, if self.rar > 0 { 1 } else { self.q - self.donne });
        (o.plus, o.rar) = (self.plus, self.rar);
        if self.rar > 0 {
            let en_plus = (des.part() < n(&r.section("butin")["option_en_plus"], 0.0)) as usize;
            o.tirer_options(r, self.rar as usize + 1 + en_plus, des);
            o.tirer_stats(r, des);
        }
        if r.objet(&o.id).get("durabilite").is_some() { o.dur = Some(o.solidite_max(r)) }
        o
    }
}

impl Joueur {
    /// L'or, l'XP et les SP d'un coup, et autant d'objets que son sac peut en prendre. Le reste attend.
    pub fn recevoir_un_cadeau(&mut self, r: &Regles, g: &mut Cadeau, des: &mut dyn Des, temps: f64, sortie: &mut Sortie) {
        let (nouveau, deja, mut recu) = (g.etat == "attente", g.donne, vec![]);
        if nouveau {
            if g.or > 0 { self.payer(g.or, "cadeau"); recu.push(m("jeu.or_2", &[&g.or.to_string()])) }
            if g.xp + g.sp > 0 { self.gagner(r, g.xp, g.sp as f64, temps, sortie) }
            if g.xp > 0 { recu.push(m("jeu.xp_3", &[&g.xp.to_string()])) }
            if g.sp > 0 { recu.push(m("jeu.sp", &[&g.sp.to_string()])) }
        }
        while !g.objet.is_empty() && g.donne < g.q && self.perso.a_une_place(r, &g.objet) {
            let mis = self.recevoir_un_objet(r, &mut g.exemplaire(r, des));
            if mis <= 0 { break }
            g.donne += mis;
        }
        if !nouveau && g.donne == deja { return }
        if g.donne > deja { recu.push(format!("{} × {}", g.donne - deja, t(&r.objet(&g.objet)["label"]))) }
        if g.donne < g.q { g.etat = "partiel".into() } else { g.finir("donne") }
        if !recu.is_empty() {
            self.ecrire(&format!("{} {}", m("jeu.cadeau", &[]), recu.join(", ")), "ok", temps);
            self.montrer(64.0, m("jeu.cadeau", &[]), "xp", sortie);
        }
        self.journal.fait(json!(["cadeau", g.id]));
        self.cadeaux.push(g.clone());
        (self.change, self.a_sauver, self.urgent) = (true, true, true);
    }
}

/// Ceux qui restent à donner, au démarrage.
pub async fn en_attente(base: &PgPool) -> Result<HashMap<String, Vec<Cadeau>>> {
    let l: Vec<Cadeau> = sqlx::query_as("select * from cadeaux where etat in ('attente', 'partiel') order by quand, id").fetch_all(base).await?;
    let mut par_perso: HashMap<String, Vec<Cadeau>> = HashMap::new();
    for g in l { par_perso.entry(g.perso.clone()).or_default().push(g) }
    Ok(par_perso)
}

// ------------------------------------------------------------ ce que le site demande

/// Un joueur connecté, même s'il est encore au menu.
pub struct Visiteur { pub compte: String, pub nom: String, pub langue: String, pub jeu: String, pub depuis: u64, /** RERO ou RERO 2D, une fois reconnu. */ pub vu: Option<&'static str> }

/// Un personnage dans le monde, tel que le site le montre.
pub struct EnJeu { pub lien: u64, pub id: String, pub nom: String, pub niveau: i64, pub lieu: String, pub depuis: u64, pub en_3d: bool }
pub struct Moment { pub joueurs: Vec<EnJeu>, pub etres: usize, pub tour_ms: f64 }

pub struct Suivi { pub base: PgPool, pub portes: Arc<Portes>, pub debut: u64, pub avant: Mutex<Option<Compteurs>> }

type Reponse<T> = Result<T, StatusCode>;
fn panne(e: impl std::fmt::Display) -> StatusCode { warn!("Site de suivi : {e}"); StatusCode::SERVICE_UNAVAILABLE }

pub fn routes(s: Suivi) -> Router {
    service::pour_le_suivi(Router::new().route("/suivi/etat", get(etat)).route("/suivi/persos", get(persos)).route("/suivi/perso/{id}", get(perso))
        .route("/suivi/cadeaux", get(cadeaux).post(donner)).with_state(Arc::new(s)))
}

/// Le moment présent, dans la même forme que l'autre serveur (data/suivi/etat.json).
async fn etat(State(s): State<Arc<Suivi>>) -> Reponse<Json<Value>> {
    let (a, reponse) = oneshot::channel();
    s.portes.monde.send(Ordre::Etat(a)).map_err(panne)?;
    let moment: Moment = timeout(Duration::from_secs(5), reponse).await.map_err(panne)?.map_err(panne)?;
    let (ici, dans_le_monde) = (maintenant(), moment.joueurs.len());
    let mut en_jeu: HashMap<u64, EnJeu> = moment.joueurs.into_iter().map(|j| (j.lien, j)).collect();
    let mut visites = s.portes.visites.lock().unwrap();
    let mut joueurs: Vec<(u64, Value)> = visites.iter_mut().map(|(lien, v)| {
        let p = en_jeu.remove(lien);
        if let Some(p) = &p { if p.en_3d { v.vu = Some("rero") } else if v.vu.is_none() && ici >= p.depuis + DELAI_3D { v.vu = Some("rero2d") } }
        let jeu = if v.jeu == "rero" { v.vu.unwrap_or("rero_inconnu") } else { &v.jeu };
        let perso = p.map(|p| json!({"id": p.id, "monde": "main", "nom": p.nom, "niveau": p.niveau, "lieu": p.lieu, "depuis": p.depuis}));
        (v.depuis, json!({"compte": v.compte, "nom": v.nom, "role": "", "classe": "", "langue": v.langue, "depuis": v.depuis, "jeu": jeu, "perso": perso}))
    }).collect();
    let connexions = visites.len();
    drop(visites);
    joueurs.sort_by_key(|j| j.0);
    let alerte = if registre::EN_PANNE.load(Ordering::Relaxed) { "La base de données ne répond plus : ce que font les joueurs n’est plus enregistré. Le serveur réessaie tout seul." } else { "" };
    Ok(Json(json!({"heure": ici, "debut": s.debut, "connexions": connexions, "joueurs": joueurs.into_iter().map(|j| j.1).collect::<Vec<_>>(), "alerte": alerte, "cadeaux": true,
        "mondes": [{"id": "main", "joueurs": dans_le_monde, "etres": moment.etres}], "mesures": s.mesurer(moment.tour_ms), "niveau_max": s.portes.socle.regles.c.progression.niveau_max})))
}

/// Ce que le programme a consommé depuis son départ : temps de calcul (centièmes de seconde), octets reçus et envoyés.
pub struct Compteurs { quand: Instant, cpu: Option<u64>, recu: u64, envoye: u64 }

impl Suivi {
    /// Ce que consomme ce programme, et lui seul (sous Linux : /proc ; ailleurs on ne sait pas).
    fn mesurer(&self, tour_ms: f64) -> Value {
        let lire = |f: &str| fs::read_to_string(f).unwrap_or_default();
        let nombre = |t: Option<&str>| t.and_then(|t| t.parse::<u64>().ok());
        let stat = lire("/proc/self/stat");
        let mut temps = stat.rsplit_once(") ").map_or("", |x| x.1).split(' ').skip(11);
        let cpu = nombre(temps.next()).zip(nombre(temps.next())).map(|(a, b)| a + b);
        let memoire = lire("/proc/self/status").lines().find_map(|l| nombre(l.strip_prefix("VmRSS:")?.split_whitespace().next())).map(|ko| ko * 1024);
        let mut la = Compteurs { quand: Instant::now(), cpu, recu: 0, envoye: 0 };
        for (nom, l) in lire("/proc/self/net/dev").lines().filter_map(|l| l.split_once(':')) {
            let l: Vec<&str> = l.split_whitespace().collect();
            if nom.trim() != "lo" { la.recu += nombre(l.first().copied()).unwrap_or(0); la.envoye += nombre(l.get(8).copied()).unwrap_or(0) }
        }
        let mut avant = self.avant.lock().unwrap();
        let par_s = avant.as_ref().filter(|_| cpu.is_some()).map(|a| {
            let s = la.quand.duration_since(a.quand).as_secs_f64().max(0.1);
            let d = |la: u64, avant: u64| la.saturating_sub(avant) as f64 / s;
            (d(cpu.unwrap_or(0), a.cpu.unwrap_or(0)), d(la.recu, a.recu), d(la.envoye, a.envoye))
        });
        *avant = Some(la);
        let arrondi = |x: f64| (x * 10.0).round() / 10.0;
        json!({"cpu": par_s.map(|x| arrondi(x.0)), "recu": par_s.map(|x| x.1 as u64), "envoye": par_s.map(|x| x.2 as u64), "memoire": memoire, "tour_ms": arrondi(tour_ms),
            "coeurs": std::thread::available_parallelism().map_or(1, usize::from)})
    }
}

#[derive(Deserialize)]
struct Depuis { #[serde(default)] depuis: f64 }

/// Tous les personnages, ou seulement ceux qui ont changé depuis cette heure. Les noms de guildes viennent à part : on peut y entrer sans jouer.
async fn persos(State(s): State<Arc<Suivi>>, Query(d): Query<Depuis>) -> Reponse<String> {
    sqlx::query_scalar("select json_build_object('heure', extract(epoch from now()), 'taille', pg_database_size(current_database()),
        'persos', (select coalesce(json_agg(json_strip_nulls(json_build_object('id', p.id, 'compte', p.compte, 'date', extract(epoch from p.vu), 'nom', d.nom, 'niveau', d.niveau, 'niveaux_plus', d.niveaux_plus,
                'metier', d.metier, 'str', d.str, 'int', d.int, 'or', d.or, 'stats', json_build_object('monstres', d.stats->'monstres', 'morts', d.stats->'morts')))), '[]')
            from personnages p, json_to_record(p.donnees) as d(nom text, niveau float8, niveaux_plus float8, metier text, \"str\" float8, \"int\" float8, \"or\" float8, stats json)
            where p.supprime is null and ($1 <= 0 or p.vu > to_timestamp($1))),
        'partis', (select coalesce(json_agg(id), '[]') from personnages where $1 > 0 and supprime > to_timestamp($1)),
        'guildes', (select coalesce(json_object_agg(k, g.donnees->>'nom'), '{}') from guildes g, json_object_keys(g.donnees->'membres') k where g.supprime is null))::text")
        .bind(d.depuis).fetch_one(&s.base).await.map_err(panne)
}

/// Un personnage en entier : la même forme que les fichiers de l'autre serveur.
async fn perso(State(s): State<Arc<Suivi>>, Path(id): Path<String>) -> Reponse<String> {
    let p: Option<String> = sqlx::query_scalar("select donnees::text from personnages where id = $1 and supprime is null").bind(id).fetch_optional(&s.base).await.map_err(panne)?;
    p.ok_or(StatusCode::NOT_FOUND)
}

/// Les cadeaux, ceux qui attendent d'abord.
async fn cadeaux(State(s): State<Arc<Suivi>>) -> Reponse<Json<Vec<Cadeau>>> {
    sqlx::query_as("select * from cadeaux order by etat in ('attente', 'partiel') desc, quand desc limit 1000").fetch_all(&s.base).await.map(Json).map_err(panne)
}

/// Un nouveau cadeau : gardé dans la base, puis donné par le monde dès que le personnage est en jeu. Le même, envoyé deux fois, ne compte qu'une fois.
async fn donner(State(s): State<Arc<Suivi>>, Json(g): Json<Cadeau>) -> Reponse<String> {
    if g.id.is_empty() || g.id.len() > 80 { return Err(StatusCode::BAD_REQUEST) }
    let mut g = g.verifier(&s.portes.socle.regles);
    let existe: bool = sqlx::query_scalar("select exists (select from personnages where id = $1 and supprime is null)").bind(&g.perso).fetch_one(&s.base).await.map_err(panne)?;
    if !existe { g.finir("refuse") }
    let nouveau = sqlx::query("insert into cadeaux (id, perso, nom, quand, \"or\", xp, sp, objet, q, plus, rar, donne, etat, fin) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, 0, $12, $13) on conflict (id) do nothing")
        .bind(&g.id).bind(&g.perso).bind(&g.nom).bind(g.quand).bind(g.or).bind(g.xp).bind(g.sp).bind(&g.objet).bind(g.q).bind(g.plus).bind(g.rar).bind(&g.etat).bind(g.fin).execute(&s.base).await.map_err(panne)?.rows_affected() == 1;
    let etat = g.etat.clone();
    if nouveau {
        info!("Cadeau {} pour {} : {etat}", g.id, g.perso);
        if g.attend() { s.portes.monde.send(Ordre::Cadeau(g)).map_err(panne)? }
    }
    Ok(etat)
}

#[cfg(test)]
mod essais {
    use super::*;
    use crate::{essais::socle, monde::{Lien, Monde}, perso::Perso, registre::Demande};

    fn cadeau(id: &str, v: Value) -> Cadeau {
        let mut g: Cadeau = serde_json::from_value(v).unwrap();
        (g.id, g.perso) = (id.into(), "p1".into());
        g.verifier(&socle().regles)
    }

    #[test]
    fn un_cadeau_n_est_donne_qu_une_fois() {
        let (s, (vers, mut ecrit)) = (socle(), tokio::sync::mpsc::unbounded_channel());
        let mut w = Monde::nouveau(s.clone(), vers, Default::default()).unwrap();
        let (sortie, _lu) = tokio::sync::mpsc::channel(4000);
        w.entrer(Box::new(Perso::nouveau(&s.regles, "p1".into(), "u1".into(), "Zoé", "")), "fr".into(), Lien { numero: 1, sortie, couper: Default::default() });
        for _ in 0..12 { w.avancer() }
        let (or, sp, libres) = { let p = &w.joueur_vu("p1").unwrap().perso; (p.or, p.sp, p.places_libres(&s.regles) as i64) };
        // Trop d'épées pour son sac : le reste attend une place.
        w.obeir(Ordre::Cadeau(cadeau("a", json!({"or": 500, "sp": 7, "objet": "epee_2", "q": libres + 2, "plus": 3, "rar": 2}))));
        let mut gardes: Vec<(Perso, Cadeau)> = vec![];
        let mut tours = |w: &mut Monde, nb: usize| {
            for _ in 0..nb { w.avancer() }
            while let Ok(d) = ecrit.try_recv() { if let Demande::Sauver(l, _) = d { for g in l { for c in g.cadeaux { gardes.push((g.perso.clone(), c)) } } } }
            std::mem::take(&mut gardes)
        };
        let l = tours(&mut w, 40);
        assert_eq!(l.len(), 1, "écrit une seule fois tant que rien ne change");
        let (p, c) = &l[0];
        assert_eq!((c.etat.as_str(), c.donne, p.or, p.sp), ("partiel", libres, or + 500, sp + 7), "l'état du cadeau part avec le personnage qui l'a reçu");
        let epees: Vec<_> = p.inv.iter().flatten().filter(|o| o.id == "epee_2").collect();
        assert!(epees.len() as i64 == libres && epees.iter().all(|o| o.plus == 3 && o.rar == 2 && o.opt.is_some() && o.bs.is_some() && o.dur.is_some()));
        // De la place : la suite arrive, sans redonner l'or.
        for o in w.joueur("p1").unwrap().perso.inv.iter_mut().filter(|o| o.as_ref().is_some_and(|o| o.id == "epee_2")).take(5) { *o = None }
        let l = tours(&mut w, 40);
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].1.etat.as_str(), l[0].1.donne, l[0].0.or, l[0].0.places_libres(&s.regles)), ("donne", libres + 2, or + 500, 3));
        assert!(l[0].1.fin > 0 && tours(&mut w, 40).is_empty());
        // Un autre personnage n'a rien à voir avec les cadeaux de celui-ci ; supprimé, il n'attend plus rien.
        w.obeir(Ordre::Cadeau(Cadeau { perso: "p2".into(), ..cadeau("b", json!({"or": 5})) }));
        w.obeir(Ordre::Supprime("p2".into()));
        assert!(w.cadeaux.is_empty());
    }

    #[test]
    fn un_cadeau_est_remis_au_propre() {
        let g = cadeau("a", json!({"or": -5, "xp": 1e3 as i64, "sp": i64::MAX, "objet": "epee_2", "q": 9999, "plus": 99, "rar": 9, "donne": 4, "etat": "donne"}));
        assert_eq!((g.or, g.xp, g.sp, g.q, g.plus, g.rar, g.donne, g.etat.as_str()), (0, 1000, 10_000_000, 30, PLUS_MAX, SCEAU_MAX, 0, "attente"));
        for rien in [json!({}), json!({"objet": "n_existe_pas", "q": 3})] { assert_eq!(cadeau("b", rien).etat, "refuse") }
        let r = &socle().regles;
        let interdit = r.section("objets").as_object().unwrap().iter().find(|(_, d)| PAS_DONNES.contains(&t(&d["type"]))).unwrap().0;
        assert_eq!(cadeau("c", json!({"objet": interdit, "q": 1})).etat, "refuse");
    }
}
