//! Pour le site de suivi : la liste des serveurs de jeu et les comptes. Mots de passe, codes et connexions gardées ne sortent jamais d'ici.
use crate::session::General;
use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use commun::service;
use serde_json::{Value, json};
use std::sync::Arc;
use tracing::warn;

pub fn routes(g: Arc<General>) -> Router {
    service::pour_le_suivi(Router::new().route("/suivi/serveurs", get(serveurs)).route("/suivi/comptes", get(comptes)).with_state(g))
}

async fn serveurs(State(g): State<Arc<General>>) -> Json<Value> {
    Json(g.serveurs.iter().filter(|s| !s.cache).map(|s| json!({"id": s.id, "nom": s.nom, "genre": s.genre, "interne": s.interne, "ouvert": s.ouvert()})).collect())
}

/// Dans la même forme que donnees.py du site (_comptes).
async fn comptes(State(g): State<Arc<General>>) -> Result<String, StatusCode> {
    sqlx::query_scalar("select coalesce(json_agg(json_build_object('id', id, 'nom', nom, 'login', identifiant, 'email', coalesce(email, email_attente, ''),
        'confirme', confirme, 'admin', admin, 'cree', cree, 'langue', langue)), '[]')::text from comptes")
        .fetch_one(&g.base).await.map_err(|e| { warn!("Site de suivi : {e}"); StatusCode::SERVICE_UNAVAILABLE })
}
