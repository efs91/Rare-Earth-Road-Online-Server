//! Les monstres : où ils naissent, ce qu'ils décident, ce qu'ils subissent (monde_routes.gd, et _spawn_mob, _tick_mob, _die de rpg_world.gd).
//! Ils sont rangés par secteur : chaque cœur s'occupe de quelques secteurs.
use crate::{catalogue::{Catalogue, Comportement, Espece, Variante}, chemin::{Case, Point, TUILE, case_de, centre, secteur_de}, combat::{Action, Attaque, Combattant, Etat, Hasard, Issue, Quoi, Suite, Valeurs, effet_du_coup, toucher},
    marche::{Avance, Marche, Marcheur}, monde::{Contexte, DT, Numeros, Sortie, VersJoueur, Vu, au_hasard}, objets::{Des, VraisDes}, perso::Objet, regles::{Regles, n, t}, sol::{Tombe, a_cote, butin, est_une_marchandise}, vue::{Effet, Id, Ligne, dixieme}};
use anyhow::{Context, Result};
use commun::{carte::{Carte, ROUTE}, langue::m, variant::V};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use rayon::prelude::*;
use std::{collections::{HashMap, HashSet}, f32::consts::{PI, TAU}};

/// Trop loin de chez lui, il abandonne et rentre.
const LAISSE: f32 = 520.0;
/// Sa cible est si loin qu'il ne la suit plus (pixels).
pub const SEMES: f32 = 3000.0;
/// Les monstres vivent jusqu'à deux secteurs autour d'un joueur, et restent un secteur de plus.
const ACTIF: i32 = 2;
const APPEL: f32 = 260.0;
/// En plein air, au plus un monstre par carré de ce côté (en cases).
const CARRE: i32 = 8;

struct Zone {
    espece: usize, centre: Case, rayon: f32, nombre: usize,
    /// Une patrouille : toujours sur la route.
    route: bool,
    /// Le bord d'un grand territoire ; ses monstres n'existent que près des joueurs. Vide : une petite zone, toujours peuplée.
    contour: Vec<Point>,
}

pub struct Zones { l: Vec<Zone>, calmes: Vec<Point>, pnj: Vec<Point>, graine: u64 }

impl Zones {
    pub fn lire(c: &Carte, r: &Regles) -> Result<Self> {
        let point = |p: &serde_json::Value| Point::new(n(&p[0], 0.0) as f32, n(&p[1], 0.0) as f32);
        let points = |k: &str| c.infos[k].as_array().into_iter().flatten().map(point).collect();
        let l = c.infos["zones"].as_array().context("carte.json : pas de zones")?.iter().map(|z| Ok(Zone {
            espece: r.c.especes.get_index_of(t(&z["monstre"])).with_context(|| format!("Monstre inconnu : {}", z["monstre"]))?,
            centre: (n(&z["x"], 0.0) as i32, n(&z["y"], 0.0) as i32), rayon: n(&z["rayon"], 0.0) as f32, nombre: n(&z["nombre"], 0.0) as usize, route: z["patrouille"] == true,
            contour: z["contour"].as_array().into_iter().flatten().map(point).collect(),
        })).collect::<Result<_>>()?;
        Ok(Self { l, calmes: points("points_calmes"), pnj: points("points_pnj"), graine: c.infos["graine"].as_u64().unwrap_or(7) })
    }

    /// Ni sur un pont, ni à l'entrée d'un donjon, ni à côté d'un PNJ.
    fn libre(&self, c: &Carte, q: Case) -> bool {
        let p = Point::new(q.0 as f32, q.1 as f32);
        c.passable(q.0, q.1, true) && self.calmes.iter().all(|x| x.loin(p) >= 48.0) && self.pnj.iter().all(|x| x.loin(p) >= 12.0)
    }

    /// Où naît un monstre d'une petite zone ou d'une patrouille.
    fn place(&self, c: &Carte, z: &Zone, h: &mut impl RngExt) -> Case {
        (0..100).map(|_| {
            let (a, x) = (h.random_range(0.0..TAU), h.random_range(0.0..1.0f32));
            let loin = z.rayon * if z.route { x.sqrt() } else { x };
            (z.centre.0 + (a.cos() * loin).round() as i32, z.centre.1 + (a.sin() * loin).round() as i32)
        }).find(|&q| if z.route { self.libre(c, q) && (z.rayon <= 0.0 || c.sol(q.0, q.1) == ROUTE) } else { c.passable(q.0, q.1, true) }).unwrap_or(z.centre)
    }

