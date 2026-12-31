//! Trouver un chemin (find_path dans rpg_world.gd et monde_routes.gd). Un long trajet se fait par morceaux de 40 cases, tout droit vers
//! le but ; un lac ou une montagne se contourne avec la carte des grands obstacles.
use crate::regles::n;
use commun::carte::Carte;
use std::{cell::RefCell, cmp::Ordering, collections::{BinaryHeap, VecDeque}, f32::consts::SQRT_2};

pub const TUILE: f32 = 32.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point { pub x: f32, pub y: f32 }
impl Point {
    pub fn new(x: f32, y: f32) -> Self { Self { x, y } }
    pub fn vers(self, b: Point) -> Point { Point::new(b.x - self.x, b.y - self.y) }
    pub fn long(self) -> f32 { self.x.hypot(self.y) }
    pub fn loin(self, b: Point) -> f32 { self.vers(b).long() }
    pub fn plus(self, d: Point, k: f32) -> Point { Point::new(self.x + d.x * k, self.y + d.y * k) }
}
pub type Case = (i32, i32);

pub fn case_de(c: &Carte, p: Point) -> Case { (((p.x / TUILE) as i32).clamp(0, c.largeur - 1), ((p.y / TUILE) as i32).clamp(0, c.hauteur - 1)) }
pub fn centre((x, y): Case) -> Point { Point::new((x as f32 + 0.5) * TUILE, (y as f32 + 0.5) * TUILE) }
/// Dans quel secteur est ce point.
pub fn secteur_de(c: &Carte, p: Point) -> u32 {
    let (x, y) = case_de(c, p);
    (y / c.secteur * c.secteurs().0 + x / c.secteur) as u32
}
fn ecart(a: Case, b: Case) -> f32 { ((a.0 - b.0) as f32).hypot((a.1 - b.1) as f32) }

// ------------------------------------------------------------ la recherche, sur n'importe quelle grille

const PERSONNE: u8 = 8;
const PAS: [(i32, i32, f32); 8] = [(1, 0, 1.0), (-1, 0, 1.0), (0, 1, 1.0), (0, -1, 1.0), (1, 1, SQRT_2), (1, -1, SQRT_2), (-1, 1, SQRT_2), (-1, -1, SQRT_2)];

/// Une feuille de brouillon, gardée d'une recherche à l'autre. « page » évite de l'effacer à chaque fois.
struct Brouillon { largeur: i32, hauteur: i32, page: u32, vu: Vec<u32>, cout: Vec<f32>, venu: Vec<u8>, a_voir: BinaryHeap<AVoir> }
struct AVoir { total: f32, cout: f32, i: u32 }
impl PartialEq for AVoir { fn eq(&self, o: &Self) -> bool { self.cmp(o) == Ordering::Equal } }
impl Eq for AVoir {}
impl PartialOrd for AVoir { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) } }
impl Ord for AVoir { fn cmp(&self, o: &Self) -> Ordering { o.total.total_cmp(&self.total) } }

impl Brouillon {
    fn new(largeur: i32, hauteur: i32) -> Self {
        let n = (largeur * hauteur) as usize;
        Self { largeur, hauteur, page: 0, vu: vec![0; n], cout: vec![0.0; n], venu: vec![0; n], a_voir: BinaryHeap::new() }
    }

