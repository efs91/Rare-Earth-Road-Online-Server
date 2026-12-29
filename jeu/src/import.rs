//! Reprend le monde principal de l'ancien serveur (data/rpg/main), sans jamais y écrire.
use crate::perso::Perso;
use anyhow::{Context, Result, bail, ensure};
use serde_json::Value;
use sqlx::PgPool;
use std::{fs, path::Path};
use tracing::info;

fn lire(f: &Path) -> Result<Value> {
    serde_json::from_slice(&fs::read(f).with_context(|| format!("{} introuvable", f.display()))?).with_context(|| format!("{} illisible", f.display()))
}

/// Les mêmes données ? 5 et 5.0, c'est pareil. Rend l'endroit de la première différence.
fn difference(a: &Value, b: &Value, ou: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => x.keys().chain(y.keys()).find_map(|k| match (x.get(k), y.get(k)) {
            (Some(a), Some(b)) => difference(a, b, &format!("{ou}.{k}")),
            _ => Some(format!("{ou}.{k}")),
        }),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (a, b))| difference(a, b, &format!("{ou}[{i}]"))),
        _ if a == b || (a.is_number() && a.as_f64() == b.as_f64()) => None,
        _ => Some(ou.into()),
    }
}

/// Nombre d'objets, et l'or.
fn totaux<'a>(l: impl Iterator<Item = &'a Perso>) -> (usize, i64) { l.fold((0, 0), |(n, or), p| (n + p.objets().count(), or + p.or)) }

/// Tout ou rien : à la première différence, la base reste comme avant.
pub async fn importer(base: &PgPool, data: &Path, remplacer: bool) -> Result<()> {
    let monde = data.join("rpg/main");
    let index = lire(&monde.join("monde.json"))?;
    let mut t = base.begin().await?;
    let deja: i64 = sqlx::query_scalar("select count(*) from personnages").fetch_one(&mut *t).await?;
    if deja > 0 {
        if !remplacer { bail!("Il y a déjà {deja} personnages ici. Pour tout effacer et refaire l'import, ajouter --remplacer") }
        sqlx::query("truncate personnages, guildes, reglages").execute(&mut *t).await?;
    }
    let mut sources = vec![];
    for (compte, ids) in index["comptes"].as_object().context("monde.json : pas de comptes")? {
        // Les élèves sans compte n'existent que dans les classes.
        let id_compte = compte.strip_prefix("compte_").with_context(|| format!("Compte inconnu : {compte}"))?;
        for (place, id) in ids.as_array().context("monde.json abîmé")?.iter().enumerate() {
            let id = id.as_str().context("monde.json abîmé")?;
            let fichier = monde.join(format!("persos/{id}.json"));
            let mut source = lire(&fichier)?;
            // L'ancien serveur n'écrit ce fichier que quand on joue : sa date dit la dernière partie.
            let vu = fs::metadata(&fichier)?.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_secs_f64();
            ensure!(source["id"] == id && source["compte"] == compte.as_str(), "{id} : ce fichier est celui d'un autre");
            source["compte"] = id_compte.into();
            let p: Perso = serde_json::from_value(source.clone()).with_context(|| format!("{id} illisible"))?;
            sqlx::query("insert into personnages (id, compte, place, version, donnees, vu) values ($1, $2, $3, $4, $5::text::json, to_timestamp($6))")
                .bind(id).bind(id_compte).bind(place as i32 + 1).bind(p.version).bind(serde_json::to_string(&p)?).bind(vu).execute(&mut *t).await?;
            sources.push((source, p));
        }
    }
    let fichiers = fs::read_dir(monde.join("persos"))?.filter(|f| f.as_ref().is_ok_and(|f| f.path().extension().is_some_and(|e| e == "json"))).count();
    ensure!(fichiers == sources.len(), "{fichiers} fichiers de personnages, mais {} dans monde.json", sources.len());

    // Relu dans la base et comparé, valeur par valeur, avec les fichiers.
    let mut relus = vec![];
    for (source, p) in &sources {
        let garde: String = sqlx::query_scalar("select donnees::text from personnages where id = $1").bind(&p.id).fetch_one(&mut *t).await?;
        if let Some(ou) = difference(source, &serde_json::from_str(&garde)?, &p.id) { bail!("Différence : {ou}. Rien n'est gardé") }
        relus.push(serde_json::from_str::<Perso>(&garde)?);
    }
    let (objets, or) = totaux(relus.iter());
    ensure!((objets, or) == totaux(sources.iter().map(|(_, p)| p)), "Totaux différents : rien n'est gardé");

    let mut guildes = 0;
    let dossier = monde.join("guildes");
    if dossier.is_dir() {
        for f in fs::read_dir(&dossier)? {
            let f = f?.path();
            if f.extension().is_none_or(|e| e != "json") { continue }
            let g = lire(&f)?;
            sqlx::query("insert into guildes (id, donnees) values ($1, $2::text::json)").bind(g["id"].as_str().context("guilde sans numéro")?).bind(g.to_string()).execute(&mut *t).await?;
            guildes += 1;
        }
    }
    sqlx::query("insert into reglages (cle, valeur) values ('monde', $1::text::json)").bind(index["reglages"].to_string()).execute(&mut *t).await?;
    for (suite, cle) in [("personnages_numero", "next"), ("guildes_numero", "next_guilde")] {
        sqlx::query("select setval($1::text::regclass, $2, false)").bind(suite).bind(index[cle].as_f64().unwrap_or(1.0) as i64).execute(&mut *t).await?;
    }
    t.commit().await?;
    info!("Import juste : {} personnages, {objets} objets, {or} pièces d'or, {guildes} guilde(s)", relus.len());
    Ok(())
}
