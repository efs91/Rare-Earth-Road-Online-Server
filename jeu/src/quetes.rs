//! Les quêtes (rpg_quetes.gd). Une quête a soit un seul objectif, soit des étapes à faire dans l'ordre.
//! Ce qui dure est dans la fiche du personnage (EtatQuete). Ce qui ne dure pas (choses au sol, compagnons, monstres) est dans le joueur (Cours) et se refabrique tout seul.
use crate::{catalogue::{Variante, entier}, chemin::{Case, Point, TUILE, case_de, case_libre, centre}, combat::Combattant, joueur::Joueur, marche::{Marche, Marcheur}, monde::{Contexte, DT, Scene, Sortie, VersJoueur},
    monstres::{Monstre, VersMonstre}, objets::{Des, Godot, Refus, VraisDes}, perso::{Objet, Perso}, regles::{Regles, t}, sol::{Tombe, a_cote}, vue::{Effet, Id, Ligne, dixieme}};
use commun::{carte::Carte, dico, langue::m, liste, variant::V};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{collections::{HashSet, VecDeque}, f32::consts::TAU, sync::OnceLock};

/// Un passage toutes les 5 images du monde.
const PASSAGE: u64 = 5;
/// Distance à laquelle les choses d'une quête apparaissent, et à laquelle un compagnon s'arrête et attend (pixels).
const VU: f32 = 1500.0;
/// On a quitté l'endroit qu'on défendait.
const ABANDON: f32 = 1000.0;
/// Pour les jeux : ce PNJ accompagne un joueur.
const COMPAGNON: i32 = 1024;
/// Les choses de quête ne sont vues que par leur joueur : leurs numéros commencent ici, loin de ceux du monde.
pub const CHOSES: Id = 1_000_000_000;

// ------------------------------------------------------------ les règles

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sorte { Parler, Tuer, Objet, Sol, Choix, Porter, Vagues, Lieu, Escorte, Vendre, Bandits, Voler, Alchimie, Apprendre, TuerProgramme, CompetenceProgramme, PotionProgramme }