    /// Le plus court chemin de s à g (sans s), ou jusqu'au point le plus proche atteint après « max » cases. « coin » : la case en haut à gauche de la feuille.
    fn chercher(&mut self, coin: Case, s: Case, g: Case, max: usize, libre: impl Fn(Case) -> bool, reste: impl Fn(Case) -> f32) -> (bool, Vec<Case>) {
        let (l, h) = (self.largeur, self.hauteur);
        let case = |i: u32| (i as i32 % l + coin.0, i as i32 / l + coin.1);
        let depart = ((s.1 - coin.1) * l + s.0 - coin.0) as u32;
        self.page = self.page.wrapping_add(1);
        if self.page == 0 { self.vu.fill(0); self.page = 1 }
        self.a_voir.clear();
        (self.vu[depart as usize], self.cout[depart as usize], self.venu[depart as usize]) = (self.page, 0.0, PERSONNE);
        self.a_voir.push(AVoir { total: 0.0, cout: 0.0, i: depart });
        let (mut proche, mut proche_h, mut vues, mut trouve) = (depart, reste(s), 0, false);
        while let Some(AVoir { cout, i, .. }) = self.a_voir.pop() {
            if cout > self.cout[i as usize] { continue }   // on est revenu ici par plus court
            vues += 1;
            let q = case(i);
            if q == g { (proche, trouve) = (i, true); break }
            let r = reste(q);
            if r < proche_h { (proche, proche_h) = (i, r) }
            if vues >= max { break }
            for (k, &(dx, dy, prix)) in PAS.iter().enumerate() {
                let (x, y) = (q.0 + dx, q.1 + dy);
                if !(0..l).contains(&(x - coin.0)) || !(0..h).contains(&(y - coin.1)) || !libre((x, y)) { continue }
                if dx != 0 && dy != 0 && !(libre((x, q.1)) && libre((q.0, y))) { continue }
                let (j, cout) = (((y - coin.1) * l + x - coin.0) as usize, cout + prix);
                if self.vu[j] != self.page || cout < self.cout[j] {
                    (self.vu[j], self.cout[j], self.venu[j]) = (self.page, cout, k as u8);
                    self.a_voir.push(AVoir { total: cout + reste((x, y)), cout, i: j as u32 });
                }
            }
        }
        let mut cases = vec![];
        let mut i = proche;
        while self.venu[i as usize] != PERSONNE {
            cases.push(case(i));
            let (dx, dy, _) = PAS[self.venu[i as usize] as usize];
            i = (i as i32 - dy * l - dx) as u32;
        }
        cases.reverse();
        (trouve, cases)
    }
}

// ------------------------------------------------------------ de près, case par case

const COTE: i32 = 384;
thread_local! {
    static BROUILLON: RefCell<Brouillon> = RefCell::new(Brouillon::new(COTE, COTE));
    static GRAND_BROUILLON: RefCell<Option<Brouillon>> = const { RefCell::new(None) };
}

/// Les points par où passer ; vide : impossible d'approcher. « max » : cases regardées avant d'abandonner.
pub fn precis(c: &Carte, de: Point, a: Point, max: usize, monstre: bool) -> Vec<Point> {
    let s = case_de(c, de);
    let mut g = case_de(c, a);
    let direct = c.passable(g.0, g.1, monstre);
    if !direct {
        let Some(libre) = case_libre(c, g, monstre) else { return vec![] };
        g = libre;
    }
    if s == g { return vec![if direct { a } else { centre(g) }] }
    if droit(c, de, a, monstre) { return vec![a] }
    let (trouve, cases) = BROUILLON.with_borrow_mut(|b| b.chercher((s.0 - COTE / 2, s.1 - COTE / 2), s, g, max, |(x, y)| c.passable(x, y, monstre), |q| ecart(q, g)));
    // Pas trouvé : si c'est loin, on avance jusqu'au point le plus proche ; sinon, c'est impossible.
    if !trouve && ecart(s, g) < 30.0 { return vec![] }
    let mut points: Vec<Point> = cases.into_iter().map(centre).collect();
    if trouve && direct && let Some(p) = points.last_mut() { *p = a }
    lisser(c, de, &points, monstre)
}

/// La case libre la plus proche de g.
pub fn case_libre(c: &Carte, g: Case, monstre: bool) -> Option<Case> {
    (0..6).find_map(|r| (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (g.0 + dx, g.1 + dy))).find(|q| c.passable(q.0, q.1, monstre)))
}

/// Peut-on y aller tout droit ? On regarde les mêmes points que Godot.
pub fn droit(c: &Carte, a: Point, b: Point, monstre: bool) -> bool {
    let n = (a.loin(b) as f64 / (TUILE as f64 * 0.4)) as i32 + 1;
    (0..=n).all(|i| { let (x, y) = case_de(c, a.plus(a.vers(b), (i as f64 / n as f64) as f32)); c.passable(x, y, monstre) })
}

