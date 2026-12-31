//! Serveur de jeu : un monde, avec ses personnages.
mod actions;
mod bibliotheque;
mod briques;
mod catalogue;
mod chemin;
mod combat;
mod commerce;
mod competences;
#[cfg(test)]
mod essais;
#[cfg(test)]
mod essais_objets;
#[cfg(test)]
mod essais_quetes;
#[cfg(test)]
mod essais_groupes;
#[cfg(test)]
mod essais_marche;
#[cfg(test)]
mod essais_convois;
#[cfg(test)]
mod essais_briques;
mod echanges;
mod familiers;
mod groupes;
mod etals;
mod guildes;
mod import;
mod joueur;
mod marche;
mod monde;
mod monstres;
mod objets;
mod parchemins;
mod perso;
mod pnj;
mod portes;
mod programme;
mod quetes;
mod registre;
mod regles;
mod sac;
mod sol;
mod suivi;
mod transports;
mod tri;
mod voyages;
mod vue;

use anyhow::{Context, Result};
use axum::{Router, extract::{State, WebSocketUpgrade}, http::HeaderMap, response::Response, routing::{any, get}};
use bibliotheque::{Bibliotheque, General};
use commun::{carte::Carte, langue::Textes, lien, noms::Noms, service, ticket::{Guichet, maintenant}};
use monde::{Monde, Ordre, Socle};
use portes::Portes;
use suivi::Suivi;
use std::{env, path::Path, sync::{Arc, Mutex, OnceLock, atomic::Ordering, mpsc}, thread, time::Instant};
use tracing::{error, info};

#[tokio::main]
async fn main() -> Result<()> {
    service::repondre_a_docker().await;
    service::ouvrir_le_journal();
    let base = service::ouvrir_la_base().await?;
    sqlx::migrate!().run(&base).await?;
    if let Some((data, remplacer)) = service::import_demande() { return import::importer(&base, &data, remplacer).await }

    let debut = Instant::now();
    let socle = Arc::new(ouvrir_le_socle(Path::new("."))?);
    info!("Carte lue et vérifiée : {} x {} cases en {} ms", socle.carte.largeur, socle.carte.hauteur, debut.elapsed().as_millis());
    let lire = |nom: &str| env::var(nom).with_context(|| format!("Réglage {nom} manquant"));
    let guichet = Mutex::new(Guichet::new(&lire("SERVEUR")?, &lire("CLE")?)?);

    let (registre, ecrivain) = registre::ouvrir(base.clone());
    let (vers_monde, ordres) = mpsc::channel();
    let general = General { adresse: env::var("GENERAL").unwrap_or("general:9080".into()), serveur: lire("SERVEUR")?, cle: lire("CLE")? };
    let mut w = Monde::nouveau(socle.clone(), registre.clone(), registre::guildes(&base).await?)?;
    w.cadeaux = suivi::en_attente(&base).await?;
    w.etals = registre::etals(&base, &socle.regles).await?;
    w.bibliotheque = Bibliotheque::nouvelle(Some(bibliotheque::ouvrir(general, vers_monde.clone())));
    let (vivant, monde_fini) = tokio::sync::oneshot::channel::<()>();
    let fil = thread::Builder::new().name("monde".into()).spawn(move || { let _vivant = vivant; w.tourner(ordres) })?;
    info!("Le monde se partage {} cœurs", rayon::current_num_threads());

    let (l, h) = socle.carte.secteurs();
    let portes = Arc::new(Portes { socle: socle.clone(), guichet, monde: vers_monde.clone(), registre: registre.clone(),
        sols: (0..l * h).map(|_| OnceLock::new()).collect(), liens: Default::default(), visites: Default::default(), entrees: lien::Entrees::ouvrir()? });
    let suivi = suivi::routes(Suivi { base: base.clone(), portes: portes.clone(), debut: maintenant(), avant: Default::default() });
    let routes = Router::new().route("/jeu", any(entrer)).with_state(portes).merge(suivi)
        .route("/etat", get(move || async move { socle.joueurs.load(Ordering::Relaxed).to_string() }));
    // Si le monde s'arrête sur une erreur, tout le programme s'arrête, et Docker le relance.
    tokio::select! { r = service::servir(routes, base.clone()) => r?, _ = monde_fini => error!("Le monde s'est arrêté") }

    // Le monde donne tous ses personnages à sauvegarder, puis on attend qu'ils soient écrits.
    let _ = vers_monde.send(Ordre::Arreter);
    let fin = tokio::task::spawn_blocking(move || fil.join()).await?;
    let _ = registre.send(registre::Demande::Fermer);
    ecrivain.await?;
    base.close().await;
    fin.ok().context("Le monde s'est arrêté sur une erreur")?;
    info!("Arrêté proprement");
    Ok(())
}

fn ouvrir_le_socle(ici: &Path) -> Result<Socle> {
    let carte = Carte::charger(&ici.join("carte"))?;
    let regles = regles::Regles::charger(&ici.join("regles"), &carte, &Textes::charger(&ici.join("regles"))?)?;
    Ok(Socle { atlas: std::fs::read(ici.join("carte/atlas.png")).context("atlas.png introuvable")?, chemins: chemin::Chemins::nouveau(&carte), carte, regles, noms: Noms::charger(&ici.join("regles/noms_interdits.txt"))?, joueurs: Default::default() })
}

async fn entrer(State(p): State<Arc<Portes>>, h: HeaderMap, ws: WebSocketUpgrade) -> Response {
    p.entrees.clone().accueillir(&h, ws, lien::MESSAGE_JEU, move |ws, _| portes::accueillir(p, ws))
}
