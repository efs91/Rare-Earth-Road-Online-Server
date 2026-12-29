//! Ce que valent un coup, une défense et un effet, pour un joueur comme pour un monstre (RpgWorld : stats_of, _hit_do, _apply_status...).
use crate::{catalogue::{Catalogue, Progression, Variante}, chemin::Point, monde::DT, perso, vue::{Effet, Id}};
use commun::langue::m;
use serde::Deserialize;

/// Un nombre entre 0 et 1 ; les essais rejouent ceux de Godot.
pub type Hasard<'a> = &'a mut dyn FnMut() -> f64;

/// Un coup lancé de plus loin n'arrive pas.
pub const COUP_MAX: f32 = 900.0;
pub const TEMPS_ACTION: f64 = 0.45;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Element { Feu, Glace, Foudre, Terre }
impl Element {
    /// L'élément d'un arbre de compétences.
    pub fn lire(t: &str) -> Option<Self> { Some(match t { "feu" => Self::Feu, "glace" => Self::Glace, "foudre" => Self::Foudre, "terre" => Self::Terre, _ => return None }) }
}

/// Un effet : bonus, malus ou état anormal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quoi { Phys, Mag, DefPhys, DefMag, Critique, Esquive, Vitesse, Regen, Impregnation, Poison, Gel, Etourdi, Brulure, Choc, Resiste }
/// Ce qu'une pilule soigne, dans l'ordre où elle le dit.
pub const MAUVAIS: [Quoi; 6] = [Quoi::Gel, Quoi::Etourdi, Quoi::Brulure, Quoi::Choc, Quoi::Vitesse, Quoi::Poison];
/// Ceux que les jeux dessinent.
const VISIBLES: [Quoi; 6] = [Quoi::Gel, Quoi::Brulure, Quoi::Choc, Quoi::Etourdi, Quoi::Poison, Quoi::Vitesse];

impl Quoi {
    pub fn lire(t: &str) -> Option<Self> {
        [Self::Phys, Self::Mag, Self::DefPhys, Self::DefMag, Self::Critique, Self::Esquive, Self::Vitesse, Self::Regen, Self::Impregnation, Self::Poison, Self::Gel, Self::Etourdi, Self::Brulure, Self::Choc, Self::Resiste].into_iter().find(|q| q.nom() == t)
    }
    pub fn nom(self) -> &'static str {
        match self {
            Self::Phys => "phys", Self::Mag => "mag", Self::DefPhys => "def_phys", Self::DefMag => "def_mag", Self::Critique => "critique", Self::Esquive => "esquive", Self::Vitesse => "vitesse",
            Self::Regen => "regen", Self::Impregnation => "impregnation", Self::Poison => "poison", Self::Gel => "gel", Self::Etourdi => "etourdi", Self::Brulure => "brulure", Self::Choc => "choc", Self::Resiste => "resiste",
        }
    }
    pub fn etiquette(self) -> String {
        let code = match self {
            Self::Phys => "force", Self::Mag => "sagesse", Self::DefPhys => "protection", Self::DefMag => "protection_magique", Self::Regen => "regeneration", Self::Critique => "coups_critiques",
            Self::Etourdi => "etourdissement", Self::Esquive | Self::Resiste => return self.nom().into(), autre => autre.nom(),
        };
        m(&format!("jeu.effet_{code}"), &[])
    }
}

#[derive(Clone, Debug)]
pub struct Etat {
    pub quoi: Quoi, pub valeur: f64, pub fin: f64,
    /// Qui l'a donné, et son niveau : une pilule trop faible ne le soigne pas.
    pub de: Id, pub niveau: i64,
    pub element: Option<Element>,
    /// Pour l'icône d'un bonus : la compétence, et le joueur qui me l'a donné (vide : moi).
    pub don: Option<(usize, String)>,
}
impl Etat {
    pub fn new(quoi: Quoi, valeur: f64, fin: f64) -> Self { Self { quoi, valeur, fin, de: 0, niveau: 0, element: None, don: None } }
    pub fn mauvais(&self) -> bool { MAUVAIS.contains(&self.quoi) && (self.quoi != Quoi::Vitesse || self.valeur < 0.0) }
}