/// Retire les points inutiles : de chaque point, on vise le plus loin qui reste en ligne droite.
fn lisser(c: &Carte, de: Point, points: &[Point], monstre: bool) -> Vec<Point> {
    const VISER: usize = 100;   // au-delà, une ligne droite est trop rare pour la chercher
    let (mut out, mut ici, mut i) = (vec![], de, 0);
    while i < points.len() {
        let bon = (i + 1..points.len().min(i + VISER)).rev().find(|&j| droit(c, ici, points[j], monstre)).unwrap_or(i);
        ici = points[bon];
        out.push(ici);
        i = bon + 1;
    }
    out
}

// ------------------------------------------------------------ de loin

pub const PRES: f32 = 24.0 * TUILE;
const MORCEAU: f32 = 40.0 * TUILE;

pub struct Chemins {
    /// Les blocs qui se rejoignent ont le même numéro (0 : obstacle) : on sait tout de suite si un trajet est impossible.
    pays: Vec<u16>,
    /// Bloc au milieu de chaque donjon, et son entrée, au sud.
    donjons: Vec<(Case, Point)>,
}

pub enum Trouve {
    /// Le prochain morceau du trajet ; vide : impossible d'approcher.
    Morceau(Vec<Point>),
    /// Un lac ou une montagne sur la route de ce point : demander « contourner », puis « suivre ». Traverser le monde demande jusqu'à
    /// 90 ms de calcul : à faire à côté, sans retarder le monde.
    Contourner(Point),
}

impl Chemins {
    pub fn nouveau(c: &Carte) -> Self {
        let (l, h) = c.blocs();
        let mut pays = vec![0u16; (l * h) as usize];
        let (mut numero, mut file) = (0, VecDeque::new());
        for depart in 0..l * h {
            if pays[depart as usize] != 0 || c.obstacle(depart % l, depart / l) { continue }
            numero += 1;   // au-delà de 65535 morceaux, la carte serait en miettes : arrêt net au démarrage
            pays[depart as usize] = numero;
            file.push_back((depart % l, depart / l));
            while let Some((x, y)) = file.pop_front() {
                for (x, y) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                    if !c.obstacle(x, y) && pays[(y * l + x) as usize] == 0 { pays[(y * l + x) as usize] = numero; file.push_back((x, y)) }
                }
            }
        }
        let donjons = c.infos["donjons"].as_array().into_iter().flatten().map(|d| {
            let (x, y) = (n(&d[0], 0.0) as i32, n(&d[1], 0.0) as i32);
            let m = milieu(c, (x, y));
            ((x, y), centre((m.0, m.1 + 24)))
        }).collect();
        Self { pays, donjons }
    }

    /// Le prochain morceau du trajet vers a.
    pub fn trouver(&self, c: &Carte, de: Point, mut a: Point, monstre: bool) -> Trouve {
        let tout_pres = |a| Trouve::Morceau(precis(c, de, a, 20_000, monstre));
        if monstre { return tout_pres(a) }
        if de.loin(a) < PRES {
            let l = precis(c, de, a, 20_000, false);
            if !l.is_empty() { return Trouve::Morceau(l) }
        }
        // Un donjon n'a qu'une entrée : on passe toujours par elle.
        for &(d, entree) in &self.donjons {
            let (dedans, but_dedans) = (ecart(bloc_de(c, de), d) < 6.0, ecart(bloc_de(c, a), d) < 6.0);
            if dedans { return tout_pres(if but_dedans || de.loin(entree) < 2.0 * TUILE { a } else { entree }) }
            if but_dedans && de.loin(entree) < 2.0 * TUILE { return tout_pres(a) }
            if but_dedans { a = entree }
        }
        let loin = de.loin(a);
        if loin >= PRES {
            let etape = if loin > MORCEAU { de.plus(de.vers(a), MORCEAU / loin) } else { a };
            if droit(c, de, etape, false) { return Trouve::Morceau(vec![etape]) }
            // Un arbre, un rocher, une maison : on les contourne sur place.
            let l = precis(c, de, etape, 4000, false);
            if l.last().is_some_and(|p| p.loin(etape) < 3.0 * TUILE) { return Trouve::Morceau(l) }
        }
        Trouve::Contourner(a)
    }

    /// Le grand détour complet, bloc par bloc, du but au départ (le prochain point est à la fin). Il faut le suivre jusqu'au bout, sinon
    /// on revient devant la montagne.
    pub fn contourner(&self, c: &Carte, de: Point, a: Point) -> Vec<Point> {
        let ((l, h), g) = (c.blocs(), bloc_de(c, a));
        let pays = |q: Case| self.pays[(q.1 * l + q.0) as usize];
        let Some(ici) = self.bloc_libre(c, bloc_de(c, de), |_| true) else { return vec![] };
        // Le but est dans un creux de la montagne : on vise l'endroit le plus proche où l'on peut aller.
        let Some(la) = self.bloc_libre(c, g, |q| pays(q) == pays(ici)) else { return vec![] };
        let octile = |q: Case| { let (x, y) = ((q.0 - la.0).abs() as f32, (q.1 - la.1).abs() as f32); x.max(y) + (SQRT_2 - 1.0) * x.min(y) };
        let (_, blocs) = GRAND_BROUILLON.with_borrow_mut(|b| b.get_or_insert_with(|| Brouillon::new(l, h)).chercher((0, 0), ici, la, usize::MAX, |(x, y)| !c.obstacle(x, y), octile));
        let mut points: Vec<Point> = blocs.into_iter().map(|q| centre(milieu(c, q))).collect();
        if la == g && let Some(p) = points.last_mut() { *p = a }
        points.reverse();
        points
    }

    fn bloc_libre(&self, c: &Carte, g: Case, bon: impl Fn(Case) -> bool) -> Option<Case> {
        (0..40i32).find_map(|r| (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).filter(|(dx, dy)| dx.abs().max(dy.abs()) == r)
            .map(|(dx, dy)| (g.0 + dx, g.1 + dy)).find(|&q| !c.obstacle(q.0, q.1) && bon(q)))
    }
}

