//! Les tables de regles.json dont les combats se servent sans arrêt, lues une fois pour toutes.
use crate::combat::{Element, Quoi};
use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, de::Error};
use std::collections::HashMap;

/// Godot écrit parfois 5.0 pour 5. Une vraie fraction serait une perte : on refuse.
pub fn entier<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    let x = f64::deserialize(d)?;
    if x.fract() == 0.0 && x.abs() < 9e15 { Ok(x as i64) } else { Err(D::Error::custom(format!("{x} n'est pas un nombre entier"))) }
}
fn un() -> f64 { 1.0 }

#[derive(Deserialize)]
pub struct Catalogue {
    pub stats: Stats,
    pub progression: Progression,
    pub etats: Etats,
    pub variantes: HashMap<Variante, Force>,
    pub variante_chance: HashMap<Variante, f64>,
    #[serde(rename = "monstres")] pub especes: IndexMap<String, Espece>,
    pub competences: IndexMap<String, Competence>,
    pub arbres: IndexMap<String, Arbre>,
    pub gestes: Gestes,
    pub chevaux: IndexMap<String, Cheval>,
    pub familiers: IndexMap<String, Familier>,
    pub transports: IndexMap<String, Chariot>,
    pub commerce: Commerce,
}

/// Les valeurs par défaut sont celles de Godot quand regles.json ne dit rien.
#[derive(Deserialize)]
#[serde(default)]
pub struct Stats {
    pub taux_base: f64, pub mob_taux: [f64; 2], pub esquive: f64, pub esquive_max: f64, pub defense_a: f64, pub defense_b: f64, pub critique_x: f64,
    pub ecart_degats: f64, pub ecart_degats_libre: f64, pub ecart_degats_min: f64, pub poison_x: f64, pub poison_unique: f64,
    pub delai_hors_combat: f64, pub regen_vie: f64, pub regen_mana: f64,
}
impl Default for Stats {
    fn default() -> Self {
        Self { taux_base: 10.0, mob_taux: [14.0, 0.95], esquive: 0.06, esquive_max: 0.5, defense_a: 40.0, defense_b: 8.0, critique_x: 2.0, ecart_degats: 0.0, ecart_degats_libre: 5.0,
            ecart_degats_min: 0.1, poison_x: 1.0, poison_unique: 1.0, delai_hors_combat: 5.0, regen_vie: 0.0, regen_mana: 0.03 }
    }
}

#[derive(Deserialize)]
#[serde(default)]
pub struct Progression {
    #[serde(deserialize_with = "entier")] pub niveau_max: i64,
    pub xp_mob_base: f64, pub xp_mob_exp: f64, pub sp_niveau: Vec<f64>, pub sp_chasse: f64, pub sp_ecart_max: f64, pub sp_ecart_xp: f64, pub sp_ecart_sp: f64,
    #[serde(deserialize_with = "entier")] pub points_par_niveau: i64,
    pub ecart_libre: f64, pub ecart_malus: f64, pub fort_x: f64, pub fort_seuil: f64, pub fort_malus: f64, pub mort_perte_xp: f64,
    #[serde(deserialize_with = "entier")] pub maitrise_totale: i64,
    #[serde(deserialize_with = "entier")] pub sp_maitrise_base: i64,
    #[serde(deserialize_with = "entier")] pub palier_rang: i64,
    pub maitrise_competence: f64, pub rang_puissance: f64, pub rang_effet: f64,
}
impl Default for Progression {
    fn default() -> Self {
        Self { niveau_max: 100, xp_mob_base: 0.0, xp_mob_exp: 1.0, sp_niveau: vec![], sp_chasse: 0.7, sp_ecart_max: 9.0, sp_ecart_xp: 0.1, sp_ecart_sp: 0.1, points_par_niveau: 3, ecart_libre: 3.0,
            ecart_malus: 0.1, fort_x: 1.5, fort_seuil: 10.0, fort_malus: 0.0, mort_perte_xp: 0.02, maitrise_totale: 300, sp_maitrise_base: 40, palier_rang: 10, maitrise_competence: 0.02,
            rang_puissance: 0.2, rang_effet: 0.1 }
    }
}