/// Un effet de chaque sorte au plus.
#[derive(Clone, Debug, Default)]
pub struct Etats(pub Vec<Etat>);
impl Etats {
    pub fn get(&self, q: Quoi) -> Option<&Etat> { self.0.iter().find(|e| e.quoi == q) }
    pub fn a(&self, q: Quoi) -> bool { self.get(q).is_some() }
    pub fn poser(&mut self, e: Etat) { match self.0.iter_mut().find(|x| x.quoi == e.quoi) { Some(x) => *x = e, None => self.0.push(e) } }
    pub fn retirer(&mut self, q: Quoi) { self.0.retain(|e| e.quoi != q) }
    /// Gelé ou étourdi : ne bouge plus, ne frappe plus.
    pub fn fige(&self) -> bool { self.a(Quoi::Gel) || self.a(Quoi::Etourdi) }
    pub fn ralenti(&self) -> f64 { self.get(Quoi::Vitesse).map_or(0.0, |e| e.valeur) }
    /// Ce que les jeux dessinent, avec l'heure de fin.
    pub fn visibles(&self) -> impl Iterator<Item = &Etat> { VISIBLES.iter().filter_map(|q| self.get(*q)).filter(|e| e.mauvais()) }
    pub fn drapeaux(&self) -> i32 {
        self.visibles().map(|e| match e.quoi { Quoi::Gel => 32, Quoi::Brulure => 64, Quoi::Choc => 128, Quoi::Etourdi => 256, Quoi::Vitesse => 512, _ => 0 }).sum()
    }
}

/// Les caractéristiques qui servent dans un coup.
#[derive(Clone, Copy, Debug, Default)]
pub struct Valeurs {
    pub phys: f64, pub mag: f64, pub int: f64, pub def_phys: f64, pub def_mag: f64, pub abs_phys: f64, pub abs_mag: f64, pub portee: f64, pub cadence: f64,
    pub taux: f64, pub parade: f64, pub critique: f64, pub esquive: f64, pub blocage: f64, pub crit_parade: f64,
    pub feu: f64, pub glace: f64, pub foudre: f64, pub terre: f64, pub poison: f64,
}
impl From<&perso::Stats> for Valeurs {
    fn from(s: &perso::Stats) -> Self {
        let v = |k: &str| s.v.get(k).copied().unwrap_or(0.0);
        Self { phys: v("phys"), mag: v("mag"), int: v("int"), def_phys: v("def_phys"), def_mag: v("def_mag"), abs_phys: v("abs_phys"), abs_mag: v("abs_mag"), portee: v("portee"), cadence: v("cadence"),
            taux: v("taux_attaque"), parade: v("parade"), critique: v("critique"), esquive: v("esquive"), blocage: v("blocage"), crit_parade: v("crit_parade"),
            feu: v("res_feu"), glace: v("res_glace"), foudre: v("res_foudre"), terre: v("res_terre"), poison: v("res_poison") }
    }
}
impl Valeurs {
    pub fn avec(mut self, c: &Catalogue, l: &Etats) -> Self {
        for e in &l.0 {
            let x = 1.0 + e.valeur;
            match e.quoi {
                Quoi::Phys => self.phys *= x, Quoi::Mag => self.mag *= x, Quoi::DefPhys => self.def_phys *= x, Quoi::DefMag => self.def_mag *= x, Quoi::Critique => self.critique *= x, Quoi::Esquive => self.esquive *= x,
                Quoi::Choc => {
                    let d = &c.etats.foudre;
                    (self.esquive, self.def_phys, self.def_mag) = (self.esquive * (1.0 + d.esquive), self.def_phys * (1.0 + d.defense), self.def_mag * (1.0 + d.defense));
                }
                _ => {}
            }
        }
        self
    }
    /// Ce qui passe malgré la résistance à cet élément (1 : tout).
    fn passe(&self, e: Element) -> f64 { 1.0 - match e { Element::Feu => self.feu, Element::Glace => self.glace, Element::Foudre => self.foudre, Element::Terre => self.terre } / 100.0 }
}

/// Un coup, tel qu'il part vers sa cible.
#[derive(Clone, Debug, Default)]
pub struct Attaque {
    pub de: Id, pub pos: Point, pub niveau: i64, pub joueur: bool,
    /// Un coup de duel : amical.
    pub duel: bool,
    pub phys: f64, pub mag: f64,
    /// Ralentissement et élément d'un sort.
    pub lent: f64, pub element: Option<Element>,
    pub taux: f64, pub critique: f64,
    /// Un chasseur frappe plus fort les voleurs et les bandits.
    pub en_plus: f64,
    /// L'arme est imprégnée : dégâts magiques en plus, et son élément.
    pub impregne: Option<(Element, f64)>,
    /// Un monstre peut donner l'état de son élément.
    pub etat_x: Option<(Element, f64)>,
    /// Bonus de la compétence « Œil d'aigle » dans ses coups critiques.
    pub oeil: f64,
    pub fleche: bool,
    /// Donné au moment où le geste touche : l'écran n'attend rien.
    pub cale: bool,
    /// C'est son programme qui l'a voulu.
    pub prog: bool,
}