fn bloc_de(c: &Carte, p: Point) -> Case { let (x, y) = case_de(c, p); (x / c.bloc, y / c.bloc) }
fn milieu(c: &Carte, (x, y): Case) -> Case { (x * c.bloc + c.bloc / 2, y * c.bloc + c.bloc / 2) }

/// Le prochain morceau d'un grand détour : tout droit tant que rien ne bloque.
pub fn suivre(c: &Carte, de: Point, detour: &mut Vec<Point>) -> Vec<Point> {
    let (mut out, mut ici, mut long, mut rates) = (vec![], de, 0.0, 0);
    while long < 2.0 * MORCEAU && !detour.is_empty() {
        let mut k = detour.len() - 1;
        while k > 0 && droit(c, ici, detour[k - 1], false) { k -= 1 }
        let p = detour[k];
        detour.truncate(k);
        if droit(c, ici, p, false) { out.push(p) } else {
            let l = precis(c, ici, p, 4000, false);
            if l.is_empty() {
                // Ce point est dans une maison ou un bosquet : on essaie les suivants.
                rates += 1;
                if rates > 12 { detour.clear() }
                continue;
            }
            out.extend(l);
        }
        let arrive = out[out.len() - 1];
        (long, ici, rates) = (long + ici.loin(arrive), arrive, 0);
    }
    out
}

#[cfg(test)]
mod essais {
    use super::*;
    use serde_json::Value;
    use std::{path::Path, time::{Duration, Instant}};