#[derive(Deserialize)]
pub struct Choix { #[serde(default)] pub reponse: String, #[serde(default)] pub faux: bool }

fn une() -> i64 { 1 }
fn trois() -> usize { 3 }

#[derive(Deserialize)]
pub struct Etape {
    pub k: Sorte,
    #[serde(default)] pub texte: String,
    pub reponse: Option<String>,
    #[serde(default = "une", deserialize_with = "entier")] pub n: i64,
    /// À qui parler ou porter, l'objet à trouver, l'endroit. Vide : l'étape n'en a pas.
    #[serde(default)] pub pnj: String,
    #[serde(default)] pub objet: String,
    #[serde(default)] pub lieu: String,
    #[serde(default)] pub ville: String,
    #[serde(default)] pub monstre: String,
    pub variante: Option<Variante>,
    #[serde(default)] pub marchandise: String,
    /// Ce que la personne donne à la fin de l'étape.
    #[serde(default)] pub donne: Vec<(String, i64)>,
    /// Qui donne l'objet à porter ; « chercher » : il faut d'abord aller le prendre.
    #[serde(default)] pub de: String,
    #[serde(default)] pub chercher: bool,
    /// Temps limité, en minutes.
    pub min: Option<f64>,
    /// En cases.
    pub rayon: Option<f64>,
    #[serde(default)] pub choix: Vec<Choix>,
    #[serde(default)] pub ordre: bool,
    #[serde(default)] pub groupe: Vec<String>,
    pub nom: Option<String>,
    #[serde(default)] pub noms: bool,
    #[serde(default)] pub depart: String,
    #[serde(default)] pub vers: String,
    /// Monstres de chaque vague.
    #[serde(default = "trois")] pub nombre: usize,
    pub niveau: Option<i64>,
    #[serde(skip)] points: OnceLock<Vec<Point>>,
}

#[derive(Default, Deserialize)]
pub struct Recompense { #[serde(default)] pub xp: i64, #[serde(default, rename = "or")] pub or: i64, #[serde(default)] pub objets: Vec<(String, i64)> }

#[derive(Deserialize)]
pub struct Quete {
    pub label: String,
    pub pnj: String,
    /// Celui qui reçoit la quête finie, si ce n'est pas celui qui l'a donnée.
    rend: Option<String>,
    #[serde(default = "une")] pub niveau: i64,
    pub apres: Option<String>,
    #[serde(default)] pub texte: String,
    #[serde(default)] pub fin: String,
    #[serde(default)] pub recompense: Recompense,
    pub objectif: Option<Etape>,
    #[serde(default)] pub etapes: Vec<Etape>,
    /// Pendant cette quête, on peut aller au repaire sans être voleur.
    #[serde(default)] pub repaire: bool,
}

impl Quete {
    pub fn receveur(&self) -> &str { self.rend.as_ref().unwrap_or(&self.pnj) }
    /// Ce qu'il faut faire maintenant ; None : tout est fait.
    pub fn etape(&self, st: &EtatQuete) -> Option<&Etape> { if self.etapes.is_empty() { self.objectif.as_ref() } else { self.etapes.get(st.e.unwrap_or(0) as usize) } }
    /// Tous les endroits et les gens dont elle parle.
    pub fn endroits(&self) -> impl Iterator<Item = &str> {
        let l = self.objectif.iter().chain(&self.etapes).flat_map(|o| [&o.pnj, &o.lieu, &o.ville, &o.de, &o.depart, &o.vers]).filter(|x| !x.is_empty()).map(String::as_str);
        [self.pnj.as_str(), self.receveur()].into_iter().chain(l)
    }
    /// Il n'y a plus qu'à la valider.
    pub fn prete(&self, p: &Perso, st: &EtatQuete) -> bool {
        st.etat == Avancee::EnCours && match self.etape(st) {
            None => true,
            Some(_) if !self.etapes.is_empty() => false,
            Some(o) if o.k == Sorte::Objet => p.combien(&o.objet) >= o.n,
            Some(o) => st.n.unwrap_or(0) >= o.n,
        }
    }
}

/// La place de n choses autour d'un lieu : accessibles à pied, écartées les unes des autres, toujours les mêmes.
pub fn points_au_sol(c: &Carte, r: &Regles, id: &str, etape: i64, o: &Etape) -> Vec<Point> {
    let (cle, besoin) = (format!("{id}|{etape}"), o.n as usize);
    let Some(milieu) = r.place(&o.lieu).and_then(|p| case_libre(c, case_de(c, p), false)) else { return vec![] };
    let (rayon, loin) = (o.rayon.unwrap_or(14.0), |a: Case, b: Case| (((a.0 - b.0).pow(2) + (a.1 - b.1).pow(2)) as f32).sqrt() as f64);
    let (mut cases, mut vus, mut file) = (vec![], HashSet::from([milieu]), VecDeque::from([milieu]));
    while let Some(q) = file.pop_front() {
        cases.push(q);
        for (x, y) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let p = (q.0 + x, q.1 + y);
            if !vus.contains(&p) && loin(p, milieu) <= rayon && c.passable(p.0, p.1, false) { vus.insert(p); file.push_back(p) }
        }
    }
    // Les mêmes tirages que Godot : la graine vient du nom de l'étape.
    let mut des = Godot::new(cle.chars().fold(5381u32, |h, x| h.wrapping_mul(33).wrapping_add(x as u32)) as u64);
    let (mut pris, mut ecart): (Vec<Case>, f64) = (vec![], rayon * 0.75);
    while pris.len() < besoin {
        for _ in 0..80 {
            let q = cases[des.entre(0, cases.len() as i64 - 1) as usize];
            if q == milieu && cases.len() > besoin || pris.iter().any(|p| loin(*p, q) < ecart) { continue }
            pris.push(q);
            if pris.len() >= besoin { break }
        }
        if ecart <= 0.0 { break }
        ecart = if ecart > 1.0 { ecart - 1.0 } else { 0.0 };
    }
    pris.resize(besoin, milieu);   // un endroit minuscule : plusieurs choses sur la même case
    pris.into_iter().map(centre).collect()
}

// ------------------------------------------------------------ ce qui dure

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Avancee { #[default] EnCours, Finie }

/// Où en est une quête. Une valeur absente n'est pas écrite.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EtatQuete {
    pub etat: Avancee,
    /// Le compteur de l'étape.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "peut_etre")] pub n: Option<i64>,
    /// L'étape.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "peut_etre")] pub e: Option<i64>,
    /// Les choses déjà ramassées.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub faits: Option<Vec<f64>>,
    /// Secondes qui restent.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub reste: Option<f64>,
    /// Il a pris l'objet à porter.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub pris: Option<bool>,
    /// Là où ses compagnons l'attendent.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub pos: Option<Vec<f64>>,
    #[serde(flatten)] pub autres: Map<String, Value>,
}
fn peut_etre<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> { entier(d).map(Some) }

impl EtatQuete {
    pub fn neuve() -> Self { Self { n: Some(0), ..Default::default() } }
    pub fn finie() -> Self { Self { etat: Avancee::Finie, ..Default::default() } }
    fn compteur(&self) -> i64 { self.n.unwrap_or(0) }
    fn faite(&self, i: i64) -> bool { self.faits.iter().flatten().any(|x| *x as i64 == i) }
    fn ou(&self) -> Option<Point> { self.pos.as_deref().and_then(|p| Some(Point::new(*p.first()? as f32, *p.get(1)? as f32))) }
    /// Pour l'écran : sans ce qui change à chaque instant (c'est dans « suivi »).
    pub fn vue(&self) -> V { V::from(&serde_json::to_value(Self { reste: None, pos: None, ..self.clone() }).unwrap_or_default()) }
}

// ------------------------------------------------------------ ce qui ne dure pas

pub struct Chose { pub id: Id, pub i: i64, pub qui: String, pub pos: Point }

/// Quelqu'un qui marche derrière son guide.
pub struct Compagnon { pub moi: Combattant, marche: Marche, qui: String, nom: String, rang: usize, bulle: f64 }
impl Compagnon {
    fn ligne(&self, temps: f64) -> Ligne {
        let (c, bulle) = (&self.moi, if temps < self.bulle { m("jeu.quete_on_y_va", &[]) } else { String::new() });
        let v: Vec<V> = vec![c.id.into(), "npc".into(), self.qui.as_str().into(), dixieme(c.pos.x as f64), dixieme(c.pos.y as f64), 1.0.into(), 1.0.into(), 1.into(), (COMPAGNON | if temps - c.bouge_a < DT * 1.5 { 2 } else { 0 }).into(), c.face.into(),
            bulle.into(), self.nom.as_str().into(), "#ffffff".into(), "normal".into(), 0.into()];
        Ligne { id: c.id, v, corps: None }
    }
}

/// Une quête en cours dans le monde.
#[derive(Default)]
pub struct Cours {
    pub q: usize,
    pub choses: Vec<Chose>,
    pub monstres: Vec<Id>,
    pub amis: Vec<Compagnon>,
    /// Où j'étais au dernier passage, et le chemin à faire avant la prochaine attaque.
    ou: Option<Point>,
    route: Option<f64>,
    apres: f64,
    /// Une vague est en route.
    pub lancee: bool,
}

/// Un objet qui ne quitte pas son sac : ceux des quêtes, et le parchemin de refonte offert (« lie »).
pub fn est_objet_de_quete(r: &Regles, id: &str) -> bool { let d = r.objet(id); d["type"] == "quete" || d["lie"] == true }
/// Le repaire n'est marqué nulle part : c'est au joueur de le trouver.
fn cache(r: &Regles, id: &str) -> bool { let d = &r.section("pnj")[id]; d["cache"] == true || d["repaire"] == true }
fn bandit_de_niveau(niveau: i64) -> String { format!("bandit_{}", ((niveau as f64 / 5.0).round() as i64).clamp(1, 20)) }
/// Un arrondi comme celui de Godot, pour la fiche.
fn rond(x: f32) -> f64 { x.round() as f64 }

impl Joueur {
    // -------------------------------------------------------- lire

