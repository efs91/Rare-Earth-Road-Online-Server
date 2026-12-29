//! Les règles du jeu : regles.json (le même fichier que dans les jeux), et ce que la grande carte y change.
use crate::{briques::Briques, catalogue::Catalogue, chemin::{Point, centre}, objets::est_une_piece, quetes::Quete};
use anyhow::{Context, Result, ensure};
use indexmap::IndexMap;
use commun::{carte::Carte, langue::{Textes, m}};
use md5::{Digest, Md5};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::HashMap, fs, path::Path};

pub struct Regles {
    r: Value,
    /// Sections remplacées par la carte : villes, PNJ, vitesse de marche...
    carte: Value,
    /// Ce que le jeu compare avec ses propres fichiers : règles, puis codes des textes (LinkNode.version).
    pub version: String,
    pub textes: Textes,
    /// La forme des briques et leurs menus.
    pub briques: Briques,
    /// Ce dont les combats se servent sans arrêt.
    pub c: Catalogue,
    /// Les armes, armures et bijoux de chaque degré.
    pieces: HashMap<i64, Vec<String>>,
    pub quetes: IndexMap<String, Quete>,
    /// Où sont les PNJ, les villes et les lieux des quêtes.
    places: HashMap<String, Point>,
}

/// Dans regles.json, les textes à afficher sont en français : ils deviennent des codes (rpg_data.gd, _codes).
const TEXTES: [&str; 9] = ["label", "desc", "texte", "niveaux", "donjon", "reponse", "aide", "fin", "nom"];
const LISTES: [&str; 2] = ["r.elements", "r.emplacements_labels"];

fn codes(v: &mut Value, chemin: &str) {
    match v {
        Value::Array(l) => for (i, v) in l.iter_mut().enumerate() { codes(v, &format!("{chemin}.{i}")) },
        Value::Object(d) => {
            let mut role = None;
            for (k, v) in d.iter_mut() {
                let ici = format!("{chemin}.{k}");
                match v {
                    Value::Object(_) | Value::Array(_) => codes(v, &ici),
                    Value::String(t) if !t.is_empty() => {
                        if k == "role" && chemin.starts_with("r.pnj.") { role = Some(m(&ici, &[])) }
                        else if TEXTES.contains(&k.as_str()) || LISTES.contains(&chemin) { *t = m(&ici, &[]) }
                    }
                    _ => {}
                }
            }
            if let Some(r) = role { d.insert("role_nom".into(), r.into()); }
        }
        _ => {}
    }
}

fn md5(t: &str) -> String { Md5::digest(t.as_bytes()).iter().map(|o| format!("{o:02x}")).take(5).collect() }

impl Regles {
    pub fn charger(dossier: &Path, carte: &Carte, textes: &Textes) -> Result<Self> {
        let texte = fs::read_to_string(dossier.join("regles.json")).context("regles.json introuvable")?.replace('\r', "");
        let mut r: Value = serde_json::from_str(&texte).context("regles.json illisible")?;
        codes(&mut r, "r");
        let version = format!("{}-{}", md5(&texte), md5(&textes.codes().collect::<Vec<_>>().join(",")));
        let c = Catalogue::deserialize(&r).context("regles.json : règles des combats")?;
        let mut pieces: HashMap<i64, Vec<String>> = HashMap::new();
        for (id, d) in r["objets"].as_object().into_iter().flatten().filter(|(_, d)| est_une_piece(d)) { pieces.entry(n(&d["degre"], 0.0) as i64).or_default().push(id.clone()) }
        let propre = &carte.infos["propre"];
        let mut places = HashMap::new();
        for (id, p) in carte.infos["lieux"].as_object().into_iter().flatten() { places.insert(id.clone(), Point::new(n(&p[0], 0.0) as f32, n(&p[1], 0.0) as f32)); }
        for (id, v) in propre.get("villes").unwrap_or(&r["villes"]).as_object().into_iter().flatten() { places.insert(id.clone(), centre((n(&v["x"], 0.0) as i32, n(&v["y"], 0.0) as i32))); }
        for (id, p) in carte.infos["pnj"].as_object().into_iter().flatten() { places.insert(id.clone(), Point::new(n(&p[0], 0.0) as f32, n(&p[1], 0.0) as f32)); }
        let quetes = IndexMap::<String, Quete>::deserialize(&r["quetes"]).context("regles.json : quêtes")?;
        for (id, q) in &quetes { for ou in q.endroits() { ensure!(places.contains_key(ou), "Quête {id} : {ou} n'est nulle part") } }
        let briques = Briques::charger(dossier, textes)?;
        Ok(Self { c, pieces, quetes, places, carte: propre.clone(), r, version, textes: textes.clone(), briques })
    }

    pub fn section(&self, k: &str) -> &Value { &self.r[k] }
    /// La même section, vue par la grande carte (RpgWorld.map_section).
    pub fn de_la_carte(&self, k: &str) -> &Value { self.carte.get(k).unwrap_or(&self.r[k]) }
    pub fn nombre(&self, section: &str, k: &str, defaut: f64) -> f64 { self.r[section][k].as_f64().unwrap_or(defaut) }
    /// Où est ce PNJ, cette ville ou ce lieu.
    pub fn place(&self, id: &str) -> Option<Point> { self.places.get(id).copied() }
    pub fn objet(&self, id: &str) -> &Value { &self.r["objets"][id] }
    pub fn pieces(&self, degre: i64) -> &[String] { self.pieces.get(&degre).map_or(&[], Vec::as_slice) }
    pub fn competence(&self, id: &str) -> &Value { &self.r["competences"][id] }
    pub fn rarete(&self, i: i64) -> &Value {
        let l = self.r["raretes"].as_array().map_or(&[][..], Vec::as_slice);
        l.get(i.clamp(0, l.len() as i64 - 1) as usize).unwrap_or(&Value::Null)
    }
    pub fn pile(&self, id: &str) -> i64 { self.objet(id)["pile"].as_f64().unwrap_or(1.0) as i64 }
    pub fn places_du_sac(&self) -> usize { self.nombre("inventaire", "places", 30.0) as usize }
}

pub fn n(v: &Value, defaut: f64) -> f64 { v.as_f64().unwrap_or(defaut) }
pub fn t(v: &Value) -> &str { v.as_str().unwrap_or("") }