    /// Les monstres de plein air d'un secteur : toujours les mêmes places.
    fn du_secteur(&self, c: &Carte, secteur: u32) -> Vec<(usize, Case)> {
        let mut h = StdRng::seed_from_u64(self.graine << 32 | secteur as u64);
        let (cote, largeur) = (c.secteur, c.secteurs().0);
        let (x0, y0) = (secteur as i32 % largeur * cote, secteur as i32 / largeur * cote);
        let mut out = vec![];
        for (i, z) in self.l.iter().enumerate().filter(|(_, z)| !z.contour.is_empty()) {
            let milieu = Point::new(z.centre.0 as f32, z.centre.1 as f32);
            let proche = Point::new(z.centre.0.clamp(x0, x0 + cote - 1) as f32, z.centre.1.clamp(y0, y0 + cote - 1) as f32);
            if proche.loin(milieu) >= z.rayon { continue }
            for y in (y0..(y0 + cote).min(c.hauteur)).step_by(CARRE as usize) {
                for x in (x0..(x0 + cote).min(c.largeur)).step_by(CARRE as usize) {
                    let q = (h.random_range(x..(x + CARRE).min(c.largeur)), h.random_range(y..(y + CARRE).min(c.hauteur)));
                    let p = Point::new(q.0 as f32, q.1 as f32);
                    if !dedans(p, &z.contour) || !self.libre(c, q) { continue }
                    // Neuf monstres pour un disque de rayon 22 au centre, bien moins vers les bords.
                    let k = ((bord(p, milieu, &z.contour) - 0.22) / 0.78).clamp(0.0, 1.0);
                    let chance = 64.0 * 9.0 / (PI * 22.0 * 22.0) * (1.0 - 0.84 * k * k * (3.0 - 2.0 * k));
                    if h.random_range(0.0..1.0f32) < chance { out.push((i, q)) }
                }
            }
        }
        out
    }
}

