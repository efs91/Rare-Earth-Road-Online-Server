//! Reprend les comptes de l'ancien serveur (data/comptes.json et data/rpg/programmes), sans jamais y écrire.
use crate::secret;
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sqlx::PgPool;
use std::{fs, path::Path};
use tracing::info;

fn lire(f: &Path) -> Result<Value> {
    serde_json::from_slice(&fs::read(f).with_context(|| format!("{} introuvable", f.display()))?).with_context(|| format!("{} illisible", f.display()))
}

/// Tout ou rien : à la première erreur, ou si un total est faux, la base reste comme avant.
pub async fn importer(base: &PgPool, data: &Path, remplacer: bool) -> Result<()> {
    let source = lire(&data.join("comptes.json"))?;
    let comptes = source["users"].as_object().context("comptes.json : pas de comptes")?;
    let mut t = base.begin().await?;
    let deja: i64 = sqlx::query_scalar("select count(*) from comptes").fetch_one(&mut *t).await?;
    if deja > 0 {
        if !remplacer { bail!("Il y a déjà {deja} comptes ici. Pour tout effacer et refaire l'import, ajouter --remplacer") }
        sqlx::query("truncate comptes cascade").execute(&mut *t).await?;
    }
    let mut jetons = 0;
    for (id, c) in comptes {
        let texte = |k: &str| c[k].as_str().unwrap_or("");
        let nombre = |k: &str| c[k].as_f64().unwrap_or(0.0) as i64;
        ensure!(texte("id") == id && !texte("login").is_empty() && !texte("hash").is_empty() && !texte("salt").contains('$'), "Compte {id} incomplet");
        sqlx::query("insert into comptes (id, nom, identifiant, email, email_attente, mdp, admin, confirme, langue, cree)
            values ($1, $2, $3, nullif($4, ''), nullif($5, ''), $6, $7, $8, $9, $10)")
            .bind(id).bind(texte("name")).bind(texte("login")).bind(texte("email")).bind(texte("pending_email"))
            .bind(format!("ancien${}${}", texte("salt"), texte("hash"))).bind(c["admin"] == true).bind(c["confirmed"] == true)
            .bind(if texte("langue") == "en" { "en" } else { "fr" }).bind(nombre("created")).execute(&mut *t).await.with_context(|| format!("Compte {id}"))?;
        for j in c["tokens"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            jetons += sqlx::query("insert into jetons (empreinte, compte) values ($1, $2) on conflict do nothing").bind(secret::empreinte(j)).bind(id).execute(&mut *t).await?.rows_affected();
        }
    }
    let mut attendus = 0;
    let dossier = data.join("rpg/programmes");
    if dossier.is_dir() {
        for f in fs::read_dir(&dossier)? {
            let f = f?.path();
            let nom = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let Some(id) = nom.strip_prefix("compte_").and_then(|n| n.strip_suffix(".json")) else { continue };
            for (nom, briques) in lire(&f)?.as_object().context("programmes illisibles")? {
                attendus += 1;
                sqlx::query("insert into programmes (compte, nom, briques) values ($1, $2, $3)").bind(id).bind(nom).bind(briques).execute(&mut *t).await?;
            }
        }
    }
    let (n, email, bons, j, p): (i64, i64, i64, i64, i64) = sqlx::query_as("select count(*), count(email), count(*) filter (where confirme),
        (select count(*) from jetons), (select count(*) from programmes) from comptes").fetch_one(&mut *t).await?;
    let compte = |f: &dyn Fn(&Value) -> bool| comptes.values().filter(|c| f(c)).count() as i64;
    ensure!((n, email, bons, j as u64, p) == (comptes.len() as i64, compte(&|c| c["email"].as_str().is_some_and(|e| !e.is_empty())), compte(&|c| c["confirmed"] == true), jetons, attendus),
        "Totaux différents : rien n'est gardé");
    t.commit().await?;
    info!("Import juste : {n} comptes ({email} avec un e-mail, {bons} confirmés), {j} connexions gardées, {p} programmes");
    Ok(())
}
