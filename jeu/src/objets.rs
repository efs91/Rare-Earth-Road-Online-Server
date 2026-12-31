//! Les règles des objets : tirages au sort, options magiques, prix, cases du sac et du coffre (rpg_world.gd : roll_*, _add_item, _inv_move, _equip, _stock_*).
//! Un objet passe d'une case à l'autre, et une pile se vide de ce qu'elle donne : rien ne se perd, rien ne se double.
use crate::{quetes::est_objet_de_quete, perso::{Cases, Objet, Perso, SACOCHE, stats_de_base}, regles::{Regles, n, t}, sac::Journal};
use commun::langue::m;
use rand::RngExt;
use serde_json::{Map, Value, json};

/// Err : pourquoi c'est non, à dire au joueur.
pub type Refus = Result<(), String>;

/// Les tirages au sort ; dans les essais, ce sont ceux de Godot.
pub trait Des {
    /// De 0 à 1.
    fn part(&mut self) -> f64;
    /// Un nombre entier de a à b, b compris.
    fn entre(&mut self, a: i64, b: i64) -> i64;
    fn reel(&mut self, a: f64, b: f64) -> f64;
}
pub struct VraisDes;
// Dans un essai, les ordres d'un programme tirent eux aussi les nombres de Godot.
#[cfg(test)]
thread_local! { pub static DES: std::cell::RefCell<Option<Godot>> = const { std::cell::RefCell::new(None) }; }
#[cfg(test)]
fn truque<T>(f: impl FnOnce(&mut Godot) -> T) -> Option<T> { DES.with(|d| d.borrow_mut().as_mut().map(f)) }
#[cfg(not(test))]
fn truque<T>(_: impl FnOnce(&mut Godot) -> T) -> Option<T> { None }
impl Des for VraisDes {
    fn part(&mut self) -> f64 { truque(Des::part).unwrap_or_else(|| rand::rng().random_range(0.0..1.0)) }
    fn entre(&mut self, a: i64, b: i64) -> i64 { truque(|g| g.entre(a, b)).unwrap_or_else(|| rand::rng().random_range(a..=b)) }
    fn reel(&mut self, a: f64, b: f64) -> f64 { a + self.part() * (b - a) }
}

/// Les tirages de Godot (RandomNumberGenerator) : même graine, mêmes nombres. Pour ce qui doit être au même endroit sur les deux serveurs, et pour les essais.
pub struct Godot { etat: u64 }
const PAS: u64 = 1442695040888963407 << 1 | 1;
impl Godot {
    pub fn new(graine: u64) -> Self {
        let mut g = Self { etat: 0 };
        g.suivant();
        g.etat = g.etat.wrapping_add(graine);
        g.suivant();
        g
    }
    fn suivant(&mut self) -> u32 {
        let e = self.etat;
        self.etat = e.wrapping_mul(6364136223846793005).wrapping_add(PAS);
        ((((e >> 18) ^ e) >> 27) as u32).rotate_right((e >> 59) as u32)
    }
    fn court(&mut self) -> f32 {
        let zeros = match self.suivant() { 0 => return 0.0, x => x.leading_zeros() };
        (self.suivant() | 0x8000_0001) as f32 * 2f32.powi(-32 - zeros as i32)
    }
}
impl Des for Godot {
    fn part(&mut self) -> f64 { self.court() as f64 }
    fn entre(&mut self, a: i64, b: i64) -> i64 {
        if a == b { return a }
        let bornes = (b - a) as u32 + 1;
        loop { let x = self.suivant(); if x >= bornes.wrapping_neg() % bornes { return a + (x % bornes) as i64 } }
    }
    fn reel(&mut self, a: f64, b: f64) -> f64 { (self.court() * (b as f32 - a as f32) + a as f32) as f64 }
}

pub fn rien_ici() -> String { m("jeu.il_n_y_a_rien_a_cet", &[]) }
pub fn sac_plein() -> String { m("jeu.mon_inventaire_est_plein", &[]) }

// ------------------------------------------------------------ un objet