fn cotes(l: &[Point]) -> impl Iterator<Item = (Point, Point)> { l.iter().zip(l.iter().cycle().skip(1)).map(|(a, b)| (*a, *b)) }
fn croix(a: Point, b: Point) -> f32 { a.x * b.y - a.y * b.x }
fn dedans(p: Point, contour: &[Point]) -> bool {
    cotes(contour).filter(|(a, b)| (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x).count() % 2 == 1
}
/// 0 au centre d'un territoire, 1 sur son bord.
fn bord(p: Point, milieu: Point, contour: &[Point]) -> f32 {
    cotes(contour).fold(0.0, |plus: f32, (a, b)| {
        let (cote, large) = (a.vers(b), croix(a.vers(b), a.vers(milieu)));
        if large.abs() > 0.001 { plus.max(1.0 - croix(cote, a.vers(p)) / large) } else { plus }
    })
}

// ------------------------------------------------------------ un monstre

#[derive(Clone, Copy, PartialEq)]
enum Fait { Rien, Rentre, Promene(Point) }

pub enum VersMonstre { Coup(Attaque), Etat(Etat), /** Un monstre de quête sans cible s'en prend à ce joueur. */ Vise(Id) }

/// Un monstre d'une bande est touché : les siens arrivent (au pas suivant).
pub struct Appel { espece: usize, pos: Point, qui: Id, secteur: u32 }

pub struct Monstre {
    pub moi: Combattant,
    pub espece: usize,
    pub variante: Variante,
    pub nom: String,
    zone: usize,
    pub maison: Point,
    /// Un monstre de plein air appartient au secteur où il est né.
    ne_dans: Option<u32>,
    pub cible: Id,
    fait: Fait,
    marche: Marche,
    pub balade: f64,
    /// Qui l'a blessé, et de combien : l'expérience se partage ainsi.
    pub degats_de: Vec<(Id, f64)>,
    revient_a: f64,
    /// Il appartient à une quête : il ne réapparaît pas.
    de_quete: bool,
    /// Le transport que ce bandit attaque, et jusqu'à quand il attend de le trouver.
    embuscade: Option<(Id, f64)>,
    /// Les caisses qu'il garde, et le personnage qui les cherche.
    caisses: i64,
    pour: String,
}
/// Celui qu'un monstre attaque : un joueur, ou un transport.
struct Proie { id: Id, pos: Point, en_3d: bool }
fn proie(cx: &Contexte, id: Id) -> Option<Proie> {
    let joueur = cx.foule.get(id).filter(|j| !j.mort && !j.en_ville).map(|j| Proie { id, pos: j.pos, en_3d: j.en_3d });
    joueur.or_else(|| cx.foule.transport(id).filter(|(_, x)| !x.en_ville).map(|(j, x)| Proie { id, pos: x.pos, en_3d: j.en_3d }))
}

impl Monstre {
    fn naitre(r: &Regles, zones: &Zones, id: Id, zone: usize, q: Case, ne_dans: Option<u32>) -> Self {
        let mut h = rand::rng();
        let (espece, c) = (zones.l[zone].espece, &r.c);
        let e = &c.especes[espece];
        let (tirage, chance) = (h.random_range(0.0..1.0), |v| c.variante_chance.get(&v).copied().unwrap_or(0.0) * e.variantes_x);
        let variante = if e.unique { Variante::Unique } else if tirage < chance(Variante::Geant) { Variante::Geant }
            else if tirage < chance(Variante::Geant) + chance(Variante::Champion) { Variante::Champion } else { Variante::Normal };
        let pos = centre(q).plus(Point::new(h.random_range(-8.0..8.0), h.random_range(-8.0..8.0)), 1.0);
        Self { zone, ne_dans, ..Self::neuf(c, espece, variante, id, pos, centre(q)) }
    }
    /// Il ne réapparaît pas, et s'en va avec sa quête.
    pub fn de_quete(c: &Catalogue, espece: usize, variante: Variante, id: Id, pos: Point, maison: Point, cible: Id) -> Self { Self { cible, de_quete: true, ..Self::neuf(c, espece, variante, id, pos, maison) } }

    /// Un bandit attiré par les caisses de ce transport.
    pub fn bandit(c: &Catalogue, espece: usize, variante: Variante, id: Id, pos: Point, transport: Id, temps: f64) -> Self { Self { de_quete: true, embuscade: Some((transport, temps + 60.0)), ..Self::neuf(c, espece, variante, id, pos, pos) } }
    pub fn chasse(&self, transport: Id) -> bool { self.embuscade.is_some_and(|(t, _)| t == transport) }
    pub fn est_un_bandit(&self) -> bool { self.embuscade.is_some() }
    /// Le garde d'un convoi : il laisse tomber deux caisses.
    pub fn garder_un_convoi(&mut self, pour: &str) { (self.nom, self.caisses, self.pour) = (m("jeu.garde_du_convoi", &[]), 2, pour.into()) }

    fn neuf(c: &Catalogue, espece: usize, variante: Variante, id: Id, pos: Point, maison: Point) -> Self {
        let e = &c.especes[espece];
        let mut moi = Combattant::new(id, e.niveau, pos);
        moi.vie_max = e.vie * c.variantes[&variante].vie;
        moi.vie = moi.vie_max;
        let force = &c.variantes[&variante];
        let nom = if force.label.is_empty() || variante == Variante::Unique { e.label.clone() } else { m("jeu.variante", &[&e.label, &force.label]) };
        Self { moi, espece, variante, nom, zone: 0, maison, ne_dans: None, cible: 0, fait: Fait::Rien, marche: Marche::default(), balade: rand::rng().random_range(1.0..5.0), degats_de: vec![], revient_a: 0.0, de_quete: false, embuscade: None, caisses: 0, pour: String::new() }
    }

    pub fn valeurs(&self, c: &Catalogue) -> Valeurs {
        let (e, s) = (&c.especes[self.espece], &c.stats);
        let (coup, niveau) = (e.degats * c.variantes[&self.variante].degats, self.moi.niveau as f64);
        // Il touche comme un joueur de son niveau avec une arme de son niveau.
        Valeurs { phys: if e.magie { 0.0 } else { coup }, mag: if e.magie { coup } else { 0.0 }, def_phys: e.defense, def_mag: e.defense * 0.8, portee: e.portee, cadence: e.cadence,
            taux: s.taux_base + niveau + s.mob_taux[0] + s.mob_taux[1] * (niveau - 1.0), parade: s.taux_base + niveau, critique: 0.03, esquive: s.esquive, ..Default::default() }.avec(c, &self.moi.etats)
    }

    fn chance_etat(&self, c: &Catalogue, e: &Espece) -> f64 {
        let x = |k: &str, defaut| c.etats.monstres.get(k).copied().unwrap_or(defaut);
        if e.unique { return x("unique", 1.0) }
        if self.variante != Variante::Normal && let Some(x) = c.etats.monstres.get(self.variante.nom()) { return *x }
        if e.magie { x("magique", 0.5) } else { 0.0 }
    }

    pub fn recevoir(&mut self, cx: &Contexte, v: &VersMonstre, sortie: &mut Sortie, h: Hasard) {
        if self.moi.mort { return }
        let c = &cx.s.regles.c;
        let a = match v {
            VersMonstre::Etat(e) => return self.moi.etats.poser(e.clone()),
            VersMonstre::Vise(id) => { if self.cible == 0 { self.cible = *id } return }
            VersMonstre::Coup(a) => a,
        };
        self.moi.combat_a = cx.temps;
        let d = self.valeurs(c);
        let issue = toucher(c, a, &d, 0.0, Some(self.moi.niveau), h);
        if let Issue::Touche { degats, oeil, .. } = issue {
            if oeil { sortie.effets.push(Effet::sort("oeil_aigle", String::new(), a.pos, a.pos, a.de)) }
            self.moi.touche_a = cx.temps;
            self.moi.vie -= degats;
            self.blesse_par(a.de, degats);
            sortie.vers_joueurs.push((a.de, VersJoueur::ArmeUsee));
            // Une arme imprégnée, puis l'élément du sort.
            let etats = [a.impregne.filter(|_| a.phys > 0.0).map(|(e, _)| (e, c.etats.impregnation)), a.element.map(|e| (e, 1.0))];
            for (i, (e, x)) in etats.into_iter().enumerate().filter_map(|(i, e)| Some((i, e?))) {
                if i == 1 && self.moi.vie <= 0.0 { break }
                sortie.effets.extend(self.moi.subir_etat(c, a, e, degats, x, &d, Some(self.variante), cx.temps, h).map(|(e, _)| e));
                if self.moi.etats.fige() { self.marche.pause() }
            }
        }
        sortie.effets.push(effet_du_coup(a, self.moi.id, self.moi.pos, &issue, false));
        if matches!(issue, Issue::Touche { .. }) && self.cible == 0 {
            self.cible = a.de;
            if c.especes[self.espece].comportement == Comportement::Collectif {
                sortie.appels.push(Appel { espece: self.espece, pos: self.moi.pos, qui: a.de, secteur: secteur_de(&cx.s.carte, self.moi.pos) });
            }
        }
        if self.moi.vie <= 0.0 { self.mourir(cx, a.de, a.prog, sortie) } else { self.moi.ralentir(a, &d, cx.temps) }
    }

    fn blesse_par(&mut self, qui: Id, degats: f64) {
        match self.degats_de.iter_mut().find(|(id, _)| *id == qui) { Some((_, x)) => *x += degats, None => self.degats_de.push((qui, degats)) }
    }

    pub fn mourir(&mut self, cx: &Contexte, tueur: Id, prog: bool, sortie: &mut Sortie) {
        let e = &cx.s.regles.c.especes[self.espece];
        self.moi.tomber(cx.temps);
        (self.cible, self.fait, self.revient_a) = (0, Fait::Rien, cx.temps + e.reapparition);
        self.marche.oublier();
        let total: f64 = self.degats_de.iter().map(|(_, x)| x).sum();
        // Son butin est réservé un moment à celui qui l'a le plus blessé.
        let mut premier: (&str, f64) = ("", -1.0);
        for (qui, x) in &self.degats_de { if let Some(j) = cx.foule.get(*qui).filter(|_| *x > premier.1) { premier = (&j.perso, *x) } }
        sortie.chutes.extend(butin(&cx.s.carte, &cx.s.regles, self.espece, self.variante, self.moi.pos, &mut VraisDes).into_iter().map(|(objet, pos)| Tombe { objet, pos, pour: premier.0.into() }));
        // En groupe, chacun touche une part de ce que gagne celui qui a frappé, avec 10 % de plus par membre.
        for (qui, x) in std::mem::take(&mut self.degats_de) {
            let l: Vec<Id> = cx.foule.partageurs(qui).map(|j| j.id).collect();
            let part = x / total.max(1.0) * (1.0 + 0.1 * (l.len().max(1) - 1) as f64) / l.len().max(1) as f64;
            sortie.vers_joueurs.extend(l.iter().map(|id| (*id, VersJoueur::Victoire { id: self.moi.id, espece: self.espece, variante: self.variante, part, groupe: l.len() > 1, de_lui: *id == qui, fatal: (*id == qui && qui == tueur).then_some(prog) })));
        }
        if self.embuscade.is_some() { sortie.vers_joueurs.push((tueur, VersJoueur::Bandit { niveau: self.moi.niveau })) }
        if self.caisses > 0 {
            let r = &cx.s.regles;
            let l: Vec<&String> = r.section("objets").as_object().into_iter().flatten().map(|(id, _)| id).filter(|id| est_une_marchandise(r, id)).collect();
            let pour = cx.foule.get(tueur).map_or(&self.pour, |j| &j.perso).clone();
            sortie.chutes.push(Tombe { objet: Objet::simple(l[VraisDes.entre(0, l.len() as i64 - 1) as usize], self.caisses), pos: a_cote(&cx.s.carte, self.moi.pos, &mut VraisDes), pour });
        }
        if e.unique && let Some(j) = cx.foule.get(tueur) { sortie.annonces.push(m("jeu.a_vaincu", &[&j.nom, &self.nom])) }
    }

    /// Poison et brûlure.
    fn souffrir(&mut self, cx: &Contexte, sortie: &mut Sortie) {
        let c = &cx.s.regles.c;
        let (s, niveau) = (&c.stats, self.moi.niveau);
        let poison = if self.variante == Variante::Unique { s.poison_unique } else { s.poison_x };
        self.moi.finis(cx.temps);
        let pertes = self.moi.pertes(cx.pas, |e| poison * cx.foule.get(e.de).map_or(1.0, |j| c.ecart_degats(j.niveau, niveau)));
        for (quoi, perte, de) in pertes {
            self.moi.vie -= perte;
            self.moi.touche_a = cx.temps;
            sortie.effets.push(Effet::new(self.moi.pos, perte.to_string(), if quoi == Quoi::Brulure { "burn" } else { "hit" }));
            if self.moi.vie <= 0.0 {
                if cx.foule.get(de).is_some() { self.blesse_par(de, perte) }
                return self.mourir(cx, de, false, sortie);
            }
        }
    }

    fn avancer(&mut self, cx: &Contexte, proches: &[&Vu], appels: &[&Appel], actif: bool, sortie: &mut Sortie) {
        if !self.moi.etats.0.is_empty() { self.souffrir(cx, sortie) }
        if self.moi.mort { return }
        self.moi.retenir_le_geste(cx.temps);
        while let Some(p) = self.moi.arrivee(cx.temps) {
            if let Suite::Coup { cible, phys, mag, .. } = p.quoi && proie(cx, cible).is_some_and(|j| j.pos.loin(self.moi.pos) <= crate::combat::COUP_MAX) {
                self.frapper(cx, cible, phys, mag, true, sortie);
            }
        }
        if !actif && self.fait == Fait::Rien && self.embuscade.is_none() { return }
        let e = &cx.s.regles.c.especes[self.espece];
        self.moi.attente = (self.moi.attente - DT).max(0.0);
        if self.moi.etats.fige() || cx.temps < self.moi.occupe { return }
        if self.cible == 0 && let Some(a) = appels.iter().find(|a| a.espece == self.espece && a.pos.loin(self.moi.pos) < APPEL) { self.cible = a.qui }
        if !self.suivre_le_convoi(cx) {
            sortie.effets.push(Effet::new(self.moi.pos.plus(Point::new(0.0, -30.0), 1.0), m("jeu.pouf", &[]), "skill"));
            return sortie.retraits.push(self.moi.id);
        }
        // Très loin d'un coup : sa cible s'est téléportée.
        let mut proie = proie(cx, self.cible).filter(|j| j.pos.loin(self.moi.pos) < SEMES);
        if proie.is_none() { self.cible = 0 }
        if self.moi.pos.loin(self.maison) > LAISSE { (self.cible, self.fait) = (0, Fait::Rentre) }
        if self.fait == Fait::Rentre {
            self.moi.vie = self.moi.vie_max.min(self.moi.vie + self.moi.vie_max * 0.012);
            if self.marcher(cx, self.maison, 40.0, 1.0) { self.fait = Fait::Rien; self.degats_de.clear(); self.marche.oublier() }
            return;
        }
        if proie.is_none() && (matches!(e.comportement, Comportement::Agressif | Comportement::Collectif) || matches!(self.variante, Variante::Champion | Variante::Geant)) {
            proie = proches.iter().map(|j| (j.pos.loin(self.moi.pos), *j)).filter(|(d, _)| *d < e.detection).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, j)| Proie { id: j.id, pos: j.pos, en_3d: j.en_3d });
            if let Some(j) = &proie { self.cible = j.id; sortie.vers_joueurs.push((j.id, VersJoueur::Repere(self.moi.id))) }
        }
        if let Some(j) = proie { return self.combattre(cx, &j, sortie) }
        if self.fait == Fait::Rien { self.marche.oublier() }
        // Au calme depuis 10 s : sa vie remonte doucement.
        if cx.temps - self.moi.combat_a > 10.0 && self.moi.vie < self.moi.vie_max {
            self.moi.vie = self.moi.vie_max.min(self.moi.vie + self.moi.vie_max * 0.002);
            if self.moi.vie >= self.moi.vie_max { self.degats_de.clear() }
        }
        self.balade -= DT;
        if self.balade <= 0.0 {
            let mut h = rand::rng();
            self.balade = h.random_range(3.0..8.0);
            let (a, loin) = (h.random_range(0.0..TAU), h.random_range(0.0..6.0) * TUILE);
            let q = case_de(&cx.s.carte, self.maison.plus(Point::new(a.cos(), a.sin()), loin));
            if cx.s.carte.passable(q.0, q.1, true) { self.fait = Fait::Promene(centre(q)); self.marche.oublier() }
        }
        if let Fait::Promene(p) = self.fait && self.marcher(cx, p, 6.0, 0.5) { self.fait = Fait::Rien; self.marche.oublier() }
    }

    fn marcher(&mut self, cx: &Contexte, p: Point, arrive: f32, allure: f64) -> bool {
        let vitesse = cx.s.regles.c.especes[self.espece].vitesse * allure * (1.0 + self.moi.etats.ralenti()).max(0.2);
        matches!(self.marche.avancer(cx, &mut self.moi, vitesse, p, arrive, Marcheur::Monstre), Avance::Arrive)
    }

    fn combattre(&mut self, cx: &Contexte, j: &Proie, sortie: &mut Sortie) {
        let r = &cx.s.regles;
        let v = self.valeurs(&r.c);
        let portee = v.portee as f32 + 14.0;
        if self.moi.pos.loin(j.pos) > portee { self.marcher(cx, j.pos, portee - 6.0, 1.0); return }
        self.marche.pause();
        if self.moi.attente > 0.0 { return self.moi.regarder(j.pos) }
        // Ralenti, il frappe aussi moins souvent.
        self.moi.attente = v.cadence / (1.0 + self.moi.etats.ralenti()).clamp(0.4, 1.0);
        self.moi.agir(Action::Attaque, j.pos, cx.temps);
        if !j.en_3d { return self.frapper(cx, j.id, v.phys, v.mag, false, sortie) }
        let nom = r.c.especes.get_index(self.espece).expect("espèce").0;
        let geste = r.c.gestes.monstres.get(if nom.starts_with("bandit_") { "bandit" } else { nom }).copied().unwrap_or(0.3);
        self.moi.prevoir(cx.temps, geste, 0.0, Suite::Coup { cible: j.id, phys: v.phys, mag: v.mag, lent: 0.0, element: None });
    }

    pub fn frapper(&mut self, cx: &Contexte, cible: Id, phys: f64, mag: f64, cale: bool, sortie: &mut Sortie) {
        let c = &cx.s.regles.c;
        let (v, e) = (self.valeurs(c), &c.especes[self.espece]);
        self.moi.combat_a = cx.temps;
        let etat_x = e.element.map(|x| (x, self.chance_etat(c, e))).filter(|(_, x)| *x > 0.0);
        let a = Attaque { de: self.moi.id, pos: self.moi.pos, niveau: self.moi.niveau, phys, mag, taux: v.taux, critique: v.critique, etat_x, cale, ..Default::default() };
        sortie.vers_joueurs.push(match cx.foule.transport(cible) { Some((j, _)) => (j.id, VersJoueur::CoupTransport { a, nom: self.nom.clone() }), None => (cible, VersJoueur::Coup(a)) });
    }

    /// Un bandit ne lâche pas son transport, et attaque d'abord le maître. Faux : le transport n'est plus là, il s'enfuit.
    fn suivre_le_convoi(&mut self, cx: &Contexte) -> bool {
        let Some((id, fin)) = self.embuscade else { return true };
        let Some((maitre, x)) = cx.foule.transport(id) else { return false };
        if x.en_ville || x.pos.loin(self.moi.pos) > SEMES || self.cible == 0 && cx.temps > fin { return false }
        self.maison = self.moi.pos;
        if [0, id, maitre.id].contains(&self.cible) {
            let loin = if self.cible == maitre.id { 700.0 } else { 500.0 };
            self.cible = if !maitre.mort && !maitre.en_ville && maitre.pos.loin(self.moi.pos) < loin { maitre.id } else { id };
        }
        self.embuscade = Some((id, cx.temps + 60.0));
        true
    }

    pub fn ligne(&self, r: &Regles, temps: f64) -> Ligne {
        let c = &self.moi;
        let (nom, e) = r.c.especes.get_index(self.espece).expect("espèce");
        let v = vec![c.id.into(), "mob".into(), nom.into(), dixieme(c.pos.x as f64), dixieme(c.pos.y as f64), dixieme(c.vie), dixieme(c.vie_max), c.niveau.into(), c.drapeaux(temps).into(), c.face.into(),
            "".into(), self.nom.as_str().into(), e.couleur.as_str().into(), self.variante.nom().into(), 0.into(),
            dixieme(c.action_a), (c.action as i32).into(), V::Vec2(c.direction.x, c.direction.y), dixieme(c.touche_a), dixieme(c.chute_a), fins(&c.etats)];
        Ligne { id: c.id, v, corps: None }
    }
}

