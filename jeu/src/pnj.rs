//! Les PNJ : où ils sont, ce qu'ils savent faire, et leur bulle (RpgWorld.near_npc, _npc_reachable, _talk).
use crate::{chemin::{Case, Point, case_de, droit, secteur_de}, monde::Numeros, regles::{Regles, n, t}, vue::{Id, Ligne, dixieme}};
use commun::{carte::Carte, variant::V};
use std::collections::HashMap;

/// Distance pour parler à un PNJ (pixels).
pub const PRES_D_UN_PNJ: f32 = 110.0;
const BULLE: f64 = 3.0;

pub struct Pnj {
    pub id: Id,
    pub qui: String,
    pub nom: String,
    pub pos: Point,
    /// L'intérieur de sa maison : il faut y être pour lui parler.
    piece: Option<(Case, Case)>,
    pub vend: Vec<String>,
    pub repare: bool,
    pub coffre: bool,
    /// C'est un maître de guilde.
    pub guilde: bool,
    /// Elle tient le marché des joueurs.
    pub marche: bool,
    /// Téléporteur, vendeur de transports et de chevaux, maître des métiers, comptoir d'une ville, receleur du repaire.
    pub teleport: bool, pub transports: bool, pub metiers: bool, pub comptoir: bool, pub receleur: bool,
    pub ville: String,
    bulle: (String, f64),
}

impl Pnj {
    /// Rien ne nous sépare : dans la même pièce, et en ligne droite.
    pub fn joignable(&self, c: &Carte, p: Point) -> bool {
        self.piece.is_none_or(|(a, b)| { let (x, y) = case_de(c, p); (a.0..b.0).contains(&x) && (a.1..b.1).contains(&y) && droit(c, p, self.pos, false) })
    }
    fn ligne(&self, temps: f64) -> Ligne {
        let bulle = if temps < self.bulle.1 { self.bulle.0.as_str() } else { "" };
        let v: Vec<V> = vec![self.id.into(), "npc".into(), self.qui.as_str().into(), dixieme(self.pos.x as f64), dixieme(self.pos.y as f64), 1.0.into(), 1.0.into(), 1.into(), 0.into(), 1.0.into(),
            bulle.into(), self.nom.as_str().into(), "#ffffff".into(), "normal".into(), 0.into()];
        Ligne { id: self.id, v, corps: None }
    }
}

#[derive(Default)]
pub struct Pnjs { l: Vec<Pnj>, secteurs: HashMap<u32, Vec<usize>> }

impl Pnjs {
    pub fn nouveaux(c: &Carte, r: &Regles, numeros: &Numeros) -> Self {
        let mut tous = Self::default();
        for (qui, d) in r.section("pnj").as_object().into_iter().flatten() {
            let p = &c.infos["pnj"][qui];
            let pos = Point::new(n(&p[0], 0.0) as f32, n(&p[1], 0.0) as f32);
            let piece = r.de_la_carte("buildings").get(qui).map(|b| { let k = |i: usize| n(&b["rect"][i], 0.0) as i32; ((k(0) + 1, k(1) + 1), (k(0) + k(2) - 1, k(1) + k(3) - 1)) });
            tous.secteurs.entry(secteur_de(c, pos)).or_default().push(tous.l.len());
            tous.l.push(Pnj { id: numeros.suivant(), qui: qui.clone(), nom: t(&d["label"]).into(), pos, piece, vend: d["vend"].as_array().into_iter().flatten().map(|x| t(x).to_owned()).collect(),
                repare: d["repare"] == true, coffre: d["stockage"] == true, guilde: d["guilde"] == true, marche: d["marche"] == true,
                teleport: d["teleport"] == true, transports: d["transports"] == true, metiers: d["metiers"] == true, comptoir: d["comptoir"] == true, receleur: d["receleur"] == true, ville: t(&d["ville"]).into(), bulle: Default::default() });
        }
        tous
    }

    pub fn get(&self, id: Id) -> Option<&Pnj> { self.l.iter().find(|p| p.id == id) }
    pub fn teleporteur(&self, ville: &str) -> Option<&Pnj> { self.l.iter().find(|p| p.teleport && p.ville == ville) }
    pub fn nomme(&self, qui: &str) -> Option<&Pnj> { self.l.iter().find(|p| p.qui == qui) }
    fn autour(&self, c: &Carte, p: Point, loin: f32) -> impl Iterator<Item = &Pnj> {
        c.secteurs_autour(secteur_de(c, p), 1).filter_map(|s| self.secteurs.get(&s)).flatten().map(|i| &self.l[*i]).filter(move |x| x.pos.loin(p) <= loin)
    }
    /// Un PNJ de cette sorte, à côté de p.
    pub fn a_cote(&self, c: &Carte, p: Point, sorte: impl Fn(&Pnj) -> bool) -> Option<&Pnj> { self.autour(c, p, PRES_D_UN_PNJ).find(|x| sorte(x) && x.joignable(c, p)) }
    /// Le contenu du coffre ne part que près de son gardien.
    pub fn gardien_en_vue(&self, c: &Carte, p: Point) -> bool { self.autour(c, p, PRES_D_UN_PNJ * 2.0).any(|x| x.coffre) }

    pub fn maitre_en_vue(&self, c: &Carte, p: Point) -> bool { self.autour(c, p, PRES_D_UN_PNJ * 2.0).any(|x| x.guilde) }
    pub fn marche_en_vue(&self, c: &Carte, p: Point) -> bool { self.autour(c, p, PRES_D_UN_PNJ * 2.0).any(|x| x.marche) }

    pub fn dire(&mut self, id: Id, texte: String, temps: f64) { if let Some(p) = self.l.iter_mut().find(|p| p.id == id) { p.bulle = (texte, temps + BULLE) } }
    pub fn lignes(&self, s: u32, temps: f64) -> impl Iterator<Item = Ligne> { self.secteurs.get(&s).into_iter().flatten().map(move |i| self.l[*i].ligne(temps)) }
}