    /// Les quêtes en cours, par leur numéro dans les règles, dans l'ordre de la fiche.
    pub fn quetes_en_cours(&self, r: &Regles) -> Vec<usize> {
        self.perso.quetes.iter().filter(|(_, s)| s.etat == Avancee::EnCours).filter_map(|(k, _)| r.quetes.get_index_of(k)).collect()
    }
    fn etat(&mut self, r: &Regles, q: usize) -> &mut EtatQuete { self.perso.quetes.entry(r.quetes.get_index(q).expect("quête").0.clone()).or_default() }
    /// Son étape en cours, et le compteur.
    pub fn etape<'a>(&self, r: &'a Regles, q: usize) -> Option<(&'a Etape, i64)> {
        let (id, d) = r.quetes.get_index(q)?;
        let st = self.perso.quetes.get(id).filter(|s| s.etat == Avancee::EnCours)?;
        Some((d.etape(st)?, st.compteur()))
    }
    /// Pour les vagues : à quelle étape en est-il ?
    pub fn numero_d_etape(&self, r: &Regles, q: usize) -> Option<i64> { self.perso.quetes.get(r.quetes.get_index(q)?.0).filter(|s| s.etat == Avancee::EnCours).map(|s| s.e.unwrap_or(0)) }
    fn cours(&mut self, q: usize) -> &mut Cours {
        let i = self.cours.iter().position(|c| c.q == q).unwrap_or_else(|| { self.cours.push(Cours { q, ..Default::default() }); self.cours.len() - 1 });
        &mut self.cours[i]
    }
    pub fn defend(&self, q: usize) -> bool { self.cours.iter().any(|c| c.q == q && c.lancee) }