pub fn est_une_piece(d: &Value) -> bool { matches!(t(&d["type"]), "arme" | "armure" | "bijou") }
/// Chance, Stabilité : un compteur de charges, pas une valeur tirée.
pub fn a_charges(r: &Regles, k: &str) -> bool { r.section("options")[k]["charges"] == true }
/// Toutes les options qui vont sur cet objet, dans l'ordre des règles.
pub fn options_pour<'a>(r: &'a Regles, d: &Value) -> Vec<&'a str> {
    let genre = if d["blocage"] == true { "bouclier" } else { t(&d["type"]) };
    r.section("options").as_object().into_iter().flatten().filter(|(_, o)| o["pour"].as_array().is_some_and(|l| l.iter().any(|g| g == genre))).map(|(k, _)| k.as_str()).collect()
}
/// Ce que vaut l'option k sur un objet de ce degré, pour une qualité de 0 à 100.
fn valeur_option(r: &Regles, k: &str, d: &Value, qualite: f64) -> i64 {
    let o = &r.section("options")[k];
    let degre = if o["par_degre"] == true { (n(&d["degre"], 1.0) as i64).max(1) as f64 } else { 1.0 };
    let bas = o["min_fixe"].as_f64().unwrap_or(n(&o["min"], 0.0) * degre);
    (bas + (n(&o["max"], 0.0) * degre - bas) * qualite / 100.0).round() as i64
}
/// Beaucoup de petites qualités, de rares grosses. Plusieurs essais : le meilleur.
pub fn tirer_qualite(r: &Regles, essais: usize, des: &mut dyn Des) -> i64 {
    (0..essais).map(|_| {
        let mut x = des.part();
        r.section("alchimie")["qualites"].as_array().into_iter().flatten().find(|l| { x -= n(&l[1], 0.0); x < 0.0 }).map_or(0, |l| n(&l[0], 0.0) as i64)
    }).max().unwrap_or(0)
}

impl Objet {
    /// Un objet qui n'est encore dans aucun sac.
    pub fn simple(id: &str, q: i64) -> Self { Self { id: id.into(), q, uid: 0, plus: 0, rar: 0, dur: None, bs: None, opt: None, autres: Map::new() } }

    pub fn nom(&self, r: &Regles) -> String {
        let nom = t(&r.objet(&self.id)["label"]);
        let nom = if nom.is_empty() { self.id.as_str() } else { nom };
        if self.plus > 0 { format!("{nom} +{}", self.plus) } else { nom.into() }
    }

    pub fn charges(&self, k: &str) -> i64 { self.opt.as_ref().and_then(|o| o.get(k)).copied().unwrap_or(0) }
    pub fn depenser_charge(&mut self, k: &str) -> bool {
        let Some(opt) = self.opt.as_mut().filter(|o| o.get(k).is_some_and(|c| *c > 0)) else { return false };
        opt[k] -= 1;
        if opt[k] <= 0 { opt.shift_remove(k); }
        true
    }

    pub fn poser_option(&mut self, r: &Regles, k: &str, qualite: i64) {
        let opt = self.opt.get_or_insert_default();
        if a_charges(r, k) {
            let max = r.nombre("alchimie", "charges_max", 6.0) as i64;
            let c = opt.entry(k.into()).or_default();
            *c = (*c + 1).min(max);
            return;
        }
        opt.insert(k.into(), valeur_option(r, k, r.objet(&self.id), qualite as f64));
        if let Value::Object(q) = self.autres.entry("optq").or_insert_with(|| json!({})) { q.insert(k.into(), qualite.into()); }
    }

    /// Qualité d'une option de cet objet ; si elle n'est pas notée, on la retrouve d'après la valeur.
    pub fn qualite(&self, r: &Regles, k: &str) -> i64 {
        if let Some(q) = self.autres.get("optq").and_then(|q| q.get(k)) { return n(q, 0.0) as i64 }
        if r.section("options").get(k).is_none() { return 0 }
        let d = r.objet(&self.id);
        let bas = valeur_option(r, k, d, 0.0) as f64;
        (((self.charges(k) as f64 - bas) / (valeur_option(r, k, d, 100.0) as f64 - bas).max(1.0) * 100.0).round() as i64).clamp(0, 100)
    }

