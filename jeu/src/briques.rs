//! Les briques des programmes : leur forme et leurs menus (briques.json, tiré du jeu), le nettoyage d'un programme reçu (BlockDefs.sanitize),
//! et sa mise en ordre pour l'exécuter. Rien de ce qu'un joueur envoie n'est gardé tel quel.
use crate::regles::{n, t};
use anyhow::{Context, Result};
use commun::langue::{Textes, nombre};
use indexmap::IndexMap;
use rand::RngExt;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{collections::HashMap, fs, path::Path, sync::Arc};

const BLOCS_MAX: usize = 400;
const PROFONDEUR: usize = 12;
const PROFONDEUR_VALEUR: usize = 8;
const PILES_MAX: usize = 60;
const NOMS_MAX: usize = 30;

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Forme { Hat, Stack, C, C2, Bool, Value }

#[derive(Deserialize)]
struct Modele { forme: Forme, texte: String, cases: IndexMap<String, Value> }

#[derive(Deserialize)]
pub struct Briques { blocs: HashMap<String, Modele>, valeurs: HashMap<String, Modele>, menus: HashMap<String, Vec<(String, String)>>, defauts: Map<String, Value>, niveaux: Vec<String>, quoi: Vec<(String, String)>, zones: Vec<String>, interdits: Vec<String>, listes: Vec<String> }

fn numero() -> i64 { rand::rng().random_range(1..=0x4000_0000) }
pub fn debut(t: &str, combien: usize) -> &str { t.char_indices().nth(combien).map_or(t, |(i, _)| &t[..i]) }
/// Ce que Godot enlève au bord d'un texte (strip_edges).
pub fn propre(t: &str) -> &str { t.trim_matches(|c| c <= ' ') }

/// Un nombre écrit comme Godot (str) : « 5.0 », « 0.33 ».
pub fn ecrire(x: f64) -> String {
    if x == (x as i64) as f64 { return format!("{}.0", x as i64) }
    let rang = if x.abs() > 10.0 { x.abs().log10().floor() as usize } else { 0 };
    let s = format!("{x:.*}", 14usize.saturating_sub(rang));
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').into() } else { s }
}
/// str() de Godot, pour ce qu'un joueur a envoyé.
fn mot(v: &Value) -> String {
    match v {
        Value::String(t) => t.clone(),
        Value::Null => "<null>".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(x) => x.as_i64().map_or_else(|| ecrire(x.as_f64().unwrap_or(0.0)), |x| x.to_string()),
        _ => String::new(),
    }
}
fn entier(v: Option<&Value>, defaut: impl FnOnce() -> i64) -> i64 {
    match v { None => defaut(), Some(Value::String(t)) => t.parse().unwrap_or(0), Some(v) => n(v, 0.0) as i64 }
}
fn place(st: &Value, k: &str) -> f64 { st.get(k).map_or(20.0, |v| n(v, 0.0)).clamp(0.0, 4000.0) }
fn type_de(v: &Value) -> &str { v.get("t").map_or("", t) }
fn liste(v: Option<&Value>) -> &[Value] { v.and_then(Value::as_array).map_or(&[], Vec::as_slice) }

impl Briques {
    pub fn charger(dossier: &Path, textes: &Textes) -> Result<Self> {
        let mut b: Self = serde_json::from_slice(&fs::read(dossier.join("briques.json")).context("briques.json introuvable")?).context("briques.json illisible")?;
        // Les mots d'exemple des cases (« Bonjour ») : du vrai texte, que le joueur peut changer.
        for m in b.blocs.values_mut() { for v in m.cases.values_mut() { if let Value::String(x) = v { *x = textes.lire(x, "fr").into_owned() } } }
        Ok(b)
    }

    fn est_un_chapeau(&self, b: &Value) -> bool { self.blocs.get(type_de(b)).is_some_and(|m| m.forme == Forme::Hat) }
    fn choix(&self, menu: &str, v: &str) -> Option<&(String, String)> { self.menus.get(menu)?.iter().find(|c| c.0 == v) }
    /// Le texte d'un choix dans un menu.
    pub fn nom_du_choix(&self, menu: &str, v: &str) -> &str { self.choix(menu, v).or_else(|| self.menus.get(menu)?.first()).map_or("", |c| &c.1) }

    // ------------------------------------------------------------ nettoyer (BlockDefs.sanitize)

