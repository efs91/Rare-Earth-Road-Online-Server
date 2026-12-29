//! Les programmes gardés sous un nom, pour les serveurs de jeu.
use crate::session::General;
use anyhow::{Result, ensure};
use axum::{extract::State, http::StatusCode};
use commun::courrier::{Demande, Quoi};
use serde_json::Value;
use sqlx::PgPool;
use std::sync::Arc;
use tracing::warn;

const PROGRAMMES_MAX: i64 = 20;

pub async fn repondre(State(g): State<Arc<General>>, corps: String) -> Result<String, StatusCode> {
    let cle_de = |id: &str| g.serveurs.iter().find(|s| s.id == id).map(|s| s.cle.clone());
    let d = Demande::lire(&corps, cle_de).map_err(|_| StatusCode::FORBIDDEN)?;
    let r = faire(&g.base, &d).await.and_then(|l| Ok(serde_json::to_string(&l)?));
    r.map_err(|e| { warn!("Programmes de {} : {e:#}", d.compte); StatusCode::INTERNAL_SERVER_ERROR })
}

async fn faire(base: &PgPool, d: &Demande) -> Result<Vec<(String, Value)>> {
    match &d.quoi {
        Quoi::Lire => return Ok(sqlx::query_as("select nom, briques from programmes where compte = $1 order by place").bind(&d.compte).fetch_all(base).await?),
        Quoi::Garder { nom, briques } => {
            let n = sqlx::query("insert into programmes (compte, nom, briques) select $1, $2, $3 where exists (select from programmes where compte = $1 and nom = $2) or (select count(*) from programmes where compte = $1) < $4
                on conflict (compte, nom) do update set briques = excluded.briques").bind(&d.compte).bind(nom).bind(briques).bind(PROGRAMMES_MAX).execute(base).await?.rows_affected();
            ensure!(n == 1, "déjà {PROGRAMMES_MAX} programmes");
        }
        Quoi::Effacer { nom } => { sqlx::query("delete from programmes where compte = $1 and nom = $2").bind(&d.compte).bind(nom).execute(base).await?; }
    }
    Ok(vec![])
}