/// Les états dessinés, avec leur heure de fin.
pub fn fins(e: &crate::combat::Etats) -> V { V::Dico(e.visibles().map(|e| (e.quoi.nom().into(), dixieme(e.fin))).collect()) }

// ------------------------------------------------------------ tous les monstres

/// Les secteurs à moins de n secteurs d'un joueur.
fn autour(c: &Carte, centres: &HashSet<u32>, n: i32) -> Vec<bool> {
    let (l, h) = c.secteurs();
    let mut oui = vec![false; (l * h) as usize];
    for s in centres.iter().flat_map(|s| c.secteurs_autour(*s, n)) { oui[s as usize] = true }
    oui
}

#[derive(Default)]
struct Coin { l: Vec<Monstre> }

pub struct Monstres {
    zones: Zones,
    coins: HashMap<u32, Coin>,
    /// Dans quel secteur est chacun.
    ou: HashMap<Id, u32>,
    /// Secteurs dont les monstres de plein air sont là.
    peuples: HashSet<u32>,
    appels: Vec<Appel>,
}

impl Monstres {
    pub fn nouveaux(c: &Carte, r: &Regles, numeros: &Numeros) -> Result<Self> {
        let mut w = Self { zones: Zones::lire(c, r)?, coins: HashMap::new(), ou: HashMap::new(), peuples: HashSet::new(), appels: vec![] };
        let fixes: Vec<usize> = w.zones.l.iter().enumerate().flat_map(|(i, z)| vec![i; z.nombre]).collect();
        for z in fixes { w.renaitre(c, r, z, numeros) }
        Ok(w)
    }