    pub fn nettoyer(&self, prog: &Value, textes: &Textes) -> Value {
        let tout = liste(Some(prog));
        let mut combien = 0;
        if !tout.iter().any(|b| matches!(type_de(b), "stack" | "vars" | "lvl" | "rep")) {   // ancien programme : une seule pile
            let mut l = self.pile(Some(prog), 0, &mut combien, textes);
            if l.first().map(type_de) != Some("start") { l.insert(0, json!({"id": numero(), "t": "start", "p": {}})) }
            return json!([{"t": "stack", "id": numero(), "x": 20.0, "y": 20.0, "c": l}]);
        }
        let mut s = vec![];
        if let Some(st) = tout.iter().find(|b| type_de(b) == "vars") { s.push(self.noms(st)) }
        // Le niveau en cours, et le programme de l'autre niveau, mis de côté.
        if let Some(st) = tout.iter().find(|b| type_de(b) == "lvl") {
            let cur = st.get("cur").map_or("dev", t);
            let cur = if self.niveaux.iter().any(|x| x == cur) { cur } else { "dev" };
            let mut gardes = Map::new();
            for x in self.niveaux.iter().filter(|x| *x != cur) { if let Some(l) = st.get("saved").and_then(|s| s.get(x)).and_then(Value::as_array) { gardes.insert(x.clone(), self.piles(l, &mut combien, textes).into()); } }
            s.push(json!({"t": "lvl", "cur": cur, "saved": gardes}));
        }
        s.extend(self.piles(tout, &mut combien, textes));
        s.into()
    }

    /// Les variables et les listes créées par le joueur.
    fn noms(&self, st: &Value) -> Value {
        let ajouter = |k: &str, max: usize, garder: &dyn Fn(&str) -> bool| {
            let mut l: Vec<String> = vec![];
            for x in liste(st.get(k)) { let x = mot(x); let x = debut(propre(&x), 20); if !x.is_empty() && l.len() < max && !l.iter().any(|y| y == x) && garder(x) { l.push(x.into()) } }
            l
        };
        let bon = |x: &str| { let bas = x.to_lowercase(); nombre(x).is_none() && !self.interdits.contains(&bas) && bas != "energie" && bas != "metal" };
        let mut v = json!({"t": "vars", "l": ajouter("l", NOMS_MAX, &bon), "w": ajouter("w", 80, &|_| true), "ls": ajouter("ls", NOMS_MAX, &|x| nombre(x).is_none() && !self.listes.contains(&x.to_lowercase()))});
        let sh = ajouter("sh", NOMS_MAX * 2, &|_| true);
        if !sh.is_empty() { v["sh"] = sh.into() }
        v
    }

    fn piles(&self, tout: &[Value], combien: &mut usize, textes: &Textes) -> Vec<Value> {
        let mut s = vec![];
        for st in tout.iter().filter(|st| type_de(st) == "rep") {
            if s.len() < PILES_MAX && let Some(x) = st.get("n").and_then(|x| self.valeur_propre(x, None, 0)) { s.push(json!({"t": "rep", "id": entier(st.get("id"), numero), "x": place(st, "x"), "y": place(st, "y"), "n": x})) }
        }
        for st in tout.iter().filter(|st| type_de(st) == "stack") {
            let c = self.pile(st.get("c"), 0, combien, textes);
            if c.is_empty() { continue }
            s.push(json!({"t": "stack", "id": entier(st.get("id"), numero), "x": place(st, "x"), "y": place(st, "y"), "c": c}));
            if s.len() >= PILES_MAX { break }
        }
        s
    }

    fn pile(&self, prog: Option<&Value>, profondeur: usize, combien: &mut usize, textes: &Textes) -> Vec<Value> {
        let mut s: Vec<Value> = vec![];
        if profondeur > PROFONDEUR { return s }
        for b in liste(prog) {
            let Some((genre, d)) = self.blocs.get_key_value(type_de(b)) else { continue };
            if d.forme == Forme::Hat && (profondeur > 0 || !s.is_empty()) { continue }   // un événement ne peut être qu'en haut d'une pile
            *combien += 1;
            if *combien > BLOCS_MAX { break }
            let mut p = Map::new();
            for (k, defaut) in &d.cases {
                let v = b.get("p").and_then(|p| p.get(k)).unwrap_or(defaut);
                let lu = |v: &Value| match v { Value::String(x) => Value::String(textes.lire(x, "fr").into_owned()), v => v.clone() };
                p.insert(k.clone(), match k.as_str() {
                    "cond" => condition_d_avant(v).and_then(|v| self.valeur_propre(&v, Some(Forme::Bool), 0)).unwrap_or(Value::Null),
                    "n" => self.case(v, 0),
                    "s" if !v.is_object() => debut(&textes.lire(&mot(v), "fr"), 60).into(),
                    _ if self.menus.contains_key(k) => { let x = mot(v); let x = debut(&x, 20); if self.choix(k, x).is_some() { x.into() } else { mot(defaut).into() } }
                    "v" | "l" => debut(&mot(v), 20).into(),
                    _ => self.case(&lu(v), 0),
                });
            }
            let mut x = json!({"id": entier(b.get("id"), numero), "t": genre, "p": p});
            if b.get("bp").is_some_and(|x| match x { Value::Bool(b) => *b, Value::String(t) => !t.is_empty(), x => n(x, 0.0) != 0.0 }) { x["bp"] = true.into() }
            if matches!(d.forme, Forme::C | Forme::C2) { x["c"] = self.pile(b.get("c"), profondeur + 1, combien, textes).into() }
            if d.forme == Forme::C2 { x["e"] = self.pile(b.get("e"), profondeur + 1, combien, textes).into() }
            s.push(x);
        }
        s
    }