#[derive(Debug, PartialEq)]
pub enum Issue {
    /// « de_justesse » : sans la compétence « Pas du chasseur », il aurait été touché.
    Esquive { de_justesse: bool },
    Bloque,
    Touche { degats: f64, critique: bool, oeil: bool },
}

impl Catalogue {
    /// Ce qui reste des dégâts d'un joueur sur un monstre de bien plus haut niveau que lui.
    pub fn ecart_degats(&self, niveau: i64, monstre: i64) -> f64 {
        let s = &self.stats;
        let trop = (monstre - niveau) as f64 - s.ecart_degats_libre;
        if trop <= 0.0 { 1.0 } else { (1.0 - s.ecart_degats * trop).clamp(s.ecart_degats_min, 1.0) }
    }
}

/// « pas » : bonus de « Pas du chasseur » dans l'esquive de la cible. « monstre » : niveau de la cible, si c'est un monstre.
pub fn toucher(c: &Catalogue, a: &Attaque, d: &Valeurs, pas: f64, monstre: Option<i64>, h: Hasard) -> Issue {
    let s = &c.stats;
    let part = (d.parade / a.taux.max(1.0)).powi(2);
    let (chance, tirage) = ((d.esquive * part).clamp(0.0, s.esquive_max), h());
    if tirage < chance { return Issue::Esquive { de_justesse: pas > 0.0 && tirage >= chance - pas * part } }
    if h() < d.blocage { return Issue::Bloque }
    let tenue = s.defense_a + a.niveau as f64 * s.defense_b;
    let passe = |def: f64, abs: f64| (1.0 - def / (def + tenue)) * (1.0 - abs / 100.0);
    let mag = a.mag + a.impregne.filter(|_| a.phys > 0.0).map_or(0.0, |(_, x)| x);
    let mut degats = (a.phys * passe(d.def_phys, d.abs_phys) + mag * passe(d.def_mag, d.abs_mag)) * (0.9 + 0.2 * h());
    if a.joueur && let Some(n) = monstre { degats *= c.ecart_degats(a.niveau, n) }
    degats *= 1.0 + a.en_plus;
    let (chance, tirage) = (a.critique * (1.0 - d.crit_parade / 100.0), h());
    let critique = tirage < chance;
    if critique { degats *= s.critique_x }
    Issue::Touche { degats: degats.round().max(1.0), critique, oeil: critique && a.oeil > 0.0 && tirage >= chance - a.oeil * (1.0 - d.crit_parade / 100.0) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Action { #[default] Attaque = 0, Sort = 1, Ramasser = 2, Soin = 3 }

/// Ce qui arrivera pendant un geste (version 3D).
#[derive(Clone, Debug)]
pub enum Suite {
    Coup { cible: Id, phys: f64, mag: f64, lent: f64, element: Option<Element> },
    /// Le sort part : on voit son effet, et l'on sait où il tombe.
    Depart(Box<Depart>),
    Zone(Box<Depart>),
    Affaiblir(Box<Depart>),
}
#[derive(Clone, Debug)]
pub struct Depart {
    pub s: usize, pub rang: i64, pub cible: Id, pub phys: f64, pub mag: f64, pub lent: f64, pub element: Option<Element>,
    pub origine: Point, pub vers: Point, pub vol: f64, pub liens: Vec<Point>,
}
#[derive(Clone, Debug)]
pub struct Prevu { pub part: f64, pub arrive: f64, pub quoi: Suite, pub prog: bool }

/// Ce qu'un joueur et un monstre ont en commun. Les heures sont celles du monde.
#[derive(Clone, Debug, Default)]
pub struct Combattant {
    pub id: Id, pub niveau: i64, pub pos: Point, pub direction: Point, pub face: f64,
    pub vie: f64, pub vie_max: f64, pub mort: bool, pub etats: Etats,
    pub bouge_a: f64, pub combat_a: f64, pub touche_a: f64, pub chute_a: f64,
    pub action: Action, pub action_a: f64,
    /// Secondes avant de pouvoir frapper de nouveau.
    pub attente: f64,
    /// Heure où son geste le laisse libre, et les coups de ce geste.
    pub occupe: f64, pub prevus: Vec<Prevu>,
    /// Le coup ou le sort en cours vient de son programme.
    pub prog: bool,
}

impl Combattant {
    pub fn new(id: Id, niveau: i64, pos: Point) -> Self {
        const JAMAIS: f64 = -100.0;
        Self { id, niveau, pos, direction: Point::new(1.0, 0.0), face: 1.0, bouge_a: JAMAIS, combat_a: JAMAIS, touche_a: JAMAIS, chute_a: JAMAIS, action_a: JAMAIS, ..Default::default() }
    }

    pub fn regarder(&mut self, vers: Point) {
        let d = self.pos.vers(vers);
        let long = d.long();
        if long * long < 0.001 { return }
        self.direction = Point::new(d.x / long, d.y / long);
        if self.direction.x.abs() > 0.2 { self.face = self.direction.x.signum() as f64 }
    }

    pub fn agir(&mut self, action: Action, vers: Point, temps: f64) {
        (self.action, self.action_a) = (action, temps);
        self.regarder(vers);
    }

    /// Un coup qui part dans « depart » secondes et arrive « vol » plus tard ; le geste le retient jusqu'au départ.
    pub fn prevoir(&mut self, temps: f64, depart: f64, vol: f64, quoi: Suite) {
        self.prevus.push(Prevu { part: temps + depart, arrive: temps + depart + vol, quoi, prog: self.prog });
        self.occupe = self.occupe.max(temps + depart + 0.15);
        self.attente = self.attente.max(depart + vol + 0.1);
    }

    /// Figé, son geste s'arrête avec lui et reprend après ; ce qui vole déjà arrivera.
    pub fn retenir_le_geste(&mut self, temps: f64) {
        if self.prevus.is_empty() || !self.etats.fige() { return }
        for p in self.prevus.iter_mut().filter(|p| p.part > temps) { (p.part, p.arrive) = (p.part + DT, p.arrive + DT) }
        if self.occupe > temps { self.occupe += DT }
    }

    /// Le prochain coup qui arrive maintenant.
    pub fn arrivee(&mut self, temps: f64) -> Option<Prevu> {
        self.prevus.iter().position(|p| temps >= p.arrive - DT * 0.5).map(|i| self.prevus.remove(i))
    }

    /// Les effets terminés, retirés.
    pub fn finis(&mut self, temps: f64) -> Vec<Etat> { self.etats.0.extract_if(.., |e| temps >= e.fin).collect() }

    /// Une fois par seconde, ce que le poison et la brûlure prennent : lequel, combien, à cause de qui.
    pub fn pertes(&self, pas: u64, poison: impl Fn(&Etat) -> f64) -> Vec<(Quoi, f64, Id)> {
        if !pas.is_multiple_of(10) { return vec![] }
        self.etats.0.iter().filter_map(|e| Some((e.quoi, match e.quoi { Quoi::Poison => (self.vie_max * e.valeur * poison(e)).round(), Quoi::Brulure => e.valeur, _ => return None }.max(1.0), e.de))).collect()
    }

    pub fn tomber(&mut self, temps: f64) {
        (self.mort, self.chute_a, self.vie, self.occupe) = (true, temps, 0.0, 0.0);
        self.prevus.clear();
        self.etats.0.clear();
    }

    /// Bit 1 : mort, 2 : bouge, 4 : agit, 16 : se bat ; puis ses états.
    pub fn drapeaux(&self, temps: f64) -> i32 {
        self.mort as i32 | ((temps - self.bouge_a < DT * 1.5) as i32) << 1 | ((temps - self.action_a < TEMPS_ACTION) as i32) << 2 | ((temps - self.combat_a < 3.0) as i32) << 4 | self.etats.drapeaux()
    }

    /// L'état que peut donner un coup de cet élément (« x » : chance multipliée ; moins de 1 pour une arme imprégnée ou un monstre).
    /// Rend l'effet à montrer, et l'état s'il a pris. « variante » : None pour un joueur.
    #[allow(clippy::too_many_arguments)]
    pub fn subir_etat(&mut self, c: &Catalogue, a: &Attaque, e: Element, degats: f64, x: f64, d: &Valeurs, variante: Option<Variante>, temps: f64, h: Hasard) -> Option<(Effet, Option<Quoi>)> {
        if self.mort { return None }
        let (r, passe) = (c.etats.de(e), d.passe(e));
        let etat = |quoi, valeur, duree| Etat { quoi, valeur, fin: temps + duree, de: a.de, niveau: a.niveau, element: Some(e), don: None };
        if e == Element::Glace && (x < 1.0 || !a.joueur) {
            // Une arme imprégnée de glace ralentit toujours ; les sorts de glace le font déjà.
            let lent = passe * if variante.is_some() { r.ralenti } else { r.ralenti_joueur };
            if self.etats.get(Quoi::Vitesse).is_none_or(|v| v.valeur > -lent) { self.etats.poser(etat(Quoi::Vitesse, -lent, r.ralenti_duree)) }
        }
        let (chance, tirage) = (r.chance * x, h());
        let montre = |t: String, genre| Effet::new(self.pos.plus(Point::new(0.0, -34.0), 1.0), t, genre);
        if tirage >= chance * passe { return (tirage < chance).then(|| (montre(m("jeu.resiste", &[]), "miss"), None)) }
        let effet = montre(r.label.clone(), "skill");
        match r.etat {
            Quoi::Gel | Quoi::Etourdi => {
                if variante.is_some_and(|v| c.etats.immunises.contains(&v)) || self.etats.a(Quoi::Resiste) || self.etats.fige() { return None }
                self.etats.poser(etat(r.etat, 1.0, r.duree));
                self.etats.poser(Etat::new(Quoi::Resiste, 0.0, temps + r.duree + c.etats.resistance));
            }
            Quoi::Brulure => self.etats.poser(etat(r.etat, (degats * r.part).round().max(1.0), r.duree)),
            autre => self.etats.poser(etat(autre, 1.0, r.duree)),
        }
        Some((effet, Some(r.etat)))
    }

    /// Ce qu'un sort ajoute après son coup, même esquivé : un ralentissement. Un petit n'en efface pas un plus fort.
    pub fn ralentir(&mut self, a: &Attaque, d: &Valeurs, temps: f64) {
        if a.lent <= 0.0 || self.mort { return }
        let lent = a.lent * if a.element == Some(Element::Glace) { d.passe(Element::Glace) } else { 1.0 };
        let lent = self.etats.get(Quoi::Vitesse).map_or(lent, |v| lent.max(-v.valeur));
        self.etats.poser(Etat::new(Quoi::Vitesse, -lent, temps + 4.0));
    }
}

/// Le mot ou le nombre qui monte au-dessus de la cible.
pub fn effet_du_coup(a: &Attaque, cible: Id, pos: Point, issue: &Issue, joueur: bool) -> Effet {
    let (texte, genre) = match issue {
        Issue::Esquive { .. } => (m("jeu.esquive", &[]), "miss"),
        Issue::Bloque => (m("jeu.bloque", &[]), "miss"),
        Issue::Touche { degats, critique: true, .. } => (format!("{degats} !"), "crit"),
        Issue::Touche { degats, .. } => (degats.to_string(), if joueur { "hurt" } else { "hit" }),
    };
    let mut e = Effet::new(pos, texte, genre);
    (e.fleche, e.cale, e.qui) = (a.fleche, a.cale, a.cale.then_some((a.de, cible)));
    e
}

// ------------------------------------------------------------ l'expérience

impl Progression {
    pub fn xp_monstre(&self, niveau: i64) -> f64 { (self.xp_mob_base * (niveau.max(1) as f64).powf(self.xp_mob_exp)).round() }

    /// Ce que vaut l'XP d'un monstre pour ce niveau : moins s'il est trop faible, plus s'il est plus fort.
    pub fn ecart_xp(&self, niveau: i64, monstre: i64) -> f64 {
        let ecart = (niveau - monstre) as f64;
        let x = if ecart > self.ecart_libre { (1.0 - self.ecart_malus * (ecart - self.ecart_libre)).clamp(0.1, 1.0) } else if ecart < -self.ecart_libre { self.fort_x } else { 1.0 };
        let trop = -ecart - self.fort_seuil;
        x * if trop <= 0.0 { 1.0 } else { (1.0 - self.fort_malus * trop).clamp(0.05, 1.0) }
    }

    /// Une maîtrise en retard sur le niveau : moins d'XP, plus de SP. [XP ×, SP ×]
    pub fn retard(&self, niveau: i64, maitrise: i64) -> (f64, f64) {
        let g = ((niveau - maitrise.max(1)).max(0) as f64).min(self.sp_ecart_max.trunc());
        ((1.0 - self.sp_ecart_xp * g).max(0.0), 1.0 + self.sp_ecart_sp * g)
    }

    pub fn puissance_du_rang(&self, rang: i64) -> f64 { 1.0 + self.rang_puissance * (rang - 1).max(0) as f64 }
    pub fn effet_du_rang(&self, rang: i64) -> f64 { 1.0 + self.rang_effet * (rang - 1).max(0) as f64 }
}
