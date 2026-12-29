//! L'entrée des joueurs : le ticket du serveur général, le choix du personnage, puis les ordres du jeu.
use crate::{monde::{Entree, FILE, Lien, Ordre, Socle}, perso::{PERSOS_MAX, Perso}, registre::Demande, suivi::Visiteur};
use anyhow::{Context, Result};
use axum::extract::ws::{Message, WebSocket};
use bytes::Bytes;
use commun::{langue::{LANGUES, brut, m}, lien::{self, Debit, Entrees, message}, ticket::{Guichet, Ticket, maintenant}, variant::V};
use futures_util::{SinkExt, StreamExt};
use std::{collections::HashMap, io::Write, sync::{Arc, Mutex, OnceLock, atomic::{AtomicU64, Ordering}, mpsc as fil}, time::Duration};
use tokio::{sync::{Notify, mpsc, oneshot}, time::timeout};
use tracing::{debug, warn};

pub struct Portes {
    pub socle: Arc<Socle>,
    pub guichet: Mutex<Guichet>,
    pub monde: fil::Sender<Ordre>,
    pub registre: mpsc::UnboundedSender<Demande>,
    /// Le sol de chaque secteur, compressé la première fois qu'on le demande.
    pub sols: Vec<OnceLock<Bytes>>,
    pub liens: AtomicU64,
    /// Tous les joueurs connectés, même au menu : pour le site de suivi.
    pub visites: Mutex<HashMap<u64, Visiteur>>,
    pub entrees: Arc<Entrees>,
}

const SILENCE: Duration = Duration::from_secs(60);
const APPEL: Duration = Duration::from_secs(20);
/// Un joueur peut ouvrir plusieurs fenêtres, pas cent.
const FENETRES_MAX: usize = 10;

struct Visite { p: Arc<Portes>, ticket: Ticket, lien: u64, langue: String, sortie: mpsc::Sender<Vec<Bytes>>, couper: Arc<Notify> }

pub async fn accueillir(p: Arc<Portes>, mut ws: WebSocket) {
    let premier = timeout(Duration::from_secs(15), ws.recv()).await;
    let Ok(Some(Ok(Message::Binary(b)))) = premier else { return };
    let ticket = lien::Ordre::lire(&b).and_then(|o| { anyhow::ensure!(o.nom == "entrer", "pas de ticket"); p.guichet.lock().unwrap().accepter(o.texte(0)) });
    let ticket = ticket.and_then(|t| {
        let n = p.visites.lock().unwrap().values().filter(|v| v.compte == t.compte).count();
        anyhow::ensure!(n < FENETRES_MAX, "{n} fenêtres déjà ouvertes par {}", t.compte);
        Ok(t)
    });
    let ticket = match ticket {
        Ok(t) => t,
        Err(e) => {
            debug!("Entrée refusée : {e:#}");
            let _ = ws.send(Message::Binary(message("refuse", []))).await;
            // Partir trop vite couperait la phrase : on attend qu'il ait raccroché.
            let _ = ws.send(Message::Close(None)).await;
            let _ = timeout(Duration::from_secs(5), async { while let Some(Ok(_)) = ws.recv().await {} }).await;
            return;
        }
    };
    let (sortie, mut a_envoyer) = mpsc::channel::<Vec<Bytes>>(FILE);
    let couper = Arc::new(Notify::new());
    let v = Visite { lien: p.liens.fetch_add(1, Ordering::Relaxed), langue: ticket.langue.clone(), ticket, sortie, couper: couper.clone(), p };
    let visiteur = Visiteur { compte: v.ticket.compte.clone(), nom: v.ticket.nom.clone(), langue: v.langue.clone(), jeu: v.ticket.jeu.clone(), depuis: maintenant(), vu: None };
    v.p.visites.lock().unwrap().insert(v.lien, visiteur);
    let (mut vers_lui, mut de_lui) = ws.split();
    let _ = v.sortie.send(vec![message("bienvenue", [v.p.socle.regles.version.as_str().into()])]).await;

    let ecrire = async move {
        // Un joueur peut regarder le paysage sans rien envoyer : c'est sa réponse à cet appel qui dit qu'il est toujours là.
        let mut appel = tokio::time::interval(APPEL);
        loop {
            let l = tokio::select! {
                l = a_envoyer.recv() => match l { Some(l) => l.into_iter().map(Message::Binary).collect(), None => break },
                _ = appel.tick() => vec![Message::Ping(Bytes::new())],
            };
            let envoi = async { for m in l { vers_lui.feed(m).await? } vers_lui.flush().await };
            if !matches!(timeout(SILENCE, envoi).await, Ok(Ok(()))) { break }
        }
    };
    let (p, numero) = (v.p.clone(), v.lien);
    let lire = async move {
        let mut v = v;
        let mut debit = Debit::new(150.0, 800.0);
        while let Ok(Some(Ok(b))) = timeout(SILENCE, de_lui.next()).await {
            let b = match b { Message::Binary(b) => b, Message::Close(_) => break, _ => continue };
            if !debit.passe() { warn!("Trop de messages de {}", v.ticket.compte); break }
            match lien::Ordre::lire(&b) {
                Ok(o) => if let Err(e) = v.obeir(o).await {
                    // La base ne répond pas, par exemple : il reste connecté et peut réessayer.
                    warn!("{e:#}");
                    let t = if v.langue == "en" { "The server has a problem. Try again in a moment." } else { "Le serveur a un souci. Réessaie dans un moment." };
                    if v.dire("s_rpg_error", [t.into()]).await.is_err() { break }
                },
                Err(e) => { debug!("Message refusé : {e}"); break }
            }
        }
    };
    tokio::select! { _ = ecrire => {}, _ = lire => {}, _ = couper.notified() => debug!("Connexion trop lente") }
    let _ = p.monde.send(Ordre::Sortir(numero));
    p.visites.lock().unwrap().remove(&numero);
}