    /// Une case : un texte (20 lettres) ou un bloc rond.
    fn case(&self, v: &Value, profondeur: usize) -> Value {
        if v.is_object() { return self.valeur_propre(v, Some(Forme::Value), profondeur).unwrap_or_else(|| "".into()) }
        debut(&mot(v), 20).into()
    }

    fn valeur_propre(&self, v: &Value, forme: Option<Forme>, profondeur: usize) -> Option<Value> {
        let (genre, d) = self.valeurs.get_key_value(type_de(v))?;
        if profondeur >= PROFONDEUR_VALEUR || forme.is_some_and(|f| f != d.forme) { return None }
        let mut s = Map::from_iter([("t".to_owned(), Value::from(genre.as_str()))]);
        for (k, sorte) in &d.cases {
            let sorte = t(sorte);
            let x = v.get(k).unwrap_or(&self.defauts[sorte]);
            s.insert(k.clone(), match sorte {
                "num" => self.case(x, profondeur + 1),
                "bool" => self.valeur_propre(x, Some(Forme::Bool), profondeur + 1).unwrap_or(Value::Null),
                "z" => entier(Some(x), numero).clamp(0, self.zones.len() as i64 - 1).into(),
                "zd" => (entier(Some(x), numero) | 1).clamp(1, 11).into(),
                "ch" => { let x = mot(x); if self.choix(k, &x).is_some() { x.into() } else { self.menus[k][0].0.as_str().into() } }
                _ => debut(&mot(x), 20).into(),
            });
        }
        Some(s.into())
    }

    // ------------------------------------------------------------ montrer (BlockDefs.block_text)

    fn nom(&self, v: &str) -> String { match v { "compteur" => "⟦bloc.nom_compteur⟧".into(), "liste" => "⟦bloc.nom_liste⟧".into(), v => v.into() } }

    pub fn texte(&self, b: &Bloc) -> String {
        let Some(d) = self.blocs.get(&b.t) else { return "?".into() };
        avec(&d.texte, b.p.iter().map(|(k, v)| (k, match v {
            _ if k == "cond" => format!("<{}>", self.texte_d_une_valeur(v)),
            Case::Bloc(_) => format!("({})", self.texte_d_une_valeur(v)),
            Case::Mot(x) => match self.choix(k, &x.brut) { Some(c) => c.1.clone(), None if k == "v" || k == "l" => format!("({})", self.nom(&x.brut)), None => format!("({})", x.brut) },
            Case::Vide => "(<null>)".into(),
        })))
    }

    fn texte_d_une_valeur(&self, v: &Case) -> String {
        let b = match v { Case::Vide => return "< >".into(), Case::Mot(x) => return x.brut.clone(), Case::Bloc(b) => b };
        let d = &self.valeurs[&b.t];
        avec(&d.texte, b.p.iter().map(|(k, v)| {
            let brut = if let Case::Mot(x) = v { x.brut.as_str() } else { "" };
            (k, match t(&d.cases[k]) {
                "z" | "zd" => self.zones.get(brut.parse::<usize>().unwrap_or(0)).cloned().unwrap_or_default(),
                "ch" => self.nom_du_choix(k, brut).into(),
                "w" => self.quoi.iter().find(|x| x.0 == brut).map_or(brut, |x| &x.1).into(),
                "v" | "l" => self.nom(brut),
                "bool" => if let Case::Vide = v { "< >".into() } else { format!("<{}>", self.texte_d_une_valeur(v)) },
                _ => format!("({})", self.texte_d_une_valeur(v)),
            })
        }))
    }

    // ------------------------------------------------------------ mettre en ordre

    /// Y a-t-il quelque chose à lancer ? (BlockVM.has_code)
    fn a_du_code(&self, prog: &Value) -> bool { liste(Some(prog)).iter().any(|st| type_de(st) == "stack" && liste(st.get("c")).len() > 1 && self.est_un_chapeau(&st["c"][0])) }

