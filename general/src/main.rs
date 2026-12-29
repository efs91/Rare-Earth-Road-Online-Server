//! Serveur général : les comptes et la liste des serveurs de jeu, communs à tout.
mod comptes;
mod courrier;
mod import;
mod programmes;
mod secret;
mod serveurs;
mod session;
mod suivi;

use anyhow::Result;
use axum::{Router, extract::{State, WebSocketUpgrade}, http::HeaderMap, response::Response, routing::{any, post}};
use commun::{langue::Textes, lien, noms::Noms, service};
use session::General;
use std::{path::Path, sync::Arc};
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    service::repondre_a_docker().await;
    service::ouvrir_le_journal();
    let base = service::ouvrir_la_base().await?;
    sqlx::migrate!().run(&base).await?;
    if let Some((data, remplacer)) = service::import_demande() { return import::importer(&base, &data, remplacer).await }
    let general = Arc::new(General {
        base: base.clone(),
        textes: Textes::charger(Path::new("regles"))?,
        noms: Noms::charger(Path::new("regles/noms_interdits.txt"))?,
        courrier: courrier::Courrier::ouvrir()?,
        serveurs: serveurs::ouvrir()?,
        limites: Default::default(),
        entrees: lien::Entrees::ouvrir()?,
    });
    service::servir(Router::new().route("/general", any(entrer)).route("/programmes", post(programmes::repondre)).with_state(general.clone()).merge(suivi::routes(general)), base.clone()).await?;
    base.close().await;
    info!("Arrêté proprement");
    Ok(())
}

async fn entrer(State(g): State<Arc<General>>, h: HeaderMap, ws: WebSocketUpgrade) -> Response {
    g.entrees.clone().accueillir(&h, ws, lien::MESSAGE_COMPTE, move |ws, ip| session::accueillir(g, ws, ip))
}
