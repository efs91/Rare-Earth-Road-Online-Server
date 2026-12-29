//! Ce qui est par terre : l'or et les objets des monstres vaincus, et ce que les joueurs jettent (RpgWorld._loot, _drop).
//! Un objet au sol n'est à personne : c'est le monde qui le donne, à un seul joueur, un ramassage après l'autre.
use crate::{catalogue::Variante, chemin::{Point, case_de, case_libre, centre, secteur_de}, monde::Numeros, objets::{Des, est_une_piece}, perso::Objet, regles::{Regles, n, t}, vue::{Id, Ligne, dixieme}};
use commun::{carte::Carte, langue::m, variant::V};
use std::{collections::HashMap, f64::consts::TAU};

pub const OR: &str = "or";
/// Une caisse : elle va dans un transport, jamais dans un sac.
pub fn est_une_marchandise(r: &Regles, id: &str) -> bool { r.objet(id)["type"] == "marchandise" }

/// Ce qui vient de tomber. « pour » : le personnage à qui c'est réservé au début (vide : à tout le monde).
pub struct Tombe { pub objet: Objet, pub pos: Point, pub pour: String }

pub struct Chute { pub id: Id, pub objet: Objet, pub pos: Point, /** Quand il est tombé. */ pub ne: f64, pub pour: String, reserve_a: f64, fin: f64 }
impl Chute {
    pub fn permis(&self, perso: &str, temps: f64) -> bool { self.pour.is_empty() || self.pour == perso || temps >= self.reserve_a }

    /// Les colonnes d'un PNJ, puis à qui c'est réservé et jusqu'à quand : chaque jeu sait ainsi si c'est pour lui.
    pub fn ligne(&self, r: &Regles) -> Ligne {
        let nom = if self.objet.id == OR { m("jeu.or_2", &[&self.objet.q.to_string()]) } else if est_une_marchandise(r, &self.objet.id) { format!("{} × {}", self.objet.q, self.objet.nom(r)) } else { self.objet.nom(r) };
        let v: Vec<V> = vec![self.id.into(), "drop".into(), self.objet.id.as_str().into(), dixieme(self.pos.x as f64), dixieme(self.pos.y as f64), 1.0.into(), 1.0.into(), 1.into(), 0.into(), 1.0.into(),
            "".into(), nom.into(), "#ffffff".into(), "normal".into(), self.objet.rar.into(), self.pour.as_str().into(), dixieme(self.reserve_a)];
        Ligne { id: self.id, v, corps: None }
    }
}

#[derive(Default)]
pub struct Sol { secteurs: HashMap<u32, Vec<Chute>>, ou: HashMap<Id, u32> }

impl Sol {
    pub fn du_secteur(&self, s: u32) -> &[Chute] { self.secteurs.get(&s).map_or(&[], Vec::as_slice) }
    pub fn get(&self, id: Id) -> Option<&Chute> { self.du_secteur(*self.ou.get(&id)?).iter().find(|x| x.id == id) }

    /// Ce qui est dans les neuf secteurs autour de p.
    pub fn autour(&self, c: &Carte, p: Point) -> impl Iterator<Item = &Chute> { c.secteurs_autour(secteur_de(c, p), 1).flat_map(|s| self.du_secteur(s)) }

    pub fn tomber(&mut self, c: &Carte, r: &Regles, x: Tombe, temps: f64, numeros: &Numeros) -> Id {
        let duree = if est_une_marchandise(r, &x.objet.id) { r.c.commerce.duree_caisses } else { r.nombre("butin", "duree_sol", 90.0) };
        let id = numeros.suivant();
        self.remettre(c, Chute { id, objet: x.objet, pos: x.pos, ne: temps, pour: x.pour, reserve_a: temps + r.nombre("butin", "priorite", 15.0), fin: temps + duree });
        id
    }
    pub fn remettre(&mut self, c: &Carte, x: Chute) {
        let s = secteur_de(c, x.pos);
        self.ou.insert(x.id, s);
        self.secteurs.entry(s).or_default().push(x);
    }
    pub fn prendre(&mut self, id: Id) -> Option<Chute> {
        let s = self.ou.remove(&id)?;
        let l = self.secteurs.get_mut(&s)?;
        let x = l.swap_remove(l.iter().position(|x| x.id == id)?);
        if l.is_empty() { self.secteurs.remove(&s); }
        Some(x)
    }
    /// Ce qui est resté trop longtemps disparaît.
    pub fn nettoyer(&mut self, temps: f64, numeros: &Numeros) {
        self.secteurs.retain(|_, l| {
            for x in l.extract_if(.., |x| temps >= x.fin) { self.ou.remove(&x.id); numeros.rendre(x.id) }
            !l.is_empty()
        });
    }