    /// Pour les essais : le texte de chaque brique, dans l'ordre.
    #[cfg(test)]
    pub fn textes_pour_essai(&self, v: &Value) -> Vec<String> {
        match v {
            Value::Array(l) => l.iter().flat_map(|x| self.textes_pour_essai(x)).collect(),
            Value::Object(d) => {
                let moi = (d.contains_key("t") && d.get("p").is_some_and(Value::is_object)).then(|| self.texte(&blocs(Some(&serde_json::json!([v])))[0]));
                moi.into_iter().chain(["c", "e", "saved", "auto", "dev"].iter().filter_map(|k| d.get(*k)).flat_map(|x| self.textes_pour_essai(x))).collect()
            }
            _ => vec![],
        }
    }
    pub fn ordonner(&self, prog: &Value, textes: &Textes) -> Option<Arc<Code>> {
        if !self.a_du_code(prog) { return None }
        let (mut c, mut numero) = (Code::default(), 0);
        for st in liste(Some(&self.nettoyer(prog, textes))).iter().filter(|st| type_de(st) == "stack" && self.est_un_chapeau(&st["c"][0])) {
            let mut l = blocs(st.get("c"));
            let tete = l.remove(0);
            numero += 1;
            if tete.t == "fn_def" { c.fonctions.insert(tete.p.iter().find(|(k, _)| k == "fn").map_or(String::new(), |(_, v)| if let Case::Mot(x) = v { debut(&x.propre, 30).into() } else { String::new() }), l.into()); continue }
            c.chapeaux.entry(tete.t.clone()).or_default().push(Chapeau { numero, tete, l: l.into() });
        }
        Some(Arc::new(c))
    }
}

fn avec<'a>(code: &str, valeurs: impl Iterator<Item = (&'a String, String)>) -> String {
    let mut s = code.trim_end_matches('⟧').to_owned();
    for (k, v) in valeurs { s += &format!("⟊{k}={v}") }
    s + "⟧"
}

/// Les conditions des tout premiers programmes : {w, z, n, a, o, b}.
fn condition_d_avant(c: &Value) -> Option<Value> {
    let d = c.as_object().filter(|d| !d.is_empty())?;
    if d.contains_key("t") { return Some(c.clone()) }
    let x = |k: &str, defaut: &str| d.get(k).map_or(defaut.to_owned(), mot);
    let v = if x("w", "mur") == "cmp" { json!({"t": match x("o", "<").as_str() { ">" => "gt", "=" => "eq", _ => "lt" }, "a": x("a", "compteur"), "b": x("b", "10")}) }
        else { json!({"t": "sense", "w": x("w", "mur"), "z": entier(d.get("z"), || 0)}) };
    Some(if d.get("n").is_some_and(|n| *n == true) { json!({"t": "not", "a": v}) } else { v })
}

/// Un mot écrit dans une case, déjà lu : ses bords enlevés, et sa valeur si c'est un nombre.
pub struct Mot { pub brut: String, pub propre: String, pub nombre: Option<f64> }
pub enum Case { Vide, Mot(Mot), Bloc(Box<Bloc>) }
/// Une brique, ou un bloc rond ou pointu dans une case (il n'a alors ni numéro ni suite).
pub struct Bloc { pub id: i64, pub t: String, pub p: Vec<(String, Case)>, pub arret: bool, pub c: Arc<[Bloc]>, pub e: Arc<[Bloc]> }
pub struct Chapeau { pub numero: usize, pub tete: Bloc, pub l: Arc<[Bloc]> }
#[derive(Default)]
pub struct Code { pub chapeaux: HashMap<String, Vec<Chapeau>>, pub fonctions: HashMap<String, Arc<[Bloc]>> }

static VIDE: Case = Case::Vide;
impl Bloc {
    pub fn get(&self, k: &str) -> &Case { self.p.iter().find(|(x, _)| x == k).map_or(&VIDE, |(_, v)| v) }
    /// Le choix d'un menu, un nom de variable ou de liste.
    pub fn mot(&self, k: &str) -> &str { if let Case::Mot(x) = self.get(k) { &x.brut } else { "" } }
}

fn case(v: &Value) -> Case {
    match v {
        Value::Null => Case::Vide,
        Value::Object(d) => Case::Bloc(Box::new(Bloc { id: 0, t: type_de(v).into(), p: d.iter().filter(|(k, _)| *k != "t").map(|(k, v)| (k.clone(), case(v))).collect(), arret: false, c: [].into(), e: [].into() })),
        v => { let brut = mot(v); let propre = propre(&brut).to_owned(); Case::Mot(Mot { nombre: nombre(&propre.replace(',', ".")), brut, propre }) }
    }
}
fn blocs(l: Option<&Value>) -> Vec<Bloc> {
    liste(l).iter().map(|b| Bloc { id: entier(b.get("id"), || 0), t: type_de(b).into(), p: b["p"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), case(v))).collect(), arret: b["bp"] == true, c: blocs(b.get("c")).into(), e: blocs(b.get("e")).into() }).collect()
}