    /// Avec ou sans l'aide de la distance à vol d'oiseau, le chemin a la même longueur : c'est bien le plus court.
    #[test]
    fn le_plus_court() {
        let c = Carte::charger(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../carte")).unwrap();
        let mut b = Brouillon::new(COTE, COTE);
        let (mut faits, mut i) = (0, 0i64);
        while faits < 200 {
            i += 1;
            let (s, g) = (((i * 7919 % 4500) as i32 + 100, (i * 104729 % 4200) as i32 + 100), ((i * 7919 % 4500 + i * 31 % 61 - 30) as i32 + 100, (i * 104729 % 4200 + i * 17 % 61 - 30) as i32 + 100));
            if !c.passable(s.0, s.1, false) || !c.passable(g.0, g.1, false) { continue }
            let mut longueur = |aide: f32| {
                let (trouve, l) = b.chercher((s.0 - COTE / 2, s.1 - COTE / 2), s, g, usize::MAX, |(x, y)| c.passable(x, y, false), |q| ecart(q, g) * aide);
                trouve.then(|| l.iter().fold((0.0, s), |(n, p), q| (n + ecart(p, *q), *q)).0)
            };
            let (avec, sans) = (longueur(1.0), longueur(0.0));
            assert!((avec.unwrap_or(-1.0) - sans.unwrap_or(-1.0)).abs() < 0.01, "{s:?} -> {g:?} : {avec:?} au lieu de {sans:?}");
            faits += 1;
        }
    }

    /// Les mêmes trajets que dans Godot (godot/verifier.gd), de bout en bout : on finit au moins aussi près, et sans détour en plus.
    #[test]
    fn memes_chemins_que_godot() {
        let ici = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let Ok(t) = std::fs::read(ici.join("target/verif.json")) else { return eprintln!("target/verif.json absent : lancer verifier.bat") };
        let v: Value = serde_json::from_slice(&t).unwrap();
        let c = Carte::charger(&ici.join("carte")).unwrap();
        let debut = Instant::now();
        let chemins = Chemins::nouveau(&c);
        println!("préparation : {:?}", debut.elapsed());
        let (mut temps, mut grands, mut mieux, mut pires, mut total, mut total_godot) = (vec![], vec![], 0, vec![], 0.0, 0.0);
        for l in v["chemins"].as_array().unwrap() {
            let x = |i: usize| n(&l[i], 0.0) as f32;
            let (de, a, attendu, fin) = (Point::new(x(0), x(1)), Point::new(x(2), x(3)), x(4), x(5));
            let (mut ici, mut long, mut detour) = (de, 0.0, vec![]);
            for _ in 0..500 {
                let mut points = vec![];
                if detour.is_empty() {
                    let debut = Instant::now();
                    let t = chemins.trouver(&c, ici, a, false);
                    temps.push(debut.elapsed());
                    match t {
                        Trouve::Morceau(l) => points = l,
                        Trouve::Contourner(a) => {
                            let debut = Instant::now();
                            detour = chemins.contourner(&c, ici, a);
                            grands.push(debut.elapsed());
                        }
                    }
                }
                if !detour.is_empty() { points = suivre(&c, ici, &mut detour) }
                if points.is_empty() { break }
                for p in points {
                    assert!(droit(&c, ici, p, false), "passe à travers un obstacle : {l}");
                    long += ici.loin(p);
                    ici = p;
                }
                if ici.loin(a) < 4.0 { break }
            }
            let reste = ici.loin(a);
            if reste > fin + 1.0 { pires.push(format!("s'arrête à {reste:.0} : {l}")); continue }
            if reste < fin - 1.0 { mieux += 1; continue }
            if long > attendu * 1.15 + 32.0 { pires.push(format!("{long:.0} au lieu de {attendu:.0} : {l}")) }
            (total, total_godot) = (total + long, total_godot + attendu);
        }
        for (quoi, l) in [("morceaux", &mut temps), ("grands détours", &mut grands)] {
            l.sort();
            println!("{} {quoi} : {:?} en moyenne, {:?} au plus", l.len(), l.iter().sum::<Duration>() / l.len() as u32, l[l.len() - 1]);
        }
        println!("{} trajets, {mieux} arrivent plus près que Godot ; longueur : {:.1} % de celle de Godot", v["chemins"].as_array().unwrap().len(), 100.0 * total / total_godot);
        // À égalité, deux chemins peuvent passer de chaque côté d'un arbre : le hasard en rend quelques-uns plus longs.
        assert!(pires.len() * 100 <= v["chemins"].as_array().unwrap().len(), "{} moins bons :\n{}", pires.len(), pires.join("\n"));
    }
}