    /// Options différentes, tirées au hasard.
    pub fn tirer_options(&mut self, r: &Regles, combien: usize, des: &mut dyn Des) {
        let mut l = options_pour(r, r.objet(&self.id));
        for _ in 0..combien.min(l.len()) {
            let k = l.remove(des.entre(0, l.len() as i64 - 1) as usize);
            self.poser_option(r, k, tirer_qualite(r, 1, des));
        }
    }

    /// Une pièce donnée par une quête : déjà améliorée, avec des options et toutes ses stats de base montées (regles.json, « butin » : quete).
    pub fn pimper(&mut self, r: &Regles, des: &mut dyn Des) {
        let (d, q) = (r.objet(&self.id), &r.section("butin")["quete"]);
        if !est_une_piece(d) || q.is_null() { return }
        let tirer = |k: &str, des: &mut dyn Des| des.entre(n(&q[k][0], 0.0) as i64, n(&q[k][1], 0.0) as i64);
        self.plus = n(&q["plus"], 0.0) as i64;
        let options = tirer("options", des) as usize;
        self.tirer_options(r, options, des);
        self.bs = Some(stats_de_base(d).into_iter().map(|k| (k.to_owned(), tirer("stats", des))).collect());
    }

    /// Un objet trouvé sur un monstre : la moitié de ses stats au moins sont changées, toutes avec un sceau. La première est une stat de combat.
    pub fn tirer_stats(&mut self, r: &Regles, des: &mut dyn Des) {
        let regles = r.section("butin");
        let mut l = stats_de_base(r.objet(&self.id));
        let bornes = &regles["sceau_tirage"][self.rar.clamp(0, 4) as usize];
        let (bas, haut) = (n(&bornes[0], 0.0) as i64, n(&bornes[1], 0.0) as i64);
        let long = l.len() as i64;
        let combien = if long > 2 && !(self.rar > 0 && regles["sceau_tout"] == true) { des.entre((long + 1) / 2, long - 1) } else { long };
        let mut bs = indexmap::IndexMap::new();
        for i in 0..combien {
            let mut choix: Vec<usize> = (0..l.len()).filter(|&j| i > 0 || l[j] != "dur").collect();
            if choix.is_empty() { choix = (0..l.len()).collect() }
            let k = l.remove(choix[des.entre(0, choix.len() as i64 - 1) as usize]);
            let v = des.entre(bas, haut);
            bs.insert(k.to_owned(), if v != 0 { v } else { 5 });
        }
        self.bs = Some(bs);
    }

    /// Une part de son prix (un quart), ou son montant à lui, puis plus avec un sceau, un +N et des options. Les réglages de l'appli
    /// d'équilibrage ne sont dans les règles que s'ils ont changé. Pareil dans le jeu : rpg_world.gd, sell_price.
    pub fn prix_de_vente(&self, r: &Regles) -> i64 {
        let (d, sceau) = (r.objet(&self.id), r.rarete(self.rar));
        let prix = n(&d["prix"], 0.0);
        if prix <= 0.0 { return 0 }
        let options = self.opt.as_ref().map_or(0, |o| o.len()) as f64;
        let p = d["reprise"].as_f64().unwrap_or_else(|| prix * r.nombre("reprise", "part", 0.25));
        let p = p * (1.0 + sceau["reprise"].as_f64().unwrap_or_else(|| n(&sceau["bonus"], 0.0) * 2.0));
        ((p * (1.0 + r.nombre("reprise", "plus", 0.2) * self.plus as f64 + r.nombre("reprise", "option", 0.25) * options)) as i64).max(1)
    }

    /// Verse ce qui tient dans une autre pile du même objet.
    fn verser(&mut self, pile: &mut Objet, max: i64) {
        let x = self.q.min(max - pile.q).max(0);
        (self.q, pile.q) = (self.q - x, pile.q + x);
    }
}

// ------------------------------------------------------------ le sac et l'équipement

/// Les cases de la sacoche n'acceptent que leur objet.
pub fn accepte(r: &Regles, i: usize, id: &str) -> bool { i < r.places_du_sac() || SACOCHE.get(i - r.places_du_sac()) == Some(&id) }