    pub fn nombre(&self) -> usize { self.ou.len() }
    pub fn du_secteur(&self, s: u32) -> &[Monstre] { self.coins.get(&s).map_or(&[], |c| &c.l) }
    pub fn get(&self, id: Id) -> Option<&Monstre> { self.du_secteur(*self.ou.get(&id)?).iter().find(|m| m.moi.id == id) }
    /// Ceux des neuf secteurs autour de p.
    pub fn autour(&self, c: &Carte, p: Point) -> impl Iterator<Item = &Monstre> { self.a_la_ronde(c, p, 1) }
    pub fn a_la_ronde(&self, c: &Carte, p: Point, loin: i32) -> impl Iterator<Item = &Monstre> { c.secteurs_autour(secteur_de(c, p), loin).flat_map(|s| self.du_secteur(s)) }

    pub fn poser(&mut self, c: &Carte, x: Monstre) {
        let s = secteur_de(c, x.moi.pos);
        self.ou.insert(x.moi.id, s);
        self.coins.entry(s).or_default().l.push(x);
    }
    /// Un monstre de quête s'en va. Vaincu, il reste par terre comme les autres.
    pub fn retirer(&mut self, id: Id, numeros: &Numeros) {
        let Some(s) = self.ou.get(&id).copied() else { return };
        let Some(coin) = self.coins.get_mut(&s) else { return };
        if coin.l.extract_if(.., |x| x.moi.id == id && !x.moi.mort).count() == 0 { return }
        if coin.l.is_empty() { self.coins.remove(&s); }
        self.ou.remove(&id);
        numeros.rendre(id);
    }
    fn renaitre(&mut self, c: &Carte, r: &Regles, zone: usize, numeros: &Numeros) {
        let q = self.zones.place(c, &self.zones.l[zone], &mut rand::rng());
        let x = Monstre::naitre(r, &self.zones, numeros.suivant(), zone, q, None);
        self.poser(c, x);
    }