/// Ce qu'un coup d'un élément peut donner.
#[derive(Deserialize)]
pub struct EtatDonne {
    pub etat: Quoi, pub label: String, pub chance: f64, pub duree: f64,
    #[serde(default)] pub part: f64,
    #[serde(default)] pub ralenti: f64,
    #[serde(default)] pub ralenti_joueur: f64,
    #[serde(default)] pub ralenti_duree: f64,
    #[serde(default)] pub esquive: f64,
    #[serde(default)] pub defense: f64,
}
#[derive(Deserialize)]
pub struct Etats { pub feu: EtatDonne, pub glace: EtatDonne, pub foudre: EtatDonne, pub terre: EtatDonne, pub impregnation: f64, pub resistance: f64, pub immunises: Vec<Variante>, pub monstres: HashMap<String, f64> }
impl Etats {
    pub fn de(&self, e: Element) -> &EtatDonne { match e { Element::Feu => &self.feu, Element::Glace => &self.glace, Element::Foudre => &self.foudre, Element::Terre => &self.terre } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variante { Normal, Champion, Geant, Unique, Groupe }
impl Variante {
    pub fn nom(self) -> &'static str { match self { Self::Normal => "normal", Self::Champion => "champion", Self::Geant => "geant", Self::Unique => "unique", Self::Groupe => "groupe" } }
}
#[derive(Deserialize)]
pub struct Force { pub label: String, pub vie: f64, pub degats: f64, pub xp: f64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Comportement { Passif, Defensif, Agressif, Collectif }

#[derive(Deserialize)]
pub struct Espece {
    pub label: String,
    #[serde(deserialize_with = "entier")] pub niveau: i64,
    pub comportement: Comportement, pub couleur: String, pub vie: f64, pub degats: f64,
    #[serde(default)] pub magie: bool,
    pub defense: f64, pub portee: f64, pub vitesse: f64, pub detection: f32, pub cadence: f64, pub reapparition: f64,
    pub element: Option<Element>,
    #[serde(default)] pub unique: bool,
    /// Certaines espèces ont beaucoup plus de champions et de géants.
    #[serde(default = "un")] pub variantes_x: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Genre { Attaque, Elan, Multi, Zone, Debuff, Soin, Buff, Passif }

#[derive(Deserialize)]
pub struct Competence {
    pub label: String,
    #[serde(default)] pub desc: String,
    pub arbre: String,
    #[serde(rename = "type")] pub genre: Genre,
    #[serde(deserialize_with = "entier")] pub maitrise: i64,
    pub sp: f64, pub mana: f64, pub recharge: f64, pub portee: f64,
    #[serde(default = "un")] pub mult: f64,
    #[serde(deserialize_with = "entier")] pub rangs: i64,
    #[serde(default)] pub magique: bool,
    #[serde(default)] pub ralenti: f64,
    #[serde(default)] pub duree: f64,
    pub stat: Option<Quoi>,
    #[serde(default)] pub bonus: f64,
    #[serde(default)] pub bonus_rangs: Vec<f64>,
    pub valeur: Option<f64>, pub rayon: Option<f32>, pub coups: Option<usize>,
    /// Le dessin, partagé avec une autre compétence.
    pub fx: Option<String>,
}

#[derive(Deserialize)]
pub struct Arbre { pub label: String, pub armes: Vec<String> }

/// Quand porte chaque coup d'un geste, en secondes (version 3D).
#[derive(Deserialize)]
pub struct Gestes { pub heros: HashMap<String, Vec<f64>>, pub monstres: HashMap<String, f64>, pub selle: HashMap<String, f64> }

#[derive(Deserialize)]
pub struct Cheval { pub label: String, #[serde(deserialize_with = "entier")] pub niveau: i64, #[serde(deserialize_with = "entier")] pub prix: i64, pub vitesse: f64, pub vie: f64 }

#[derive(Deserialize)]
pub struct Familier {
    pub label: String, pub desc: String, pub couleur: String, pub vitesse: f64,
    /// Jusqu'où il ramasse, autour de son maître (0 : il ne ramasse pas), et la part de vie qu'il rend en combat.
    pub portee: f32, #[serde(default)] pub soin: f64,
}

fn brun() -> String { "#a1887f".into() }
/// Un transport de marchand ou de voleur.
#[derive(Deserialize)]
pub struct Chariot {
    pub label: String, #[serde(default = "brun")] pub couleur: String, #[serde(deserialize_with = "entier")] pub caisses: i64, pub vie: f64, pub vitesse: f64,
    #[serde(deserialize_with = "entier")] pub prix: i64, #[serde(deserialize_with = "entier")] pub niveau_metier: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Metier { Marchand, Chasseur, Voleur }
impl Metier {
    pub fn lire(t: &str) -> Option<Self> { Some(match t { "marchand" => Self::Marchand, "chasseur" => Self::Chasseur, "voleur" => Self::Voleur, _ => return None }) }
    /// Le voleur contre les deux autres.
    pub fn ennemi(self, b: Self) -> bool { (self == Self::Voleur) != (b == Self::Voleur) }
    /// Les chasseurs n'ont pas de transport.
    pub fn transporte(self) -> bool { self != Self::Chasseur }
}
#[derive(Deserialize)]
pub struct MetierDit { pub label: String, pub desc: String }

#[derive(Deserialize)]
pub struct Commerce {
    pub metiers: HashMap<Metier, MetierDit>,
    /// Points qu'il faut pour chaque niveau de métier.
    pub niveaux: Vec<f64>,
    pub bonus_niveau: f64, pub distance_prix: f64, pub prix_receleur: f64, pub part_chasseur: f64, pub ecart_niveau: f64, pub protection: f64,
    pub bandits_max: f64, pub danger_valeur: [f64; 2], pub danger_caisses: f64, pub bandits_niveau_min: f64, pub bandits_route: [f64; 2], pub duree_caisses: f64, pub perte_caisses: f64,
}