impl Perso {
    /// Une case du sac avec quelque chose dedans.
    pub fn case(&self, i: i64) -> Option<usize> { usize::try_from(i).ok().filter(|i| self.inv.get(*i).is_some_and(Option::is_some)) }
    pub fn case_ou_refus(&self, i: i64) -> Result<usize, String> { self.case(i).ok_or_else(rien_ici) }
    fn cases_libres(&self, r: &Regles) -> impl Iterator<Item = usize> { self.inv.iter().take(r.places_du_sac()).enumerate().filter(|(_, o)| o.is_none()).map(|(i, _)| i) }
    pub fn places_libres(&self, r: &Regles) -> usize { self.cases_libres(r).count() }
    /// Une case libre pour cet objet : la sienne dans la sacoche d'abord.
    fn case_pour(&self, r: &Regles, id: &str) -> Option<usize> {
        SACOCHE.iter().position(|x| *x == id).map(|k| k + r.places_du_sac()).filter(|i| matches!(self.inv.get(*i), Some(None))).or_else(|| self.cases_libres(r).next())
    }
    /// Reste-t-il de la place pour au moins un de ces objets ?
    pub fn a_une_place(&self, r: &Regles, id: &str) -> bool { self.case_pour(r, id).is_some() || self.inv.iter().flatten().any(|o| o.id == id && o.q < r.pile(id)) }
    pub fn combien(&self, id: &str) -> i64 { self.inv.iter().flatten().filter(|o| o.id == id).map(|o| o.q).sum() }
    /// La case de cet exemplaire précis.
    pub fn case_du_numero(&self, uid: i64) -> Option<usize> { self.inv.iter().position(|o| o.as_ref().is_some_and(|o| o.uid == uid)) }
    pub fn trouver(&self, id: &str) -> Option<usize> { self.inv.iter().position(|o| o.as_ref().is_some_and(|o| o.id == id)) }
    fn uid_suivant(&mut self) -> i64 { self.uid += 1; self.uid - 1 }

    /// Met dans le sac tout ce qui tient : sur les piles, puis dans les cases libres. Le reste est toujours dans « o ».
    pub fn ajouter(&mut self, r: &Regles, o: &mut Objet, journal: &mut Journal) {
        let (pile, avant) = (r.pile(&o.id).max(1), o.q);
        if pile > 1 { for p in self.inv.iter_mut().flatten() { if p.id == o.id { o.verser(p, pile) } } }
        while o.q > 0 && let Some(i) = self.case_pour(r, &o.id) {
            let mis = Objet { q: o.q.min(pile), uid: self.uid_suivant(), ..o.clone() };
            o.q -= mis.q;
            if pile <= 1 { journal.objet(r, "+", &mis, mis.q) }
            self.inv[i] = Some(mis);
        }
        if pile > 1 && avant > o.q { journal.objet(r, "+", o, avant - o.q) }
    }

    /// Déplacer la case a sur la case b : échange, ou regroupe deux piles.
    pub fn deplacer(&mut self, r: &Regles, a: i64, b: i64) -> Refus {
        let (Some(a), Some(b)) = (self.case(a), usize::try_from(b).ok().filter(|b| *b < self.inv.len())) else { return Ok(()) };
        if a == b { return Ok(()) }
        let mut x = self.inv[a].take().expect("case pleine");
        let va = accepte(r, b, &x.id);
        if !va || self.inv[b].as_ref().is_some_and(|y| y.id != x.id && !accepte(r, a, &y.id)) {
            let place = SACOCHE.get(if va { a } else { b } - r.places_du_sac()).copied().unwrap_or("");
            self.inv[a] = Some(x);
            return Err(m("jeu.cette_case_de_la_sacoche_est", &[t(&r.objet(place)["label"])]));
        }
        let pile = r.pile(&x.id);
        match &mut self.inv[b] {
            Some(y) if y.id == x.id && pile > 1 && y.q < pile && y.plus == x.plus => { x.verser(y, pile); if x.q > 0 { self.inv[a] = Some(x) } }
            y => self.inv[a] = y.replace(x),
        }
        Ok(())
    }

    /// Une pile en deux : n objets vont dans une case libre.
    pub fn separer(&mut self, r: &Regles, i: i64, n: i64) -> Refus {
        let Some(i) = self.case(i) else { return Ok(()) };
        let q = self.inv[i].as_ref().map_or(0, |o| o.q);
        if n < 1 || n >= q { return Err(m("jeu.choisis_un_nombre_entre_1_et", &[&(q - 1).to_string()])) }
        let Some(k) = self.cases_libres(r).next() else { return Err(m("jeu.il_faut_une_case_libre_dans_mon", &[])) };
        let uid = self.uid_suivant();
        let o = self.inv[i].as_mut().expect("case pleine");
        o.q -= n;
        self.inv[k] = Some(Objet { q: n, uid, ..o.clone() });
        Ok(())
    }