    #[cfg(test)]
    pub fn tout(&self) -> impl Iterator<Item = &Chute> { self.secteurs.values().flatten() }
}

/// Où tombe un objet : juste à côté, jamais dans l'eau ni dans un mur.
pub fn a_cote(c: &Carte, p: Point, des: &mut dyn Des) -> Point {
    let a = des.part() * TAU;
    let q = p.plus(Point::new(a.cos() as f32, a.sin() as f32), des.reel(6.0, 26.0) as f32);
    let case = case_de(c, q);
    if c.passable(case.0, case.1, false) { q } else { case_libre(c, case, false).map_or(q, centre) }
}

/// Ce que laisse un monstre vaincu.
pub fn butin(c: &Carte, r: &Regles, espece: usize, variante: Variante, pos: Point, des: &mut dyn Des) -> Vec<(Objet, Point)> {
    let (id, e) = r.c.especes.get_index(espece).expect("espèce");
    let (regles, alchimie, nom) = (r.section("butin"), r.section("alchimie"), variante.nom());
    let bonus = n(&r.section("variantes")[nom]["butin"], 1.0);
    let chance = n(&regles["essai_x"], 1.0);   // pour les essais : multiplie les chances d'objets et de sceaux, pas l'or
    let mut l = vec![];
    let mut poser = |o: Objet, des: &mut dyn Des| { let p = a_cote(c, pos, des); l.push((o, p)) };
    let or = (n(&regles["or_par_niveau"], 3.0) * e.niveau as f64 * des.reel(0.5, 1.5) * bonus).round() as i64;
    if or > 0 { poser(Objet::simple(OR, or), des) }
    for x in r.section("monstres")[id]["butin"].as_array().into_iter().flatten() {
        if des.part() >= (n(&x[1], 0.0) * bonus * chance).min(1.0) { continue }
        let mut o = Objet::simple(t(&x[0]), 1);
        if est_une_piece(r.objet(&o.id)) {
            // N'importe quelle arme, armure ou bijou du même degré.
            let pieces = r.pieces(n(&r.objet(&o.id)["degre"], 1.0) as i64);
            if !pieces.is_empty() { o.id = pieces[des.entre(0, pieces.len() as i64 - 1) as usize].clone() }
            let sceaux = |k: &str| n(&regles["sceau_chance"][k], 0.0);
            let tirage = des.part() / n(&regles["sceau_x"][nom], 1.0) / chance;
            let (soleil, lune) = (sceaux("soleil"), sceaux("soleil") + sceaux("lune"));
            o.rar = if tirage < soleil { 3 } else if tirage < lune { 2 } else if tirage < lune + sceaux("etoile") { 1 } else { 0 };
            let (tirage, mut total) = (des.part(), 0.0);
            for (i, p) in regles["plus_chance"].as_array().map_or(&[][..], Vec::as_slice).iter().enumerate().rev() {
                total += n(p, 0.0);
                if tirage < total { o.plus = i as i64 + 1; break }
            }
            if matches!(variante, Variante::Geant | Variante::Unique) && o.plus > 0 { o.plus += 1 }
            let options = o.rar as usize + 1 + (des.part() < n(&regles["option_en_plus"], 0.0)) as usize;
            o.tirer_options(r, options, des);
            o.tirer_stats(r, des);
        }
        if r.objet(&o.id).get("durabilite").is_some() { o.dur = Some(o.solidite_max(r)) }
        poser(o, des);
    }
    if des.part() < n(&alchimie[if e.unique { "tablette_chance_boss" } else { "tablette_chance" }], 0.0) * bonus * chance {
        let options = r.section("options").as_object().expect("options");
        let k = options.keys().nth(des.entre(0, options.len() as i64 - 1) as usize).expect("option");
        poser(Objet::simple(&format!("tablette_{k}"), 1), des);
    }
    l
}
