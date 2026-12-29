//! Le démarrage et l'arrêt, pareils pour tous les serveurs.
use anyhow::{Context, Result, ensure};
use axum::{Router, extract::Request, http::StatusCode, middleware::{Next, from_fn}, response::IntoResponse, routing::get};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, postgres::{PgConnectOptions, PgPoolOptions}};
use std::{env, path::PathBuf, time::Duration};
use tokio::{io::{AsyncReadExt, AsyncWriteExt}, net::{TcpListener, TcpStream}, time::{sleep, timeout}};
use tracing::{info, warn};

const PORT: u16 = 9080;

/// Docker lance le programme avec « --sante » pour savoir s'il va bien. À appeler en premier dans main.
pub async fn repondre_a_docker() {
    if env::args().any(|a| a == "--sante") {
        let ok = matches!(timeout(Duration::from_secs(4), demander_sante()).await, Ok(Ok(())));
        std::process::exit(if ok { 0 } else { 1 });
    }
}

async fn demander_sante() -> Result<()> { poser(&format!("127.0.0.1:{PORT}"), "/sante", "").await.map(|_| ()) }

/// Une question à un autre de nos serveurs, sur le réseau privé de Docker. Rend le texte de sa réponse.
pub async fn poser(adresse: &str, chemin: &str, corps: &str) -> Result<String> {
    let question = async {
        let mut lien = TcpStream::connect(adresse).await?;
        let methode = if corps.is_empty() { "GET" } else { "POST" };
        lien.write_all(format!("{methode} {chemin} HTTP/1.0\r\nContent-Length: {}\r\n\r\n{corps}", corps.len()).as_bytes()).await?;
        let mut r = String::new();
        lien.read_to_string(&mut r).await?;
        Ok::<_, anyhow::Error>(r)
    };
    let r = timeout(Duration::from_secs(5), question).await.context("pas de réponse")??;
    let (tete, corps) = r.split_once("\r\n\r\n").context("réponse mal formée")?;
    ensure!(tete.split(' ').nth(1) == Some("200"), "réponse : {}", tete.lines().next().unwrap_or(""));
    Ok(corps.into())
}

/// « --importer dossier [--remplacer] » : reprendre les données de l'ancien serveur, puis s'arrêter.
pub fn import_demande() -> Option<(PathBuf, bool)> {
    let a: Vec<String> = env::args().collect();
    let i = a.iter().position(|x| x == "--importer")?;
    Some((a.get(i + 1)?.into(), a.iter().any(|x| x == "--remplacer")))
}

pub fn ouvrir_le_journal() {
    tracing_subscriber::fmt().with_target(false).with_ansi(false).init();
}

/// Ouvre la base de données du service. PostgreSQL peut mettre un moment à démarrer : on insiste pendant une minute.
pub async fn ouvrir_la_base() -> Result<PgPool> {
    let lire = |nom: &str| env::var(nom).with_context(|| format!("Réglage {nom} manquant"));
    let options = PgConnectOptions::new()
        .host(&lire("BASE_HOTE")?)
        .database(&lire("BASE_NOM")?)
        .username(&lire("BASE_NOM")?)
        .password(&lire("BASE_MDP")?);
    for essai in 1.. {
        match PgPoolOptions::new().max_connections(16).acquire_timeout(Duration::from_secs(5)).connect_with(options.clone()).await {
            Ok(base) => return Ok(base),
            Err(e) if essai < 30 => {
                warn!("Base de données pas encore prête : {e}");
                sleep(Duration::from_secs(2)).await;
            }
            Err(e) => return Err(e).context("Base de données injoignable"),
        }
    }
    unreachable!()
}

/// Répond jusqu'à ce que Docker demande l'arrêt, puis rend la main pour tout sauvegarder.
pub async fn servir(routes: Router, base: PgPool) -> Result<()> {
    let routes = routes.route("/sante", get(move || sante(base.clone())));
    let ecoute = TcpListener::bind(("0.0.0.0", PORT)).await?;
    info!("Prêt");
    axum::serve(ecoute, routes).with_graceful_shutdown(arret_demande()).await?;
    Ok(())
}

/// Les pages du site de suivi : il montre la clé CLE_SUIVI à chaque question. Sans ce réglage, elles n'existent pas.
pub fn pour_le_suivi(routes: Router) -> Router {
    let cle = env::var("CLE_SUIVI").unwrap_or_default();
    if cle.len() < 32 { return Router::new() }
    // On compare des empreintes : le temps de réponse n'apprend rien sur la clé.
    let bonne: [u8; 32] = Sha256::digest(&cle).into();
    routes.route_layer(from_fn(move |q: Request, suite: Next| async move {
        let donnee: [u8; 32] = Sha256::digest(q.headers().get("x-cle").map_or(&[][..], |c| c.as_bytes())).into();
        if donnee == bonne { suite.run(q).await } else { StatusCode::FORBIDDEN.into_response() }
    }))
}

async fn sante(base: PgPool) -> StatusCode {
    match timeout(Duration::from_secs(3), sqlx::query("select 1").execute(&base)).await {
        Ok(Ok(_)) => StatusCode::OK,
        _ => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn arret_demande() {
    #[cfg(unix)]
    {
        let mut fin = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal d'arrêt");
        tokio::select! { _ = fin.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
    info!("Arrêt demandé");
}