    /// Fait venir les monstres de plein air près des joueurs (« centres » : leurs secteurs), et partir ceux dont tout le monde est loin.
    pub fn peupler(&mut self, c: &Carte, r: &Regles, centres: &HashSet<u32>, menage: bool, numeros: &Numeros) {
        let proches = autour(c, centres, ACTIF);
        let neufs: Vec<u32> = (0..proches.len() as u32).filter(|s| proches[*s as usize] && !self.peuples.contains(s)).collect();
        let zones = &self.zones;
        let naissances: Vec<_> = neufs.par_iter().flat_map_iter(|s| zones.du_secteur(c, *s).into_iter().map(move |(z, q)| (*s, z, q))).collect();
        for (s, z, q) in naissances {
            let x = Monstre::naitre(r, &self.zones, numeros.suivant(), z, q, Some(s));
            self.poser(c, x);
        }
        self.peuples.extend(neufs);
        if !menage { return }
        let gardes = autour(c, centres, ACTIF + 1);
        let partis: Vec<u32> = self.peuples.iter().filter(|s| !gardes[**s as usize]).copied().collect();
        for s in partis {
            // Un mort reste jusqu'à sa réapparition : partir et revenir ne le fait pas renaître plus vite.
            let coins: Vec<u32> = c.secteurs_autour(s, 1).collect();
            if coins.iter().any(|k| self.du_secteur(*k).iter().any(|x| x.ne_dans == Some(s) && x.moi.mort)) { continue }
            for k in coins {
                let Some(coin) = self.coins.get_mut(&k) else { continue };
                for x in coin.l.extract_if(.., |x| x.ne_dans == Some(s)) { self.ou.remove(&x.moi.id); numeros.rendre(x.moi.id) }
                if coin.l.is_empty() { self.coins.remove(&k); }
            }
            self.peuples.remove(&s);
        }
    }