impl Visite {
    async fn dire(&self, ordre: &str, v: impl IntoIterator<Item = V>) -> Result<()> { self.sortie.send(vec![message(ordre, v)]).await.context("parti") }
    async fn demander<T>(&self, f: impl FnOnce(oneshot::Sender<Result<T>>) -> Demande) -> Result<T> {
        let (a, reponse) = oneshot::channel();
        self.p.registre.send(f(a)).ok().context("la base est fermée")?;
        reponse.await.context("la base est fermée")?
    }

    async fn obeir(&mut self, o: lien::Ordre) -> Result<()> {
        let vers_monde = |o: Ordre| self.p.monde.send(o).ok().context("le monde est fermé");
        match o.nom.as_str() {
            "c_rpg_cmd" => vers_monde(Ordre::Commande(self.lien, o.v.into_iter().next().unwrap_or(V::Nul))),
            "c_rpg_sector" => match self.sol(o.get(0).ent(), o.get(1).ent()) { Some(b) => self.sortie.send(vec![b]).await.context("parti"), None => Ok(()) },
            "c_rpg_tout" => vers_monde(Ordre::ToutRenvoyer(self.lien)),
            "c_rpg_list" => self.lister(o.texte(0)).await,
            "c_rpg_join" => self.entrer(o.texte(1)).await,
            "c_rpg_leave" => vers_monde(Ordre::Sortir(self.lien)),
            "c_rpg_create" => self.creer(o.texte(0), o.texte(1), o.texte(2)).await,
            "c_rpg_delete" => self.supprimer(o.texte(0), o.texte(1)).await,
            "a_langue" if LANGUES.contains(&o.texte(0)) => {
                self.langue = o.texte(0).into();
                if let Some(x) = self.p.visites.lock().unwrap().get_mut(&self.lien) { x.langue = self.langue.clone() }
                vers_monde(Ordre::Langue(self.lien, self.langue.clone()))
            }
            autre => { debug!("Ordre inconnu : {}", autre.chars().take(40).collect::<String>()); Ok(()) }
        }
    }

    async fn lister(&self, genre: &str) -> Result<()> {
        let l = self.demander(|a| Demande::Lister(self.ticket.compte.clone(), a)).await?;
        self.dire("s_rpg_chars", [genre.into(), l.iter().map(Perso::resume).collect::<Vec<_>>().into(), false.into()]).await
    }

    async fn creer(&self, genre: &str, nom: &str, couleur: &str) -> Result<()> {
        let trop = || self.dire("s_rpg_error", [m("net.impossible_de_creer_ce_gloupon", &[&PERSOS_MAX.to_string()]).into()]);
        let nom: String = brut(nom).trim().chars().take(16).collect();
        if nom.chars().count() < 2 { return trop().await }
        if let Some(refus) = self.p.socle.noms.refus(&nom, &self.langue) { return self.dire("s_rpg_error", [refus.into()]).await }
        let id = self.demander(Demande::NouveauNumero).await?;
        let p = Perso::nouveau(&self.p.socle.regles, id, self.ticket.compte.clone(), &nom, couleur);
        if !self.demander(|a| Demande::Creer(Box::new(p), a)).await? { return trop().await }
        self.lister(genre).await
    }

    async fn supprimer(&self, genre: &str, id: &str) -> Result<()> {
        let (a, en_jeu) = oneshot::channel();
        self.p.monde.send(Ordre::EnJeu(id.into(), a)).ok().context("le monde est fermé")?;
        if !en_jeu.await? {
            self.demander(|a| Demande::Supprimer { compte: self.ticket.compte.clone(), id: id.into(), a }).await?;
            self.p.monde.send(Ordre::Supprime(id.into())).ok().context("le monde est fermé")?;
        }
        self.lister(genre).await
    }

    async fn entrer(&self, id: &str) -> Result<()> {
        self.p.monde.send(Ordre::Sortir(self.lien)).ok().context("le monde est fermé")?;
        let mut perso = None;
        let mut lien = Lien { numero: self.lien, sortie: self.sortie.clone(), couper: self.couper.clone() };
        // Une première fois pour savoir s'il est déjà en jeu, puis avec ce qui est dans la base.
        for _ in 0..5 {
            let (a, reponse) = oneshot::channel();
            self.p.monde.send(Ordre::Entrer { compte: self.ticket.compte.clone(), id: id.into(), perso: perso.take(), langue: self.langue.clone(), lien, a }).ok().context("le monde est fermé")?;
            match reponse.await? {
                (Entree::ALire, Some(l)) => lien = l,
                _ => return Ok(()),
            }
            perso = self.demander(|a| Demande::Charger { compte: self.ticket.compte.clone(), id: id.into(), a }).await?.map(Box::new);
            if perso.is_none() { return self.dire("s_rpg_error", [m("net.ce_gloupon_n_est_pas_a_toi", &[]).into()]).await }
        }
        self.dire("s_rpg_error", [m("net.gloupon_introuvable", &[]).into()]).await
    }

    fn sol(&self, x: Option<i64>, y: Option<i64>) -> Option<Bytes> {
        let c = &self.p.socle.carte;
        let (l, h) = c.secteurs();
        let (x, y) = (x.filter(|x| (0..l as i64).contains(x))? as i32, y.filter(|y| (0..h as i64).contains(y))? as i32);
        Some(self.p.sols[(y * l + x) as usize].get_or_init(|| {
            let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
            z.write_all(&c.sol_du_secteur(x, y)).expect("mémoire");
            message("s_rpg_sector", [x.into(), y.into(), V::Octets(z.finish().expect("mémoire"))])
        }).clone())
    }
}
