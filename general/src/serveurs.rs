//! La liste des serveurs de jeu (réglage SERVEURS) : on demande sans arrêt à chacun s'il est ouvert.
use anyhow::{Context, Result, ensure};
use commun::{dico, service, variant::V};
use serde::Deserialize;
use std::{collections::HashMap, env, sync::{Arc, atomic::{AtomicI64, Ordering}}, time::Duration};
use tokio::{net::TcpStream, time::{sleep, timeout}};
use tracing::info;

const FERME: i64 = -2;
const INCONNU: i64 = -1;

#[derive(Deserialize)]
pub struct Serveur {
    pub id: String,
    pub nom: HashMap<String, String>,
    /// « rust » ou « godot » (le serveur d'avant) : la façon dont les jeux lui parlent.
    pub genre: String,
    /// L'adresse que les jeux utilisent.
    pub adresse: String,
    /// Son adresse vue d'ici, hote:port, pour savoir s'il est ouvert.
    #[serde(default)]
    pub interne: String,
    pub cle: String,
    /// Celui des groupes de Robot Combat : on y entre avec son compte, mais il n'est pas dans la liste des mondes.
    /// Il est ailleurs : c'est le jeu qui voit s'il répond.
    #[serde(default)]
    pub cache: bool,
    /// Nombre de joueurs, INCONNU ou FERME.
    #[serde(skip)]
    etat: AtomicI64,
}

impl Serveur {
    pub fn ouvert(&self) -> bool { self.etat.load(Ordering::Relaxed) != FERME }

    pub fn vue(&self, lg: &str) -> V {
        let nom = self.nom.get(lg).or_else(|| self.nom.get("fr")).unwrap_or(&self.id);
        dico! { "id" => &self.id, "nom" => nom, "genre" => &self.genre, "ouvert" => self.ouvert(), "joueurs" => self.etat.load(Ordering::Relaxed).max(INCONNU) }
    }

    async fn demander(&self) -> Result<i64> {
        if self.genre != "rust" { TcpStream::connect(&self.interne).await?; return Ok(INCONNU) }
        service::poser(&self.interne, "/etat", "").await?.trim().parse().context("réponse inconnue")
    }
}

pub fn ouvrir() -> Result<Vec<Arc<Serveur>>> {
    let liste: Vec<Serveur> = serde_json::from_str(&env::var("SERVEURS").context("Réglage SERVEURS manquant")?).context("SERVEURS illisible")?;
    let liste: Vec<_> = liste.into_iter().filter(|s| !(s.cache && s.cle.is_empty())).map(Arc::new).collect();   // sans clé, il n'est pas relié
    for (i, s) in liste.iter().enumerate() {
        ensure!(s.cle.len() >= 32, "Serveur {} : clé trop courte", s.id);
        ensure!(s.genre == "rust" || s.genre == "godot", "Serveur {} : genre inconnu", s.id);
        ensure!(liste[..i].iter().all(|a| a.id != s.id && a.cle != s.cle), "Serveur {} : numéro ou clé en double", s.id);
        s.etat.store(if s.cache { INCONNU } else { FERME }, Ordering::Relaxed);
        if s.cache { continue }
        let s = s.clone();
        tokio::spawn(async move {
            loop {
                let etat = timeout(Duration::from_secs(3), s.demander()).await.ok().and_then(Result::ok).unwrap_or(FERME);
                let avant = s.etat.swap(etat, Ordering::Relaxed);
                if (avant == FERME) != (etat == FERME) { info!("Serveur {} {}", s.id, if etat == FERME { "fermé" } else { "ouvert" }) }
                sleep(Duration::from_secs(5)).await;
            }
        });
    }
    Ok(liste)
}