    /// Ce que ses quêtes lui ont posé par terre : le numéro, l'objet et l'endroit.
    pub fn choses_au_sol(&self) -> impl Iterator<Item = (Id, &str, Point)> { self.cours.iter().flat_map(|c| &c.choses).map(|x| (x.id, x.qui.as_str(), x.pos)) }
    pub fn quetes_proposees<'a>(&self, r: &'a Regles) -> impl Iterator<Item = (&'a String, &'a Quete)> {
        let p = &self.perso;
        r.quetes.iter().filter(move |(id, d)| p.niveau >= d.niveau && !p.quetes.contains_key(*id) && d.apres.as_ref().is_none_or(|a| a.is_empty() || p.quetes.get(a).is_some_and(|s| s.etat == Avancee::Finie)))
    }
    pub fn quetes_pretes<'a>(&self, r: &'a Regles) -> impl Iterator<Item = (&'a String, &'a Quete)> {
        self.perso.quetes.iter().filter_map(move |(id, st)| r.quetes.get_key_value(id).filter(|(_, d)| d.prete(&self.perso, st)))
    }

    /// Pour chaque quête en cours : où elle en est, et l'endroit où aller.
    pub fn suivi(&self, r: &Regles) -> V {
        let l = self.quetes_en_cours(r).into_iter().map(|q| {
            let (id, d) = r.quetes.get_index(q).expect("quête");
            let st = &self.perso.quetes[id];
            let o = d.etape(st);
            let sur = o.map_or(1, |o| o.n);
            let n = match o { Some(o) if o.k == Sorte::Objet => self.perso.combien(&o.objet), _ => st.compteur() }.min(sur);
            let mut row = vec![("n".into(), n.into()), ("sur".into(), sur.into())];
            let ou = match o {
                _ if d.prete(&self.perso, st) => Some(d.receveur()).filter(|x| !cache(r, x)).and_then(|x| r.place(x)),
                None => None,
                Some(o) if cache(r, &o.pnj) => None,
                Some(o) if o.k == Sorte::Porter && st.pris != Some(true) => r.place(&o.de),
                Some(o) if o.k == Sorte::Escorte => {
                    let suit = self.cours.iter().any(|c| c.q == q && !c.amis.is_empty());
                    row.push(("suit".into(), suit.into()));
                    if suit { r.place(&o.vers) } else { st.ou().or_else(|| r.place(&o.depart)) }
                }
                Some(o) => [&o.pnj, &o.lieu, &o.ville].into_iter().find_map(|x| r.place(x)),
            };
            if let Some(x) = st.reste { row.push(("reste".into(), (x.ceil() as i64).into())) }
            if let Some(p) = ou { row.extend([("x".into(), rond(p.x).into()), ("y".into(), rond(p.y).into())]) }
            (id.into(), V::Dico(row))
        });
        V::Dico(l.collect())
    }

    /// Les choses de ses quêtes, que lui seul voit : [numéro, objet, x, y, nom].
    pub fn choses(&self, r: &Regles) -> V { self.cours.iter().flat_map(|c| &c.choses).map(|x| liste![x.id, &x.qui, x.pos.x as f64, x.pos.y as f64, r.label(&x.qui)]).collect::<Vec<_>>().into() }
    pub fn chose(&self, id: Id) -> Option<&Chose> { self.cours.iter().flat_map(|c| &c.choses).find(|x| x.id == id) }
    pub fn compagnon(&mut self, id: Id) -> Option<&mut Compagnon> { self.cours.iter_mut().flat_map(|c| &mut c.amis).find(|a| a.moi.id == id) }
    /// Les lignes de ses compagnons, que tout le monde voit.
    pub fn compagnons(&self, temps: f64) -> impl Iterator<Item = (Point, Ligne)> { self.cours.iter().flat_map(|c| &c.amis).map(move |a| (a.moi.pos, a.ligne(temps))) }

    // -------------------------------------------------------- avancer

    fn raconter(&mut self, r: &Regles, q: usize, mot: &str, temps: f64) {
        if !mot.is_empty() { self.evenement(dico! { "k" => "quete", "q" => r.quetes.get_index(q).expect("quête").0, "txt" => mot }, temps) }
    }
    /// Le compteur monte, et l'histoire se raconte.
    pub fn avancer_et_raconter(&mut self, cx: &Contexte, q: usize, par: i64, sortie: &mut Sortie) {
        let mot = self.avancer_la_quete(cx, q, par, sortie);
        self.raconter(&cx.s.regles, q, &mot, cx.temps);
    }

    /// Le compteur de l'étape monte. Renvoie la réplique si l'étape est finie.
    fn avancer_la_quete(&mut self, cx: &Contexte, q: usize, par: i64, sortie: &mut Sortie) -> String {
        let r = &cx.s.regles;
        let Some((o, n)) = self.etape(r, q).filter(|(o, n)| *n < o.n) else { return String::new() };
        self.etat(r, q).n = Some((n + par).min(o.n));
        (self.change, self.a_sauver) = (true, true);
        if n + par < o.n { return String::new() }
        if !r.quetes[q].etapes.is_empty() { return self.etape_finie(cx, q, o, sortie) }
        self.annoncer(r, q, &o.texte, "", cx.temps);
        self.annoncer_prete(r, q, cx.temps);
        String::new()
    }

    /// Ce qui vient d'être fait s'affiche en grand à l'écran, avec un son. « suite » : l'étape suivante, ou rien.
    fn annoncer(&mut self, r: &Regles, q: usize, fait: &str, suite: &str, temps: f64) {
        self.evenement(dico! { "k" => "etape", "q" => r.quetes.get_index(q).expect("quête").0, "fait" => fait, "suite" => suite }, temps)
    }
    fn annoncer_prete(&mut self, r: &Regles, q: usize, temps: f64) {
        let d = &r.quetes[q];
        self.dire(&m("jeu.quete_terminee_va_voir", &[&d.label, r.label(d.receveur())]), "ok", temps);
        self.signaler("ev_quest", None)
    }

    fn etape_finie(&mut self, cx: &Contexte, q: usize, o: &Etape, sortie: &mut Sortie) -> String {
        let (r, temps) = (&cx.s.regles, cx.temps);
        self.ranger(cx, q, sortie);
        if o.k == Sorte::Porter { self.reprendre_l_objet(r, &o.objet) }
        let st = self.etat(r, q);
        *st = EtatQuete { e: Some(st.e.unwrap_or(0) + 1), n: Some(0), autres: std::mem::take(&mut st.autres), ..Default::default() };
        for (id, combien) in &o.donne { self.gagner_un_objet(cx, Objet::simple(id, *combien), sortie) }
        let (d, st) = (&r.quetes[q], self.etat(r, q).clone());
        match d.etape(&st) {
            None => { self.annoncer(r, q, &o.texte, "", temps); self.annoncer_prete(r, q, temps) }
            Some(suite) => {
                self.annoncer(r, q, &o.texte, &suite.texte, temps);
                self.commencer(r, q, temps);
                self.dire(&m("jeu.quete_etape", &[&d.label, &suite.texte]), "ok", temps);
            }
        }
        o.reponse.clone().unwrap_or_default()
    }

    /// Dans son sac ; ce qui ne tient pas tombe à ses pieds, réservé pour lui.
    fn gagner_un_objet(&mut self, cx: &Contexte, mut o: Objet, sortie: &mut Sortie) {
        self.recevoir_un_objet(&cx.s.regles, &mut o);
        if o.q > 0 { sortie.chutes.push(Tombe { pos: a_cote(&cx.s.carte, self.moi.pos, &mut VraisDes), objet: o, pour: self.perso.id.clone() }) }
    }

    /// Prépare l'étape en cours : le temps limité, l'objet à porter.
    fn commencer(&mut self, r: &Regles, q: usize, temps: f64) {
        let Some((o, _)) = self.etape(r, q) else { return };
        let pris = o.k != Sorte::Porter || !o.chercher;
        if o.k == Sorte::Porter {
            self.etat(r, q).pris = Some(pris);
            if pris { self.donner(r, &o.objet, Some(temps)) }
        }
        if pris && let Some(x) = o.min { self.etat(r, q).reste = Some(x * 60.0) }
    }

    /// L'objet à porter, s'il ne l'a pas déjà. Sac plein : on le lui dit, et on réessaie plus tard.
    fn donner(&mut self, r: &Regles, id: &str, dire: Option<f64>) {
        if self.perso.combien(id) > 0 { return }
        let mut o = Objet::simple(id, 1);
        self.recevoir_un_objet(r, &mut o);
        if o.q > 0 && let Some(temps) = dire { self.dire(&m("jeu.quete_sac_plein", &[r.label(id)]), "warn", temps) }
    }
    fn reprendre_l_objet(&mut self, r: &Regles, id: &str) { let n = self.perso.combien(id); self.prendre_les_moindres(r, id, n) }

    /// Prend n objets dans le sac, les moins précieux d'abord : une épée sans amélioration avant l'épée +5.
    fn prendre_les_moindres(&mut self, r: &Regles, id: &str, mut combien: i64) {
        let mut l: Vec<(i64, usize, i64)> = self.perso.inv.iter().enumerate().filter_map(|(i, o)| o.as_ref().filter(|o| o.id == id).map(|o| (o.plus * 10 + o.rar, i, o.q))).collect();
        l.sort_by_key(|x| x.0);
        for (_, i, q) in l {
            if combien <= 0 { return }
            let part = combien.min(q);
            self.prendre(r, i, part);
            combien -= part;
        }
    }

    // -------------------------------------------------------- ce qu'il fait

    pub fn accepter_une_quete(&mut self, cx: &Scene, id: &str) -> Refus {
        let (r, temps) = (&cx.s.regles, cx.temps);
        let Some((_, d)) = self.quetes_proposees(r).find(|(k, _)| *k == id) else { return Err(m("jeu.cette_quete_n_est_pas", &[])) };
        self.a_cote_de(cx, &d.pnj)?;
        self.perso.quetes.insert(id.into(), EtatQuete::neuve());
        self.commencer(r, r.quetes.get_index_of(id).expect("quête"), temps);
        self.dire(&m("jeu.nouvelle_quete", &[&d.label, &d.texte]), "ok", temps);
        (self.change, self.a_sauver) = (true, true);
        Ok(())
    }

    pub fn a_cote_de(&self, cx: &Scene, qui: &str) -> Refus {
        if cx.pnjs.a_cote(&cx.s.carte, self.moi.pos, |p| p.qui == qui).is_some() { Ok(()) } else { Err(m("jeu.quete_a_cote_de", &[cx.s.regles.label(qui)])) }
    }

    pub fn valider_une_quete(&mut self, cx: &Scene, id: &str, sortie: &mut Sortie) -> Refus {
        let (r, temps) = (&cx.s.regles, cx.temps);
        let Some((_, d)) = self.quetes_pretes(r).find(|(k, _)| *k == id) else { return Err(m("jeu.cette_quete_n_est_pas_encore", &[])) };
        self.a_cote_de(cx, d.receveur())?;
        let q = r.quetes.get_index_of(id).expect("quête");
        if let Some(o) = d.objectif.as_ref().filter(|o| o.k == Sorte::Objet) { self.prendre_les_moindres(r, &o.objet, o.n) }
        self.ranger(cx, q, sortie);
        self.perso.quetes.insert(id.into(), EtatQuete::finie());
        let gain = &d.recompense;
        self.payer(gain.or, "quete");
        for (id, combien) in &gain.objets {
            let mut o = Objet::simple(id, *combien);
            o.pimper(r, &mut VraisDes);
            if r.objet(id).get("durabilite").is_some() { o.dur = Some(o.solidite_max(r)) }
            self.gagner_un_objet(cx, o, sortie);
        }
        let sp = self.perso.sp_pour(r, gain.xp as f64) * r.nombre("progression", "sp_quete", 2.0);
        self.dire(&m("jeu.recompense_xp_sp_or", &[&gain.xp.to_string(), &(sp.round() as i64).to_string(), &gain.or.to_string()]), "ok", temps);
        self.gagner(r, gain.xp, sp, temps, sortie);
        self.evenement(dico! { "k" => "etape", "q" => id, "gain" => liste![gain.xp, gain.or] }, temps);
        self.raconter(r, q, &d.fin, temps);
        (self.change, self.a_sauver, self.urgent) = (true, true, true);
        Ok(())
    }

    /// Une quête finie ne s'abandonne pas : elle ne se refait pas.
    pub fn abandonner_une_quete(&mut self, cx: &Contexte, id: &str, sortie: &mut Sortie) {
        let r = &cx.s.regles;
        let Some(q) = r.quetes.get_index_of(id) else { return };
        if self.numero_d_etape(r, q).is_none() { return }
        let o = self.etape(r, q);
        self.ranger(cx, q, sortie);
        if let Some((o, _)) = o && o.k == Sorte::Porter { self.reprendre_l_objet(r, &o.objet) }
        self.perso.quetes.shift_remove(id);
        (self.change, self.a_sauver) = (true, true);
    }

    /// Réponse à une question ou à une énigme. c : le numéro choisi, ou la liste des numéros dans l'ordre.
    pub fn choisir(&mut self, cx: &Contexte, id: &str, c: &V, sortie: &mut Sortie) -> Refus {
        let (r, temps) = (&cx.s.regles, cx.temps);
        let non = || Err(m("jeu.cette_quete_n_est_pas", &[]));
        let Some(q) = r.quetes.get_index_of(id) else { return non() };
        let Some((o, _)) = self.etape(r, q).filter(|(o, _)| o.k == Sorte::Choix) else { return non() };
        if o.ordre {
            let bien = c.liste().len() == o.choix.len() && c.liste().iter().enumerate().all(|(i, x)| x.ent() == Some(i as i64));
            if bien { self.avancer_et_raconter(cx, q, 1, sortie) } else { self.raconter(r, q, &m("jeu.quete_mauvais_ordre", &[]), temps) }
            return Ok(());
        }
        let Some(choix) = c.ent().and_then(|i| o.choix.get(usize::try_from(i).ok()?)) else { return non() };
        if choix.faux { self.raconter(r, q, &choix.reponse, temps); return Ok(()) }   // mauvaise réponse : on peut réessayer
        let fin = self.avancer_la_quete(cx, q, 1, sortie);
        self.raconter(r, q, if choix.reponse.is_empty() { &fin } else { &choix.reponse }, temps);
        Ok(())
    }

    /// Il parle à un PNJ : une étape par quête et par conversation. Renvoie [[quête, réplique]].
    pub fn parler(&mut self, cx: &Contexte, pnj: &str, sortie: &mut Sortie) -> V {
        let r = &cx.s.regles;
        let mut mots = vec![];
        for q in self.quetes_en_cours(r) {
            let Some((o, _)) = self.etape(r, q) else { continue };
            let (ici, id) = (o.pnj == pnj, r.quetes.get_index(q).expect("quête").0);
            let mot = match o.k {
                Sorte::Parler if ici => self.avancer_la_quete(cx, q, 1, sortie),
                Sorte::Objet if ici && o.reponse.is_some() && self.perso.combien(&o.objet) >= o.n => {
                    self.prendre_les_moindres(r, &o.objet, o.n);
                    self.avancer_la_quete(cx, q, o.n, sortie)
                }
                Sorte::Porter if self.perso.quetes[id].pris != Some(true) => {
                    if o.de != pnj { continue }
                    let st = self.etat(r, q);
                    st.pris = Some(true);
                    if let Some(x) = o.min { st.reste = Some(x * 60.0) }
                    self.donner(r, &o.objet, Some(cx.temps));
                    (self.change, self.a_sauver) = (true, true);
                    m("jeu.quete_tiens", &[r.label(&o.objet), r.label(&o.pnj)])
                }
                Sorte::Porter if ici && self.perso.combien(&o.objet) > 0 => self.avancer_la_quete(cx, q, 1, sortie),
                _ => continue,
            };
            if !mot.is_empty() { mots.push(liste![id, mot]) }
        }
        mots.into()
    }

    /// Ce que dit le PNJ dans sa bulle.
    pub fn bulle_du_pnj(&self, r: &Regles, pnj: &str) -> String {
        if let Some((_, d)) = self.quetes_pretes(r).find(|(_, d)| d.receveur() == pnj) { return m("jeu.bravo_tu_as_termine", &[&d.label]) }
        if let Some((_, d)) = self.quetes_proposees(r).find(|(_, d)| d.pnj == pnj) { return m("jeu.j_ai_une_quete_pour_toi", &[&d.label]) }
        if r.section("pnj")[pnj]["quetes"] == true { return m("jeu.reviens_me_voir_plus_tard", &[]) }
        m("jeu.bonjour", &[&self.perso.nom])
    }
    pub fn parler_a_un_compagnon(&mut self, id: Id, temps: f64) { if let Some(a) = self.compagnon(id) { a.bulle = temps + 3.0 } }

    /// Un monstre est battu, par lui ou par son groupe.
    pub fn battu(&mut self, cx: &Contexte, espece: usize, variante: Variante, sortie: &mut Sortie) {
        let r = &cx.s.regles;
        if self.perso.quetes.is_empty() { return }
        let nom = r.c.especes.get_index(espece).expect("espèce").0;
        for q in self.quetes_en_cours(r) {
            let Some((o, _)) = self.etape(r, q) else { continue };
            let oui = match o.k {
                Sorte::Tuer => (o.monstre.is_empty() || o.monstre == *nom) && o.variante.is_none_or(|v| v == variante || (v, variante) == (Variante::Champion, Variante::Geant)),
                Sorte::Bandits => nom.starts_with("bandit_"),
                _ => false,
            };
            if oui { self.avancer_et_raconter(cx, q, 1, sortie) }
        }
    }

    /// Les autres compteurs : alchimie, compétences, programmes.
    pub fn progresser(&mut self, cx: &Contexte, quoi: Sorte, sortie: &mut Sortie) {
        for q in self.quetes_en_cours(&cx.s.regles) { if self.etape(&cx.s.regles, q).is_some_and(|(o, _)| o.k == quoi) { self.avancer_et_raconter(cx, q, 1, sortie) } }
    }

    /// Une chose de quête ramassée, allumée, plantée... à l'endroit prévu.
    pub fn ramasser_une_chose(&mut self, cx: &Contexte, id: Id, sortie: &mut Sortie) {
        let r = &cx.s.regles;
        let Some((q, i)) = self.cours.iter().find_map(|c| c.choses.iter().find(|x| x.id == id).map(|x| (c.q, x.i))) else { return self.dire(&m("jeu.l_objet_n_est_plus_la", &[]), "warn", cx.temps) };
        self.cours(q).choses.retain(|x| x.id != id);
        self.change = true;
        let Some((o, _)) = self.etape(r, q).filter(|(o, _)| o.k == Sorte::Sol) else { return };
        let faits = self.etat(r, q).faits.get_or_insert_default();
        faits.push(i as f64);
        let texte = m("jeu.quete_compte", &[r.label(&o.objet), &faits.len().to_string(), &o.n.to_string()]);
        sortie.effets.push(Effet::new(self.moi.pos.plus(Point::new(0.0, -24.0), 1.0), texte, "item"));
        self.avancer_et_raconter(cx, q, 1, sortie);
    }

    // -------------------------------------------------------- ce qui se passe tout seul

    /// Enlève du monde ce qui appartient à cette quête.
    fn ranger(&mut self, cx: &Contexte, q: usize, sortie: &mut Sortie) { if let Some(i) = self.cours.iter().position(|c| c.q == q) { let c = self.cours.swap_remove(i); self.jeter_le_cours(cx.numeros, c, sortie) } }
    fn jeter_le_cours(&mut self, numeros: &crate::monde::Numeros, c: Cours, sortie: &mut Sortie) {
        self.change |= !c.choses.is_empty();
        for a in c.amis { numeros.rendre(a.moi.id) }
        sortie.retraits.extend(c.monstres);
    }
    /// Il quitte le monde.
    pub fn tout_ranger(&mut self, numeros: &crate::monde::Numeros, sortie: &mut Sortie) { for c in std::mem::take(&mut self.cours) { self.jeter_le_cours(numeros, c, sortie) } }

    pub fn passage_des_quetes(&mut self, cx: &Scene, sortie: &mut Sortie) {
        if !(cx.pas + self.moi.id as u64).is_multiple_of(PASSAGE) || self.perso.quetes.is_empty() { return }
        let r = &cx.s.regles;
        for q in self.quetes_en_cours(r) {
            self.suivi_a_refaire = true;
            let Some((o, n)) = self.etape(r, q) else { continue };
            if let Some(reste) = &mut self.etat(r, q).reste {
                *reste -= PASSAGE as f64 * DT;
                if *reste <= 0.0 { self.trop_tard(cx, q, o, sortie); continue }
            }
            match o.k {
                Sorte::Sol => self.montrer_les_choses(cx, q, o, sortie),
                Sorte::Lieu if !self.moi.mort && r.place(&o.lieu).is_some_and(|p| self.moi.pos.loin(p) as f64 <= o.rayon.unwrap_or(5.0) * TUILE as f64) => self.avancer_et_raconter(cx, q, 1, sortie),
                Sorte::Porter if self.perso.quetes[q_id(r, q)].pris == Some(true) => self.donner(r, &o.objet, None),   // sac plein au départ : dès qu'il y a une place
                Sorte::Tuer if !o.lieu.is_empty() => self.gardiens(cx, q, o, n, sortie),
                Sorte::Bandits | Sorte::Voler => self.embuscade(cx, q, o, n, sortie),
                Sorte::Escorte => self.escorte(cx, q, o, sortie),
                Sorte::Vagues => self.defendre(cx, q, o, n, sortie),
                _ => {}
            }
        }
    }

    fn trop_tard(&mut self, cx: &Contexte, q: usize, o: &Etape, sortie: &mut Sortie) {
        let (r, temps) = (&cx.s.regles, cx.temps);
        self.ranger(cx, q, sortie);
        let st = self.etat(r, q);
        (st.n, st.faits, st.pos, st.reste) = (Some(0), None, None, o.min.map(|x| x * 60.0));
        let mut mot = m("jeu.quete_trop_tard", &[&r.quetes[q].label]);
        if o.k == Sorte::Porter && !o.de.is_empty() {
            (st.pris, st.reste) = (Some(false), None);
            self.reprendre_l_objet(r, &o.objet);
            mot = m("jeu.quete_trop_tard_retourne", &[r.label(&o.objet), r.label(&o.de)]);
        }
        (self.change, self.a_sauver) = (true, true);
        self.dire(&mot, "bad", temps);
        self.raconter(r, q, &mot, temps);
    }

    /// Les choses à trouver : toujours aux mêmes endroits, et pour lui seul.
    fn montrer_les_choses(&mut self, cx: &Contexte, q: usize, o: &Etape, sortie: &mut Sortie) {
        let r = &cx.s.regles;
        if r.place(&o.lieu).is_none_or(|p| self.moi.pos.loin(p) > VU) { return self.ranger(cx, q, sortie) }
        let id = q_id(r, q);
        let st = &self.perso.quetes[id];
        let points = o.points.get_or_init(|| points_au_sol(&cx.s.carte, r, id, st.e.unwrap_or(0), o));
        let la = self.cours.iter().find(|c| c.q == q).map_or(&[][..], |c| &c.choses);
        let manque: Vec<i64> = (0..points.len() as i64).filter(|i| !st.faite(*i) && !la.iter().any(|x| x.i == *i)).collect();
        for i in manque {
            self.numero_de_chose += 1;
            let chose = Chose { id: CHOSES + self.numero_de_chose, i, qui: o.objet.clone(), pos: points[i as usize] };
            self.cours(q).choses.push(chose);
            self.change = true;
        }
    }

    /// Ses monstres encore debout, pour cette quête.
    fn vivants<'a>(&mut self, cx: &Scene<'a>, q: usize) -> Vec<&'a Monstre> {
        let l = &mut self.cours(q).monstres;
        l.retain(|id| cx.monstres.get(*id).is_some_and(|x| !x.moi.mort));
        l.iter().filter_map(|id| cx.monstres.get(*id)).collect()
    }

    /// Un monstre de quête : il ne réapparaît pas, et s'en va avec la quête. Il naît entre a et b pixels de cet endroit.
    #[allow(clippy::too_many_arguments)]
    fn faire_venir(&mut self, cx: &Contexte, q: usize, espece: &str, ici: Point, (a, b): (f64, f64), variante: Variante, cible: Id, maison: Option<Point>, sortie: &mut Sortie) -> bool {
        let (c, r) = (&cx.s.carte, &cx.s.regles);
        let Some(espece) = r.c.especes.get_index_of(espece) else { return false };
        let mut p = ici;
        for _ in 0..12 {
            let angle = VraisDes.part() as f32 * TAU;
            p = ici.plus(Point::new(angle.cos(), angle.sin()), VraisDes.reel(a, b) as f32);
            let (x, y) = case_de(c, p);
            if c.passable(x, y, true) { break }
        }
        let Some(p) = case_libre(c, case_de(c, p), true).map(centre) else { return false };
        let id = cx.numeros.suivant();
        sortie.naissances.push(Monstre::de_quete(&r.c, espece, variante, id, p, maison.unwrap_or(p), cible));
        self.cours(q).monstres.push(id);
        true
    }

    /// Ceux qui gardent un endroit apparaissent quand on approche.
    fn gardiens(&mut self, cx: &Scene, q: usize, o: &Etape, n: i64, sortie: &mut Sortie) {
        let la = self.vivants(cx, q).len() as i64;
        let Some(lieu) = cx.s.regles.place(&o.lieu) else { return };
        if self.moi.mort || self.moi.pos.loin(lieu) > VU * 0.6 || cx.temps < self.cours(q).apres { return }
        self.cours(q).apres = cx.temps + 8.0;   // tué par quelqu'un d'autre : un nouveau arrive
        for _ in 0..o.n - n - la { self.faire_venir(cx, q, &o.monstre, lieu, (90.0, 260.0), o.variante.unwrap_or(Variante::Normal), 0, None, sortie); }
    }

    /// Le chemin fait depuis le dernier passage ; vrai : c'est le moment d'attaquer.
    fn sur_la_route(&mut self, q: usize, avant: Point, (a, b): (f64, f64)) -> bool {
        let fait = avant.loin(self.moi.pos).min(300.0) as f64;
        let c = self.cours(q);
        let reste = c.route.unwrap_or_else(|| VraisDes.reel(a, b)) - fait;
        c.route = (reste > 0.0).then_some(reste);
        reste <= 0.0
    }
    fn d_ou(&mut self, q: usize) -> Point { let ici = self.moi.pos; self.cours(q).ou.replace(ici).unwrap_or(ici) }
    pub fn en_ville(&self, c: &Carte) -> bool { let (x, y) = case_de(c, self.moi.pos); c.en_ville(x, y) }

    /// Sur la route, des bandits attaquent celui qui les cherche.
    fn embuscade(&mut self, cx: &Scene, q: usize, o: &Etape, n: i64, sortie: &mut Sortie) {
        let (avant, moi) = (self.d_ou(q), self.moi.pos);
        // Semés : ils abandonnent.
        let (loin, la): (Vec<_>, Vec<_>) = self.vivants(cx, q).into_iter().partition(|x| x.moi.pos.loin(moi) > VU);
        sortie.retraits.extend(loin.iter().map(|x| x.moi.id));
        self.cours(q).monstres.retain(|id| !loin.iter().any(|x| x.moi.id == *id));
        // Un convoi à voler ne passe que devant un voleur.
        let vol = o.k == Sorte::Voler;
        if self.moi.mort || self.en_ville(&cx.s.carte) || !la.is_empty() || vol && self.metier() != Some(crate::catalogue::Metier::Voleur) || !self.sur_la_route(q, avant, (700.0, 1500.0)) { return }
        let (espece, id) = (bandit_de_niveau(o.niveau.unwrap_or(self.perso.niveau)), self.moi.id);
        let venus = (0..(o.n - n).min(3)).filter(|_| self.faire_venir(cx, q, &espece, moi, (240.0, 340.0), Variante::Normal, id, None, sortie)).count();
        if vol { let n = sortie.naissances.len(); for x in &mut sortie.naissances[n - venus..] { x.garder_un_convoi(&self.perso.id) } }
        if venus > 0 { self.dire(&m(if vol { "jeu.quete_convoi" } else { "jeu.quete_bandits" }, &[]), "bad", cx.temps) }
    }

    /// Accompagner quelqu'un : il suit, il attend si je m'éloigne, et l'étape est finie quand tout le monde est arrivé.
    fn escorte(&mut self, cx: &Scene, q: usize, o: &Etape, sortie: &mut Sortie) {
        let (r, c, temps, moi) = (&cx.s.regles, &cx.s.carte, cx.temps, self.moi.pos);
        let nom = o.nom.clone().unwrap_or_else(|| r.label(o.groupe.first().map_or("", String::as_str)).into());
        if self.cours(q).amis.is_empty() {
            let Some(ici) = self.etat(r, q).ou().or_else(|| r.place(&o.depart)) else { return };
            if self.moi.mort || moi.loin(ici) > VU * 0.5 { return }
            for (rang, qui) in o.groupe.iter().enumerate() {
                let (sin, cos) = (rang as f32 * 1.9).sin_cos();
                let p = case_libre(c, case_de(c, ici.plus(Point::new(-sin, cos), 42.0)), false).map_or(ici, centre);
                let nom = if o.groupe.len() > 1 && o.noms { r.label(qui).into() } else { nom.clone() };
                let ami = Compagnon { moi: Combattant::new(cx.numeros.suivant(), 1, p), marche: Marche::default(), qui: qui.clone(), nom, rang, bulle: 0.0 };
                self.cours(q).amis.push(ami);
            }
            self.dire(&m("jeu.quete_suit", &[&nom]), "ok", temps);
        }
        let Some(chef) = self.cours(q).amis.first().map(|a| a.moi.pos) else { return };
        self.etat(r, q).pos = Some(vec![rond(chef.x), rond(chef.y)]);
        if chef.loin(moi) > VU {
            self.ranger(cx, q, sortie);
            return self.dire(&m("jeu.quete_attend", &[&nom]), "warn", temps);
        }
        let arrive = match cx.villes.iter().find(|v| v.id == o.vers) { Some(v) => v.contient(moi) && v.contient(chef), None => r.place(&o.vers).is_some_and(|p| chef.loin(p) <= 9.0 * TUILE) };
        if arrive && !self.moi.mort && chef.loin(moi) < 700.0 { return self.avancer_et_raconter(cx, q, 1, sortie) }
        // La route n'est pas sûre.
        let (seul, avant) = (self.vivants(cx, q).is_empty(), self.d_ou(q));
        if self.moi.mort || self.en_ville(c) || !seul || !self.sur_la_route(q, avant, (2500.0, 4000.0)) { return }
        let (espece, id) = (if o.monstre.is_empty() { bandit_de_niveau(r.quetes[q].niveau) } else { o.monstre.clone() }, self.moi.id);
        for _ in 0..2 { self.faire_venir(cx, q, &espece, moi, (240.0, 340.0), Variante::Normal, id, None, sortie); }
        self.dire(&m("jeu.quete_attaque", &[&nom]), "bad", temps);
    }

    /// Ses compagnons marchent derrière lui, à chaque pas.
    pub fn promener_les_compagnons(&mut self, cx: &Contexte) {
        if self.cours.is_empty() { return }
        let (moi, mort, vitesse) = (self.moi.pos, self.moi.mort, self.vitesse(&cx.s.regles));
        for a in self.cours.iter_mut().flat_map(|c| &mut c.amis) {
            let (d, ecart) = (a.moi.pos.loin(moi), 62.0 + a.rang as f32 * 30.0);
            if mort || d <= ecart + 14.0 || d > VU { a.marche.pause(); continue }
            let vitesse = vitesse * if d < ecart + 90.0 { 1.0 } else { 1.25 };
            a.marche.avancer(cx, &mut a.moi, vitesse.max(60.0), moi, ecart, Marcheur::Joueur);
        }
    }

    /// Défendre un endroit : les vagues commencent quand il arrive. Partir ou tomber K.O. fait tout recommencer.
    fn defendre(&mut self, cx: &Scene, q: usize, o: &Etape, n: i64, sortie: &mut Sortie) {
        let (r, temps, id) = (&cx.s.regles, cx.temps, self.moi.id);
        let (Some(lieu), lancee) = (r.place(&o.lieu), self.defend(q)) else { return };
        let (d, la) = (self.moi.pos.loin(lieu), self.vivants(cx, q));
        if self.moi.mort || d > ABANDON {
            if lancee || n > 0 {
                self.ranger(cx, q, sortie);
                self.etat(r, q).n = Some(0);
                (self.change, self.a_sauver) = (true, true);
                self.dire(&m("jeu.quete_defense_perdue", &[r.label_du_lieu(&o.lieu)]), "bad", temps);
            }
            return;
        }
        if !lancee {
            // C'est le monde qui décide : un ami de son groupe la défend peut-être déjà.
            if d <= 420.0 && la.is_empty() && temps >= self.cours(q).apres { sortie.vagues.push((id, q)) }
            return;
        }
        if !la.is_empty() { return sortie.vers_monstres.extend(la.iter().filter(|x| x.cible == 0).map(|x| (x.moi.id, VersMonstre::Vise(id)))) }
        let c = self.cours(q);
        (c.lancee, c.apres) = (false, temps + 4.0);
        let e = self.numero_d_etape(r, q).unwrap_or(0);
        sortie.vers_joueurs.extend(cx.foule.proches(id, crate::monde::PROCHES).filter(|x| x.id != id).map(|x| (x.id, VersJoueur::Vague { q, e })));
        if n + 1 < o.n { self.dire(&m("jeu.quete_vague_finie", &[&(n + 1).to_string(), &o.n.to_string()]), "ok", temps) }
        self.avancer_et_raconter(cx, q, 1, sortie);
    }

    /// La vague suivante part. La dernière a un champion.
    pub fn lancer_la_vague(&mut self, cx: &Contexte, q: usize, sortie: &mut Sortie) {
        let (Some((o, n)), id) = (self.etape(&cx.s.regles, q), self.moi.id) else { return };
        let Some(lieu) = cx.s.regles.place(&o.lieu) else { return };
        self.cours(q).lancee = true;
        for i in 0..o.nombre {
            let taille = if n + 1 == o.n && i == 0 { Variante::Champion } else { Variante::Normal };
            self.faire_venir(cx, q, &o.monstre, lieu, (250.0, 340.0), taille, id, Some(lieu), sortie);
        }
        self.dire(&m("jeu.quete_vague", &[&(n + 1).to_string(), &o.n.to_string()]), "bad", cx.temps);
    }
    /// Un ami vient de finir une vague : elle compte aussi pour lui, s'il en est à la même étape.
    pub fn vague_d_un_ami(&mut self, cx: &Contexte, q: usize, e: i64, sortie: &mut Sortie) { if self.numero_d_etape(&cx.s.regles, q) == Some(e) { self.avancer_et_raconter(cx, q, 1, sortie) } }
}

fn q_id(r: &Regles, q: usize) -> &str { r.quetes.get_index(q).expect("quête").0 }

/// Le nom d'un objet, d'un monstre, d'un PNJ, d'une ville, d'une quête ou d'un lieu (RpgData.label).
impl Regles {
    pub fn label<'a>(&'a self, id: &'a str) -> &'a str {
        ["objets", "monstres", "pnj", "villes", "quetes", "lieux"].iter().find_map(|s| self.section(s).get(id)).map_or(id, |d| d["label"].as_str().unwrap_or(id))
    }
    pub fn label_du_lieu<'a>(&'a self, id: &'a str) -> &'a str { let d = &self.section("lieux")[id]; if d.is_null() { self.label(id) } else { t(&d["label"]) } }
}