    /// Un pas de tous les monstres, après avoir reçu les coups des joueurs.
    pub fn avancer(&mut self, cx: &Contexte, centres: &HashSet<u32>, recus: Vec<(Id, VersMonstre)>) -> Sortie {
        let numeros = cx.numeros;
        let (c, r) = (&cx.s.carte, &cx.s.regles);
        let mut courrier: HashMap<u32, Vec<(Id, VersMonstre)>> = HashMap::new();
        for (id, v) in recus { if let Some(s) = self.ou.get(&id) { courrier.entry(*s).or_default().push((id, v)) } }
        let actifs = autour(c, centres, ACTIF);
        let appels = std::mem::take(&mut self.appels);
        let faits: Vec<(u32, Sortie, Vec<Monstre>)> = self.coins.par_iter_mut().map(|(&s, coin)| {
            let mut sortie = Sortie::default();
            let actif = actifs[s as usize];
            let proches = if actif { cx.foule.proies(c, s) } else { vec![] };
            let appels: Vec<&Appel> = if appels.is_empty() { vec![] } else { c.secteurs_autour(s, 1).flat_map(|k| appels.iter().filter(move |a| a.secteur == k)).collect() };
            for (id, v) in courrier.get(&s).into_iter().flatten() {
                if let Some(x) = coin.l.iter_mut().find(|x| x.moi.id == *id) { x.recevoir(cx, v, &mut sortie, &mut au_hasard) }
            }
            for x in &mut coin.l { x.avancer(cx, &proches, &appels, actif, &mut sortie) }
            // Ceux qui changent de secteur, et les morts qui vont renaître.
            let partis = coin.l.extract_if(.., |x| if x.moi.mort { cx.temps >= x.revient_a } else { x.moi.bouge_a == cx.temps && secteur_de(c, x.moi.pos) != s }).collect();
            (s, sortie, partis)
        }).collect();
        let mut tout = Sortie::default();
        for (s, sortie, partis) in faits {
            tout = tout.ajouter(sortie);
            for x in partis {
                if !x.moi.mort { self.poser(c, x); continue }
                self.ou.remove(&x.moi.id);
                numeros.rendre(x.moi.id);
                match x.ne_dans {
                    _ if x.de_quete => {}
                    None => self.renaitre(c, r, x.zone, numeros),
                    Some(_) => { let y = Monstre::naitre(r, &self.zones, numeros.suivant(), x.zone, case_de(c, x.maison), x.ne_dans); self.poser(c, y) }
                }
            }
            if self.coins.get(&s).is_some_and(|k| k.l.is_empty()) { self.coins.remove(&s); }
        }
        self.appels = std::mem::take(&mut tout.appels);
        tout
    }
}