    fn a_deux_mains(r: &Regles, id: &str) -> bool { r.section("armes")[t(&r.objet(id)["arme"])]["deux_mains"] == true }

    /// S'équiper de l'objet i. « voulue » : l'emplacement visé, ou rien. L'ancien objet prend sa place dans le sac.
    pub fn equiper(&mut self, r: &Regles, i: i64, voulue: &str) -> Refus {
        let i = self.case_ou_refus(i)?;
        let id = self.inv[i].as_ref().map_or("", |o| &o.id);
        let d = r.objet(id);
        let mut place = match (t(&d["type"]), t(&d["slot"])) {
            ("arme", _) => "arme",
            (_, "anneau") if self.eq.contains_key("anneau1") && !self.eq.contains_key("anneau2") => "anneau2",
            (_, "anneau") => "anneau1",
            (_, s) => s,
        };
        if !voulue.is_empty() && voulue != place {
            place = match voulue { "anneau1" | "anneau2" if d["slot"] == "anneau" => voulue, _ => return Err(m("jeu.ca_ne_va_pas_a_cet_endroit", &[])) };
        }
        if place.is_empty() || !r.section("emplacements").as_array().is_some_and(|l| l.iter().any(|e| e == place)) { return Err(m("jeu.ca_ne_s_equipe_pas", &[])) }
        let niveau = n(&d["niveau"], 1.0) as i64;
        if self.niveau < niveau { return Err(m("jeu.il_faut_etre_niveau_pour", &[&niveau.to_string()])) }
        if place == "secondaire" && self.eq.get("arme").is_some_and(|a| Self::a_deux_mains(r, &a.id)) { return Err(m("jeu.mon_arme_se_tient_a_deux_mains", &[])) }
        if place == "arme" && Self::a_deux_mains(r, id) && self.eq.contains_key("secondaire") {
            if self.places_libres(r) < 1 { return Err(sac_plein()) }
            self.desequiper(r, "secondaire", -1)?;
        }
        if let Some(o) = self.inv[i].take() { self.inv[i] = self.eq.insert(place.into(), o) }
        Ok(())
    }

    /// Enlever une pièce, dans la case « vers » du sac si elle est donnée ; case occupée : on échange, si c'est possible.
    pub fn desequiper(&mut self, r: &Regles, place: &str, vers: i64) -> Refus {
        let Some(id) = self.eq.get(place).map(|o| o.id.clone()) else { return Err(m("jeu.rien_n_est_equipe_ici", &[])) };
        let case = match usize::try_from(vers).ok().filter(|v| *v < self.inv.len()) {
            Some(v) if !accepte(r, v, &id) => return Err(m("jeu.cette_case_est_reservee_a_la", &[])),
            Some(v) if self.inv[v].is_some() => return self.equiper(r, vers, place),
            Some(v) => v,
            None => self.case_pour(r, &id).ok_or_else(sac_plein)?,
        };
        self.inv[case] = self.eq.shift_remove(place);
        Ok(())
    }

    // -------------------------------------------------------- le coffre

    pub fn pages(r: &Regles) -> i64 { r.nombre("inventaire", "pages", 1.0) as i64 }
    /// La première page est « stock », les suivantes sont dans « stock_pages ».
    pub fn page(&mut self, r: &Regles, p: i64) -> &mut Cases {
        let derniere = (Self::pages(r) - 1).max(0) as usize;
        let p = (p.max(0) as usize).min(derniere);
        if p == 0 { return &mut self.stock }
        let l = self.stock_pages.get_or_insert_default();
        if l.len() < derniere { l.resize(derniere, vec![]) }
        &mut l[p - 1]
    }
    pub fn tailles_du_coffre(&self, r: &Regles) -> Vec<i64> {
        let suite = self.stock_pages.as_deref().unwrap_or(&[]);
        (0..Self::pages(r) as usize).map(|p| if p == 0 { self.stock.len() } else { suite.get(p - 1).map_or(0, Vec::len) } as i64).collect()
    }

    /// Du sac au coffre. Page pleine : ce qui ne tient pas reste dans le sac.
    pub fn ranger(&mut self, r: &Regles, i: i64, p: i64) -> Refus {
        let i = self.case_ou_refus(i)?;
        let Some(o) = self.inv[i].take_if(|o| !est_objet_de_quete(r, &o.id)) else { return Err(m("jeu.objet_de_quete", &[])) };
        self.inv[i] = mettre_au_coffre(r, self.page(r, p), o);
        if self.inv[i].is_some() { Err(coffre_plein()) } else { Ok(()) }
    }

    /// Du coffre au sac.
    pub fn reprendre(&mut self, r: &Regles, i: i64, p: i64) -> Refus {
        let Some(i) = occupee(self.page(r, p), i) else { return Err(m("jeu.il_n_y_a_rien_a_cet_2", &[])) };
        let o = self.page(r, p).remove(i).expect("case pleine");
        match self.reprendre_un_objet(r, o, false) { None => Ok(()), reste => { self.page(r, p).insert(i, reste); Err(sac_plein()) } }
    }
    /// Un objet entier vient dans le sac ; sans place, il est rendu. « numero » : il change de propriétaire, donc de numéro.
    pub fn reprendre_un_objet(&mut self, r: &Regles, mut o: Objet, numero: bool) -> Option<Objet> {
        let pile = r.pile(&o.id);
        if pile > 1 && let Some(x) = self.inv.iter_mut().flatten().find(|x| x.id == o.id && x.plus == o.plus && x.q + o.q <= pile) { o.verser(x, pile); return None }
        let Some(k) = self.case_pour(r, &o.id) else { return Some(o) };
        if numero { o.uid = self.uid_suivant() }
        self.inv[k] = Some(o);
        None
    }

    pub fn deplacer_au_coffre(&mut self, r: &Regles, a: i64, b: i64, p: i64) {
        deplacer_dans_une_page(r, self.page(r, p), a, b)
    }

    /// D'une page du coffre à une autre.
    pub fn changer_de_page(&mut self, r: &Regles, a: i64, p: i64, vers: i64) -> Refus {
        if p.min(vers) < 0 || p.max(vers) >= Self::pages(r) || p == vers { return Ok(()) }
        let Some(a) = occupee(self.page(r, p), a) else { return Ok(()) };
        let o = self.page(r, p).remove(a).expect("case pleine");
        match mettre_au_coffre(r, self.page(r, vers), o) {
            None => Ok(()),
            reste => { self.page(r, p).insert(a, reste); Err(coffre_plein()) }
        }
    }
}

pub fn coffre_plein() -> String { m("jeu.le_coffre_est_plein", &[]) }
pub fn occupee(l: &Cases, i: i64) -> Option<usize> { usize::try_from(i).ok().filter(|i| l.get(*i).is_some_and(Option::is_some)) }

/// Dans une page : échange, ou regroupe deux piles.
pub fn deplacer_dans_une_page(r: &Regles, page: &mut Cases, a: i64, b: i64) {
    let (Some(a), Some(b)) = (occupee(page, a), occupee(page, b)) else { return };
    if a == b { return }
    let Ok([Some(x), Some(y)]) = page.get_disjoint_mut([a, b]) else { return };
    let pile = r.pile(&x.id);
    if x.id != y.id || pile <= 1 || y.q >= pile || x.plus != y.plus { return page.swap(a, b) }
    x.verser(y, pile);
    if x.q <= 0 { page.remove(a); }
}

/// Sur les piles du même objet, puis à la suite. Renvoie ce qui ne tient pas.
pub fn mettre_au_coffre(r: &Regles, page: &mut Cases, mut o: Objet) -> Option<Objet> {
    let pile = r.pile(&o.id);
    if pile > 1 { for p in page.iter_mut().flatten() { if p.id == o.id && p.plus == o.plus { o.verser(p, pile) } } }
    if o.q <= 0 { return None }
    if page.len() >= r.nombre("inventaire", "stockage", 60.0) as usize { return Some(o) }
    page.push(Some(o));
    None
}