/// Pour essais.rs : des monstres posés à la main.
#[cfg(test)]
impl Monstres {
    pub fn vides(c: &Carte, r: &Regles) -> Self { Self { zones: Zones::lire(c, r).unwrap(), coins: HashMap::new(), ou: HashMap::new(), peuples: HashSet::new(), appels: vec![] } }
    pub fn pour_essai(&mut self, id: Id) -> Option<&mut Monstre> { self.coins.values_mut().flat_map(|c| &mut c.l).find(|x| x.moi.id == id) }
    pub fn mettre(&mut self, c: &Carte, r: &Regles, espece: &str, variante: Variante, id: Id, pos: Point) -> &mut Monstre {
        let mut x = Monstre::naitre(r, &self.zones, id, 0, (0, 0), None);
        (x.espece, x.variante) = (r.c.especes.get_index_of(espece).unwrap(), variante);
        let e = &r.c.especes[x.espece];
        x.moi = Combattant::new(id, e.niveau, pos);
        x.moi.vie_max = e.vie * r.c.variantes[&variante].vie;
        (x.moi.vie, x.nom, x.maison, x.balade) = (x.moi.vie_max, e.label.clone(), pos, 9999.0);
        self.poser(c, x);
        self.modifier(id)
    }
    pub fn oublier(&mut self, id: Id) { if let Some(s) = self.ou.remove(&id) && let Some(c) = self.coins.get_mut(&s) { c.l.retain(|x| x.moi.id != id) } }
    pub fn modifier(&mut self, id: Id) -> &mut Monstre { self.coins.get_mut(&self.ou[&id]).unwrap().l.iter_mut().find(|m| m.moi.id == id).unwrap() }
    /// Les espèces qui naissent en plein air dans ce secteur.
    pub fn naissances(&self, c: &Carte, s: u32) -> Vec<usize> { self.zones.du_secteur(c, s).into_iter().map(|(z, _)| self.zones.l[z].espece).collect() }
}
