//! Le monde : un seul pour tous les joueurs. Il avance de 10 pas par seconde, et chaque pas se partage entre tous les cœurs.
//! Personne ne change un autre directement : chacun prépare ce qu'il envoie, et celui qui le reçoit fait le calcul.
//! 1. les joueurs, d'après la photo du début du pas ; 2. les monstres : ils reçoivent les coups, puis agissent ;
//! 3. les joueurs reçoivent coups, soins et expérience ; 4. chaque secteur prépare son message ; 5. chaque joueur reçoit les siens.
use crate::{bibliotheque::{Bibliotheque, Reponse}, groupes::{Groupe, a_plusieurs}, echanges::Echange, etals::Etals, guildes::Guildes, quetes::CHOSES, chemin::{Chemins, Point, TUILE, case_de, centre, secteur_de}, combat::{Attaque, Etat, Etats}, catalogue::{Metier, Variante}, commerce::Demande as Marche, joueur::{Decor, Joueur}, monstres::{Appel, Monstre, Monstres, VersMonstre},
    perso::Perso, pnj::Pnjs, registre::{Demande, Garde}, regles::{Regles, n, t}, sol::{Sol, Tombe, est_une_marchandise}, suivi::{Cadeau, EnJeu, Moment}, objets::VraisDes, vue::{Effet, Id, Ligne, Secteur}};
use anyhow::Result;
use bytes::Bytes;
use commun::{carte::Carte, langue::m, noms::Noms, variant::V};
use rand::RngExt;
use rayon::prelude::*;
use std::{collections::{HashMap, HashSet}, ops::Deref, sync::{Arc, Mutex, atomic::{AtomicI64, Ordering}, mpsc::{Receiver, RecvTimeoutError}}, time::{Duration, Instant}};
use tokio::sync::{Notify, mpsc, oneshot};
use tracing::{info, warn};

pub const DT: f64 = 0.1;
/// Pas encore l'heure ? Sans compter les poussières des additions : ce que le jeu affiche comme fini l'est vraiment.
pub fn avant(temps: f64, fin: f64) -> bool { temps < fin - DT / 100.0 }
const SAUVEGARDE: u64 = 200;       // pas : 20 s
const JOURNAL: u64 = 3000;         // pas : 5 min
const MENAGE: u64 = 10;            // pas : 1 s
/// Nombre de pas gardés pour un joueur dont la connexion ralentit ; au-delà, il est déconnecté.
pub const FILE: usize = 100;
const RELEVER: f32 = 120.0;
/// Jusqu'où un groupe partage l'expérience ; avec le partage complet, plus loin, et le butin aussi (pixels).
pub const PROCHES: f32 = 700.0;
pub const PROCHES_FULL: f32 = 1500.0;

/// Ce dont tout le monde se sert sans jamais le changer.
pub struct Socle { pub noms: Noms, pub carte: Carte, pub chemins: Chemins, pub regles: Regles, pub atlas: Vec<u8>, pub joueurs: AtomicI64 }

/// Le chemin vers un joueur connecté.
pub struct Lien { pub numero: u64, pub sortie: mpsc::Sender<Vec<Bytes>>, pub couper: Arc<Notify> }

pub enum Entree { Fait, /** Il n'est pas dans le monde : le lire dans la base. */ ALire }

pub enum Ordre {
    /// perso : None pour reprendre un personnage déjà en jeu sur une autre connexion.
    Entrer { compte: String, id: String, perso: Option<Box<Perso>>, langue: String, lien: Lien, a: oneshot::Sender<(Entree, Option<Lien>)> },
    Sortir(u64),
    Commande(u64, V),
    /// Il lui manque un message : tout lui renvoyer.
    ToutRenvoyer(u64),
    Langue(u64, String),
    EnJeu(String, oneshot::Sender<bool>),
    /// Ce personnage n'existe plus : sa guilde et le marché l'oublient.
    Supprime(String),
    /// Réponse du serveur général.
    Programmes(Reponse),
    /// Du site de suivi : ce qui se passe en ce moment, et un cadeau à donner.
    Etat(oneshot::Sender<Moment>),
    Cadeau(Cadeau),
    Arreter,
}

pub struct Ville { pub id: String, pub label: String, centre: Point, rayon: f32 }
impl Ville { pub fn contient(&self, p: Point) -> bool { self.centre.loin(p) <= self.rayon } }

pub fn place_en_ville(villes: &[Ville], id: &str) -> Point {
    let (v, mut h) = (villes.iter().find(|v| v.id == id).unwrap_or(&villes[0]), rand::rng());
    Point::new(v.centre.x + h.random_range(-20.0..20.0), v.centre.y + 2.0 * TUILE + h.random_range(-10.0..10.0))
}

pub fn au_hasard() -> f64 { rand::rng().random_range(0.0..1.0) }

/// Un numéro pour chacun, jamais donné deux fois à la fois.
#[derive(Default)]
pub struct Numeros(Mutex<(Id, HashSet<Id>)>);
impl Numeros {
    pub fn suivant(&self) -> Id {
        let mut n = self.0.lock().expect("numéros");
        loop {
            n.0 = if n.0 >= CHOSES - 1 { 1 } else { n.0 + 1 };
            let id = n.0;
            if n.1.insert(id) { return id }
        }
    }
    /// Pour les essais : le prochain numéro sera celui-là.
    #[cfg(test)]
    pub fn forcer(&self, id: Id) { self.0.lock().expect("numéros").0 = id - 1 }
    pub fn rendre(&self, id: Id) { self.0.lock().expect("numéros").1.remove(&id); }
}

/// Un joueur tel que les autres le voient pendant un pas.
pub struct Vu { pub id: Id, pub perso: String, pub pos: Point, pub nom: String, pub niveau: i64, pub mort: bool, pub en_ville: bool, pub en_3d: bool, pub etats: Etats, pub groupe: Id, pub full: bool,
    pub vie: f64, pub vie_max: f64,
    /// Son métier, et le même s'il est en tenue.
    pub fait: Option<Metier>, pub metier: Option<Metier>,
    /// Ceux qui viennent de le frapper.
    pub attaquants: Vec<Id>,
    pub protege: bool,
    pub attelage: Option<Attelage>,
    pub places: Places,
}
impl Vu { pub fn a_une_place(&self, id: &str) -> bool { match &self.places { Places::Oui => true, Places::Non => false, Places::Piles(l) => l.iter().any(|x| x == id) } } }
/// Son transport, vu par les autres.
pub struct Attelage { pub id: Id, pub nom: String, pub pos: Point, pub en_ville: bool, pub vie: f64, pub vie_max: f64, pub etats: Etats, pub attaquants: Vec<Id> }
/// Reste-t-il de la place dans son sac ? Demandé seulement quand son groupe partage tout. « Piles » : seulement pour ces objets.
pub enum Places { Non, Oui, Piles(Vec<String>) }

/// La photo de tous les joueurs au début du pas.
#[derive(Default)]
pub struct Foule { l: Vec<Vu>, ou: HashMap<Id, usize>, attelages: HashMap<Id, usize>, secteurs: HashMap<u32, Vec<usize>>, convois: HashMap<u32, Vec<usize>>, groupes: HashMap<Id, Vec<usize>> }
impl Foule {
    pub fn new(c: &Carte, l: Vec<Vu>) -> Self {
        let mut secteurs: HashMap<u32, Vec<usize>> = HashMap::new();
        let mut groupes: HashMap<Id, Vec<usize>> = HashMap::new();
        let mut convois: HashMap<u32, Vec<usize>> = HashMap::new();
        for (i, j) in l.iter().enumerate() {
            secteurs.entry(secteur_de(c, j.pos)).or_default().push(i);
            if j.groupe != 0 { groupes.entry(j.groupe).or_default().push(i) }
            if let Some(x) = &j.attelage { convois.entry(secteur_de(c, x.pos)).or_default().push(i) }
        }
        let attelages = l.iter().enumerate().filter_map(|(i, j)| Some((j.attelage.as_ref()?.id, i))).collect();
        Self { ou: l.iter().enumerate().map(|(i, j)| (j.id, i)).collect(), attelages, l, secteurs, convois, groupes }
    }
    pub fn get(&self, id: Id) -> Option<&Vu> { self.rang(id).map(|i| &self.l[i]) }
    pub fn rang(&self, id: Id) -> Option<usize> { self.ou.get(&id).copied() }
    /// Ce transport, et son maître.
    pub fn transport(&self, id: Id) -> Option<(&Vu, &Attelage)> { let j = &self.l[*self.attelages.get(&id)?]; Some((j, j.attelage.as_ref()?)) }
    /// Lui, et ceux de son groupe encore debout à moins de « loin » pixels.
    pub fn proches(&self, id: Id, loin: f32) -> impl Iterator<Item = &Vu> {
        let moi = self.get(id);
        let autres = moi.and_then(|j| self.groupes.get(&j.groupe)).into_iter().flatten().map(|i| &self.l[*i]);
        moi.into_iter().chain(autres.filter(move |x| x.id != id && !x.mort && moi.is_some_and(|j| j.pos.loin(x.pos) <= loin)))
    }
    /// Ceux avec qui il partage l'expérience, lui compris.
    pub fn partageurs(&self, id: Id) -> impl Iterator<Item = &Vu> { self.proches(id, if self.get(id).is_some_and(|j| j.full) { PROCHES_FULL } else { PROCHES }) }
    fn des_secteurs(&self, c: &Carte, s: u32, loin: i32) -> impl Iterator<Item = &Vu> { c.secteurs_autour(s, loin).filter_map(|k| self.secteurs.get(&k)).flatten().map(|i| &self.l[*i]) }
    pub fn autour(&self, c: &Carte, p: Point) -> impl Iterator<Item = &Vu> { self.des_secteurs(c, secteur_de(c, p), 1) }
    /// Ceux à « loin » secteurs à la ronde.
    pub fn a_la_ronde(&self, c: &Carte, p: Point, loin: i32) -> impl Iterator<Item = &Vu> { self.des_secteurs(c, secteur_de(c, p), loin) }
    /// Les transports autour de cet endroit, avec leurs maîtres.
    pub fn convois_autour(&self, c: &Carte, p: Point) -> impl Iterator<Item = (&Vu, &Attelage)> { c.secteurs_autour(secteur_de(c, p), 1).filter_map(|k| self.convois.get(&k)).flatten().filter_map(|i| Some((&self.l[*i], self.l[*i].attelage.as_ref()?))) }
    /// Ceux qu'un monstre de ce secteur peut attaquer.
    pub fn proies(&self, c: &Carte, s: u32) -> Vec<&Vu> { self.des_secteurs(c, s, 1).filter(|j| !j.mort && !j.en_ville).collect() }
}

#[derive(Clone, Copy)]
pub struct Contexte<'a> { pub s: &'a Arc<Socle>, pub detours: &'a rayon::ThreadPool, pub villes: &'a [Ville], pub foule: &'a Foule, pub groupes: &'a HashMap<Id, Groupe>, pub numeros: &'a Numeros, pub temps: f64, pub pas: u64 }
/// Pendant le tour des joueurs, on voit aussi les monstres, ce qui est par terre et les PNJ.
#[derive(Clone, Copy)]
pub struct Scene<'a> { pub cx: Contexte<'a>, pub monstres: &'a Monstres, pub sol: &'a Sol, pub pnjs: &'a Pnjs }
impl<'a> Deref for Scene<'a> { type Target = Contexte<'a>; fn deref(&self) -> &Contexte<'a> { &self.cx } }

/// Pour les essais sans groupe.
#[cfg(test)]
pub fn sans_groupes() -> &'static HashMap<Id, Groupe> { static VIDE: std::sync::LazyLock<HashMap<Id, Groupe>> = std::sync::LazyLock::new(HashMap::new); &VIDE }

pub enum VersJoueur {
    Coup(Attaque),
    Soin(f64),
    Bonus { etat: Etat, de: String },
    /// Un de ses coups a porté : son arme s'use.
    ArmeUsee,
    /// Son coup a touché un joueur ou un transport : il n'est plus protégé.
    Touche { arme: bool },
    /// Un ennemi l'affaiblit.
    Etat(Etat),
    /// On frappe ou on affaiblit son transport.
    CoupTransport { a: Attaque, nom: String },
    EtatTransport(Etat),
    /// Il a mis ce joueur K.O.
    KO { nom: String, niveau: i64, voleur: bool },
    /// Il a battu le bandit d'un convoi.
    Bandit { niveau: i64 },
    Dire { texte: String, genre: &'static str },
    /// Un monstre qu'il a blessé (« de_lui »), ou qu'un ami de son groupe a blessé, est vaincu ; « part » : sa part de l'expérience.
    /// « fatal » : il a porté le dernier coup, et si c'était un coup de son programme.
    Victoire { id: Id, espece: usize, variante: Variante, part: f64, groupe: bool, de_lui: bool, fatal: Option<bool> },
    /// Ce monstre l'a repéré.
    Repere(Id),
    /// Un ami de son groupe a fini une vague de cette quête, à cette étape.
    Vague { q: usize, e: i64 },
}

/// Ce que chacun prépare pendant un pas.
#[derive(Default)]
pub struct Sortie {
    pub vers_monstres: Vec<(Id, VersMonstre)>, pub vers_joueurs: Vec<(Id, VersJoueur)>, pub effets: Vec<Effet>, pub annonces: Vec<String>, pub appels: Vec<Appel>,
    pub chutes: Vec<Tombe>,
    /// Quel joueur ramasse quoi, et si c'est son familier qui le fait. Le monde ne donne chaque objet qu'une fois.
    pub ramasses: Vec<(Id, Id, bool)>,
    /// Ce que dit un PNJ.
    pub bulles: Vec<(Id, String)>,
    /// Les monstres de quête qui arrivent, et ceux qui s'en vont.
    pub naissances: Vec<Monstre>,
    pub retraits: Vec<Id>,
    /// Qui veut lancer une vague, et pour quelle quête.
    pub vagues: Vec<(Id, usize)>,
    /// (perdant, gagnant)
    pub duels: Vec<(Id, Id)>,
    /// L'expérience gagnée par les membres d'une guilde.
    pub xp_guilde: Vec<(Id, i64)>,
    /// Ce qu'un programme demande et qui en change plusieurs.
    pub ordres: Vec<(Id, V)>,
}
impl Sortie {
    pub fn ajouter(mut self, b: Sortie) -> Self {
        self.vers_monstres.extend(b.vers_monstres);
        self.vers_joueurs.extend(b.vers_joueurs);
        self.effets.extend(b.effets);
        self.annonces.extend(b.annonces);
        self.appels.extend(b.appels);
        self.chutes.extend(b.chutes);
        self.ramasses.extend(b.ramasses);
        self.bulles.extend(b.bulles);
        self.naissances.extend(b.naissances);
        self.retraits.extend(b.retraits);
        self.vagues.extend(b.vagues);
        self.duels.extend(b.duels);
        self.xp_guilde.extend(b.xp_guilde);
        self.ordres.extend(b.ordres);
        self
    }
}

pub struct Monde {
    pub(crate) s: Arc<Socle>,
    registre: mpsc::UnboundedSender<Demande>,
    pub(crate) villes: Vec<Ville>,
    pub(crate) pnjs: Pnjs,
    pub(crate) sol: Sol,
    pub(crate) demande: Marche,
    /// Quand chaque personnage parti a reçu son dernier coup, et jusqu'à quand il est protégé : se reconnecter n'y change rien.
    attaques: HashMap<String, (f64, f64)>,
    pub(crate) guildes: Guildes,
    pub etals: Etals,
    pub(crate) bibliotheque: Bibliotheque,
    pub(crate) groupes: HashMap<Id, Groupe>,
    pub(crate) dernier_groupe: Id,
    pub(crate) echanges: Vec<Echange>,
    /// Deux fils à part pour les grands détours : le monde ne les attend jamais.
    pub(crate) detours: rayon::ThreadPool,
    pub(crate) joueurs: Vec<Joueur>,
    pub(crate) monstres: Monstres,
    secteurs: HashMap<u32, Secteur>,
    /// Ce qui s'est passé entre deux pas : montré au prochain.
    effets: Vec<Effet>,
    /// Version la plus récente de chaque personnage passé par ici : une lecture plus vieille est refaite.
    versions: HashMap<String, i64>,
    pub(crate) temps: f64,
    pub(crate) pas: u64,
    pub(crate) numeros: Numeros,
    duree: (Duration, Duration, u32),
    /// Durée moyenne d'un pas ces dernières secondes (ms).
    tour: f64,
    /// Les cadeaux du site de suivi qui restent à donner, par personnage.
    pub cadeaux: HashMap<String, Vec<Cadeau>>,
}

impl Monde {
    pub fn nouveau(s: Arc<Socle>, registre: mpsc::UnboundedSender<Demande>, guildes: Guildes) -> Result<Self> {
        let villes = s.regles.de_la_carte("villes").as_object().into_iter().flatten().map(|(id, v)| Ville {
            id: id.clone(), label: t(&v["label"]).into(), centre: centre((n(&v["x"], 0.0) as i32, n(&v["y"], 0.0) as i32)), rayon: (n(&v["rayon"], 0.0) as f32 + 1.0) * TUILE }).collect();
        let numeros = Numeros::default();
        Ok(Monde { pnjs: Pnjs::nouveaux(&s.carte, &s.regles, &numeros), monstres: Monstres::nouveaux(&s.carte, &s.regles, &numeros)?, sol: Sol::default(), demande: Marche::default(), attaques: HashMap::new(), registre, villes, guildes, etals: Etals::default(), bibliotheque: Bibliotheque::default(), groupes: HashMap::new(), dernier_groupe: 0, echanges: vec![],
            detours: rayon::ThreadPoolBuilder::new().num_threads(2).build()?, joueurs: vec![], secteurs: HashMap::new(), effets: vec![], versions: HashMap::new(), temps: 0.0, pas: 0, numeros, duree: Default::default(), tour: 0.0, cadeaux: HashMap::new(), s })
    }

    /// Tourne sur son propre fil jusqu'à l'arrêt du serveur, même sans joueur : les monstres vaincus reviennent à l'heure.
    pub fn tourner(mut self, ordres: Receiver<Ordre>) {
        let mut prochain = Instant::now();
        loop {
            match ordres.recv_timeout(prochain.saturating_duration_since(Instant::now())) {
                Ok(Ordre::Arreter) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(o) => { self.obeir(o); if Instant::now() < prochain { continue } }
                Err(RecvTimeoutError::Timeout) => {}
            }
            let debut = Instant::now();
            self.avancer();
            prochain += Duration::from_millis(100);
            if debut.saturating_duration_since(prochain) > Duration::from_secs(1) { prochain = debut }   // trop en retard : on ne rattrape pas
            self.mesurer(debut.elapsed());
        }
        for i in 0..self.joueurs.len() { let mut o = Sortie::default(); self.partir(i, &mut o) }
        let tous = self.joueurs.iter_mut().map(Joueur::a_garder).collect();
        self.garder(tous, true);
    }

    fn mesurer(&mut self, d: Duration) {
        self.tour += (d.as_secs_f64() * 1000.0 - self.tour) / 20.0;
        let (somme, max, nb) = &mut self.duree;
        (*somme, *max, *nb) = (*somme + d, d.max(*max), *nb + 1);
        if self.pas.is_multiple_of(JOURNAL) {
            if !self.joueurs.is_empty() {
                info!("{} joueur(s), {} monstres ; un pas : {:.2} ms en moyenne, {:.2} au plus (100 permis)", self.joueurs.len(), self.monstres.nombre(), somme.as_secs_f64() * 1000.0 / *nb as f64, max.as_secs_f64() * 1000.0);
            }
            self.duree = Default::default();
        }
    }

    fn du_lien(&self, lien: u64) -> Option<usize> { self.joueurs.iter().position(|j| j.lien.numero == lien) }

    pub fn obeir(&mut self, o: Ordre) {
        match o {
            Ordre::Entrer { compte, id, perso, langue, lien, a } => {
                if let Some(j) = self.joueurs.iter_mut().find(|j| j.perso.id == id && j.perso.compte == compte) {
                    // Déjà en jeu sur une autre connexion : elle est remplacée, sans quitter le monde.
                    j.reprendre(&self.s, langue, lien);
                    let _ = a.send((Entree::Fait, None));
                    return;
                }
                match perso.filter(|p| p.id == id && self.versions.get(&id).is_none_or(|v| p.version >= *v)) {
                    None => { let _ = a.send((Entree::ALire, Some(lien))); }
                    Some(p) => {
                        self.entrer(p, langue, lien);
                        let _ = a.send((Entree::Fait, None));
                    }
                }
            }
            Ordre::Sortir(lien) => if let Some(i) = self.du_lien(lien) {
                let mut sortie = Sortie::default();
                self.partir(i, &mut sortie);
                self.naitre_et_partir(&mut sortie);
                self.effets.append(&mut sortie.effets);
                let mut j = self.joueurs.swap_remove(i);
                self.numeros.rendre(j.moi.id);
                self.garder(vec![j.a_garder()], false);
                self.oublier_ses_programmes(&j.perso.compte);
                self.s.joueurs.store(self.joueurs.len() as i64, Ordering::Relaxed);
            },
            Ordre::Commande(lien, c) => if let Some(i) = self.du_lien(lien) { self.joueurs[i].recus.push(c) },
            Ordre::Supprime(id) => { self.cadeaux.remove(&id); self.etals.oublier(&id); self.supprimer_de_sa_guilde(&id) }
            Ordre::ToutRenvoyer(lien) => if let Some(i) = self.du_lien(lien) { self.joueurs[i].tout_renvoyer() },
            Ordre::Langue(lien, lg) => if let Some(i) = self.du_lien(lien) { self.joueurs[i].langue = lg },
            Ordre::EnJeu(id, a) => { let _ = a.send(self.joueurs.iter().any(|j| j.perso.id == id)); }
            Ordre::Programmes(r) => self.programmes_recus(r),
            Ordre::Etat(a) => { let _ = a.send(self.moment()); }
            Ordre::Cadeau(g) => self.cadeaux.entry(g.perso.clone()).or_default().push(g),
            Ordre::Arreter => {}
        }
    }

    /// Pour le site de suivi : qui est là, et où.
    fn moment(&self) -> Moment {
        let (r, c) = (&self.s.regles, &self.s.carte);
        let lieu = |p: Point| {
            let ((x, y), borne) = (case_de(c, p), |g: &serde_json::Value, k: &str| n(&g[k], 0.0) as i32);
            let ville = self.villes.iter().find(|v| v.contient(p)).map(|v| v.label.as_str());
            let region = || r.de_la_carte("regions").as_array()?.iter().find(|g| (borne(g, "x0")..borne(g, "x1")).contains(&x) && (borne(g, "y0")..borne(g, "y1")).contains(&y)).map(|g| t(&g["label"]));
            r.textes.lire(ville.or_else(region).unwrap_or(""), "fr").into_owned()
        };
        let joueurs = self.joueurs.iter().map(|j| EnJeu { lien: j.lien.numero, id: j.perso.id.clone(), nom: j.perso.nom.clone(), niveau: j.perso.niveau_vu(), lieu: lieu(j.moi.pos), depuis: j.entre, en_3d: j.en_3d }).collect();
        Moment { joueurs, etres: self.joueurs.len() + self.monstres.nombre(), tour_ms: self.tour }
    }

    /// Les cadeaux du site de suivi, à ceux qui sont en jeu.
    fn donner_les_cadeaux(&mut self, sortie: &mut Sortie) {
        if self.cadeaux.is_empty() { return }
        for j in &mut self.joueurs {
            let Some(l) = self.cadeaux.get_mut(&j.perso.id) else { continue };
            for g in l.iter_mut() { j.recevoir_un_cadeau(&self.s.regles, g, &mut VraisDes, self.temps, sortie) }
            l.retain(Cadeau::attend);
            if l.is_empty() { self.cadeaux.remove(&j.perso.id); }
        }
    }

    /// Il quitte le monde : ses quêtes sont rangées, et ceux qui faisaient quelque chose avec lui l'apprennent.
    fn partir(&mut self, i: usize, sortie: &mut Sortie) {
        let (j, temps) = (&mut self.joueurs[i], self.temps);
        j.tout_ranger(&self.numeros, sortie);
        j.rentrer_le_familier(&self.numeros);
        j.deteler(&self.numeros);
        self.attaques.retain(|_, x| temps - x.0 < 60.0 || temps < x.1);
        self.attaques.insert(j.perso.id.clone(), (j.attaque_a, j.protege));
        self.quitter_le_groupe(i);
        self.finir_le_duel(i, None, sortie);
        self.finir_l_echange(i, &m("jeu.l_autre_joueur_est_parti", &[]));
        // Ce qu'il proposait ne tient plus.
        let id = self.joueurs[i].moi.id;
        for j in &mut self.joueurs { j.change |= j.demandes.oublier(id) }
    }

    /// Les monstres de quête qui arrivent, et ceux qui s'en vont.
    fn naitre_et_partir(&mut self, sortie: &mut Sortie) {
        for x in std::mem::take(&mut sortie.naissances) { self.monstres.poser(&self.s.carte, x) }
        for id in std::mem::take(&mut sortie.retraits) { self.monstres.retirer(id, &self.numeros) }
    }

    /// Relever un joueur K.O. avec un parchemin de résurrection.
    pub(crate) fn relever(&mut self, i: usize, id: Id) {
        let temps = self.temps;
        let j = self.rang(id).filter(|j| self.joueurs[*j].moi.mort);
        let refus = match j {
            None => "jeu.il_faut_choisir_un_gloupon_k_o",
            Some(j) if self.joueurs[j].moi.pos.loin(self.joueurs[i].moi.pos) > RELEVER => "jeu.je_dois_etre_tout_pres_de_lui",
            Some(j) if self.joueurs[i].depenser(&self.s.regles, "parchemin_resurrection") => {
                let (moi, lui) = (self.joueurs[i].perso.nom.clone(), self.joueurs[j].perso.nom.clone());
                self.joueurs[i].dire(&m("jeu.j_ai_releve", &[&lui]), "ok", temps);
                let lui = &mut self.joueurs[j];
                lui.relever(0.3);
                lui.dire(&m("jeu.m_a_releve", &[&moi]), "ok", temps);
                lui.signaler("ev_revive", None);
                return self.effets.push(Effet::new(lui.moi.pos.plus(Point::new(0.0, -30.0), 1.0), m("jeu.debout", &[]), "heal"));
            }
            Some(_) => "jeu.il_me_faut_un_parchemin_de",
        };
        self.joueurs[i].dire(&m(refus, &[]), "warn", temps);
    }

    #[cfg(test)]
    pub fn sol(&self) -> &Sol { &self.sol }
    #[cfg(test)]
    pub fn joueur_vu(&self, id: &str) -> Option<&Joueur> { self.joueurs.iter().find(|j| j.perso.id == id) }
    #[cfg(test)]
    pub fn joueur(&mut self, id: &str) -> Option<&mut Joueur> { self.joueurs.iter_mut().find(|j| j.perso.id == id) }
    /// Pour les essais : le monde tel que les joueurs le voient, et les joueurs.
    #[cfg(test)]
    pub fn avec(&mut self, f: impl FnOnce(&Scene, &mut [Joueur])) {
        let (s, mut l) = (self.s.clone(), std::mem::take(&mut self.joueurs));
        let foule = Foule::new(&s.carte, l.iter().map(|j| j.vu(&s.carte, &s.regles, self.temps)).collect());
        let cx = Contexte { s: &s, detours: &self.detours, villes: &self.villes, foule: &foule, groupes: &self.groupes, numeros: &self.numeros, temps: self.temps, pas: self.pas };
        f(&Scene { cx, monstres: &self.monstres, sol: &self.sol, pnjs: &self.pnjs }, &mut l);
        self.joueurs = l;
    }
    /// Pour essais.rs : chacun attaque le monstre le plus proche.
    #[cfg(test)]
    pub fn chasser(&mut self) {
        for j in &mut self.joueurs {
            if j.moi.mort { j.relever(1.0) }
            let l = self.monstres.autour(&self.s.carte, j.moi.pos);
            if let Some(x) = l.filter(|x| !x.moi.mort).min_by(|a, b| a.moi.pos.loin(j.moi.pos).total_cmp(&b.moi.pos.loin(j.moi.pos))) { j.recus.push(commun::dico! { "k" => "attack", "t" => x.moi.id }) }
        }
    }

    /// Personnages, guildes et marché partent ensemble : un objet passé de l'un à l'autre ne peut ni se perdre ni se doubler. « tout » : aussi les guildes qui pouvaient attendre.
    fn garder(&mut self, l: Vec<Garde>, tout: bool) {
        for g in &l { self.versions.insert(g.perso.id.clone(), g.perso.version); }
        let mut rangees = self.guildes.a_garder(tout);
        rangees.extend(self.etals.a_garder());
        if !(l.is_empty() && rangees.is_empty()) && self.registre.send(Demande::Sauver(l, rangees)).is_err() { warn!("La sauvegarde ne répond plus") }
    }

    pub fn entrer(&mut self, mut p: Box<Perso>, langue: String, lien: Lien) {
        let s = &self.s;
        p.mettre_a_jour(&s.regles);
        let garde = (p.pos.len() >= 2).then(|| Point::new(p.pos[0] as f32, p.pos[1] as f32)).filter(|q| { let (x, y) = case_de(&s.carte, *q); s.carte.passable(x, y, false) });
        let pos = garde.unwrap_or_else(|| place_en_ville(&self.villes, &p.ville_retour));
        let mut j = Joueur::nouveau(&s.regles, &self.villes, self.numeros.suivant(), p, pos, langue, lien);
        (j.guilde, j.guilde_a_montrer) = (self.guildes.nom_de(&j.perso.id).into(), true);
        (j.attaque_a, j.protege) = self.attaques.remove(&j.perso.id).unwrap_or((j.attaque_a, 0.0));
        j.sortir_le_familier(&s.regles, &self.numeros);
        j.atteler(&s.regles, &self.numeros);
        j.bonjour(s);
        j.ecrire(&m("jeu.bienvenue", &[&j.perso.nom]), "ok", self.temps);
        let or = self.etals.or_de(&j.perso.id);
        if or > 0 { j.ecrire(&m("jeu.marche_or_attend", &[&or.to_string()]), "ok", self.temps) }
        j.nouveau_venu = true;
        self.joueurs.push(j);
        self.demander_ses_programmes(self.joueurs.len() - 1);
        self.s.joueurs.store(self.joueurs.len() as i64, Ordering::Relaxed);
    }

    pub fn avancer(&mut self) {
        self.pas += 1;
        self.temps = self.pas as f64 * DT;
        let (s, temps) = (self.s.clone(), self.temps);
        let c = &s.carte;
        let centres: HashSet<u32> = self.joueurs.iter().map(|j| secteur_de(c, j.moi.pos)).collect();
        self.monstres.peupler(c, &s.regles, &centres, self.pas.is_multiple_of(MENAGE), &self.numeros);
        let photo = |l: &Vec<Joueur>| Foule::new(c, l.par_iter().map(|j| j.vu(c, &s.regles, temps)).collect());
        let mut avant = Sortie::default();
        if self.joueurs.iter().any(|j| j.recus.iter().any(a_plusieurs)) { let foule = photo(&self.joueurs); self.ordres_a_plusieurs(&foule, &mut avant) }
        if self.pas.is_multiple_of(5) { self.surveiller_les_echanges() }
        if self.pas.is_multiple_of(MENAGE) { self.donner_les_cadeaux(&mut avant); self.rafraichir_le_marche() }
        let foule = photo(&self.joueurs);
        macro_rules! contexte { () => { Contexte { s: &s, detours: &self.detours, villes: &self.villes, foule: &foule, groupes: &self.groupes, numeros: &self.numeros, temps, pas: self.pas } } }

        let scene = Scene { cx: contexte!(), monstres: &self.monstres, sol: &self.sol, pnjs: &self.pnjs };
        let mut sortie = self.joueurs.par_iter_mut().fold(Sortie::default, |mut o, j| { j.avancer(&scene, &mut o); o }).reduce(Sortie::default, Sortie::ajouter);
        sortie = avant.ajouter(sortie);
        for (qui, c) in std::mem::take(&mut sortie.ordres) { if let Some(i) = foule.rang(qui) { self.a_plusieurs(i, &c, &mut sortie) } }
        // Un ramassage après l'autre : le premier arrivé a l'objet, le suivant apprend qu'il n'est plus là.
        for (qui, quoi, familier) in std::mem::take(&mut sortie.ramasses) {
            if let Some(i) = foule.rang(qui) { self.donner(&foule, i, quoi, familier, &mut sortie) }
        }
        for (qui, quoi) in std::mem::take(&mut sortie.bulles) { self.pnjs.dire(qui, quoi, temps) }

        // Une bataille par groupe : si un ami défend déjà cet endroit, c'est la même.
        for (qui, q) in std::mem::take(&mut sortie.vagues) {
            let Some(i) = foule.rang(qui) else { continue };
            if self.proches(i, PROCHES).into_iter().any(|j| j != i && self.joueurs[j].defend(q)) { continue }
            self.joueurs[i].lancer_la_vague(&contexte!(), q, &mut sortie);
        }
        self.naitre_et_partir(&mut sortie);

        let recus = std::mem::take(&mut sortie.vers_monstres);
        sortie = sortie.ajouter(self.monstres.avancer(&contexte!(), &centres, recus));
        let cx = contexte!();

        // Une réponse peut en appeler une autre (K.O. par un joueur) ; jamais plus de deux fois.
        while !sortie.vers_joueurs.is_empty() {
            let mut courrier: HashMap<Id, Vec<VersJoueur>> = HashMap::new();
            for (id, v) in std::mem::take(&mut sortie.vers_joueurs) { courrier.entry(id).or_default().push(v) }
            let courrier: Vec<_> = self.joueurs.iter().map(|j| courrier.remove(&j.moi.id).unwrap_or_default()).collect();
            let recu = self.joueurs.par_iter_mut().zip(courrier).filter(|(_, l)| !l.is_empty())
                .fold(Sortie::default, |mut o, (j, l)| { for v in l { j.recevoir(&cx, v, &mut o, &mut au_hasard) } o }).reduce(Sortie::default, Sortie::ajouter);
            sortie = sortie.ajouter(recu);
        }
        self.naitre_et_partir(&mut sortie);
        for (perdant, gagnant) in std::mem::take(&mut sortie.duels) { if let Some(i) = foule.rang(perdant).filter(|i| self.joueurs[*i].duel == gagnant) { self.finir_le_duel(i, Some(gagnant), &mut sortie) } }
        for (id, xp) in std::mem::take(&mut sortie.xp_guilde) { if let Some(i) = foule.rang(id) { self.xp_de_guilde(i, xp) } }
        for x in std::mem::take(&mut sortie.chutes) {
            let pour = self.joueurs.iter_mut().find(|j| !x.pour.is_empty() && j.perso.id == x.pour);
            let id = self.sol.tomber(c, &s.regles, x, temps, &self.numeros);
            if let Some(j) = pour { j.signaler("ev_drop", Some(id)) }
        }
        if self.pas.is_multiple_of(MENAGE) { self.sol.nettoyer(temps, &self.numeros) }
        if self.pas.is_multiple_of(100) { self.demande.oublier_un_peu() }
        for a in &sortie.annonces { for j in &mut self.joueurs { j.ecrire(a, "ok", temps) } }

        self.effets.append(&mut sortie.effets);
        self.montrer(&foule);
        let tous = self.pas.is_multiple_of(SAUVEGARDE);
        let l = self.joueurs.iter_mut().filter(|j| j.urgent || tous && j.a_sauver).map(Joueur::a_garder).collect();
        self.garder(l, tous);
    }

    /// Le joueur i, ou son familier, ramasse cet objet.
    pub(crate) fn donner(&mut self, foule: &Foule, i: usize, quoi: Id, familier: bool, sortie: &mut Sortie) {
        let (s, temps) = (self.s.clone(), self.temps);
        if self.sol.get(quoi).is_some_and(|x| est_une_marchandise(&s.regles, &x.objet.id) && x.permis(&self.joueurs[i].perso.id, temps)) { return self.charger_des_caisses(i, quoi, sortie) }
        let Some(mut x) = self.sol.prendre(quoi) else { if !familier { self.joueurs[i].dire(&m("jeu.l_objet_n_est_plus_la", &[]), "warn", temps) } return };
        let ou = x.pos;
        let reste = if self.partager(i, &mut x, sortie) { None } else { self.joueurs[i].ramasser(&s.regles, x, familier, temps, sortie) };
        let (reste, pourquoi) = reste.unzip();
        let pourquoi = pourquoi.unwrap_or_default();
        let cx = Contexte { s: &s, detours: &self.detours, villes: &self.villes, foule, groupes: &self.groupes, numeros: &self.numeros, temps, pas: self.pas };
        if familier { self.joueurs[i].le_familier_a_ramasse(&cx, ou, reste.as_ref(), &pourquoi) } else if !pourquoi.is_empty() { self.joueurs[i].dire(&pourquoi, "warn", temps) }
        match reste { Some(reste) => self.sol.remettre(&s.carte, reste), None => self.numeros.rendre(quoi) }
    }

    /// Les ordres qui changent plusieurs joueurs, un joueur après l'autre. Les siens restent dans l'ordre où il les a donnés.
    fn ordres_a_plusieurs(&mut self, foule: &Foule, sortie: &mut Sortie) {
        let s = self.s.clone();
        for i in 0..self.joueurs.len() {
            let Some(dernier) = self.joueurs[i].recus.iter().rposition(a_plusieurs) else { continue };
            let ordres: Vec<V> = self.joueurs[i].recus.drain(..=dernier).collect();
            for c in ordres {
                if a_plusieurs(&c) { self.a_plusieurs(i, &c, sortie); continue }
                let cx = Contexte { s: &s, detours: &self.detours, villes: &self.villes, foule, groupes: &self.groupes, numeros: &self.numeros, temps: self.temps - DT, pas: self.pas };
                self.joueurs[i].obeir(&Scene { cx, monstres: &self.monstres, sol: &self.sol, pnjs: &self.pnjs }, &c, sortie);
            }
        }
    }

    /// Prépare et envoie ce que chacun voit : les neuf secteurs autour de lui, et sa fiche.
    fn montrer(&mut self, foule: &Foule) {
        let c = &self.s.carte;
        let mut dedans: HashMap<u32, Vec<&Joueur>> = HashMap::new();
        for s in self.secteurs.values_mut() { (s.anciens, s.nouveaux) = (false, false) }
        let mut amis: HashMap<u32, Vec<Ligne>> = HashMap::new();
        let mut vus = Vec::with_capacity(self.joueurs.len());
        for j in &self.joueurs {
            let ici = secteur_de(c, j.moi.pos);
            dedans.entry(ici).or_default().push(j);
            let siens = [j.ligne_du_familier(&self.s.regles, self.temps), j.ligne_du_transport(&self.s.regles, self.temps)];
            for (p, ligne) in j.compagnons(self.temps).chain(siens.into_iter().flatten()) { amis.entry(secteur_de(c, p)).or_default().push(ligne) }
            let l: Vec<u32> = c.secteurs_autour(ici, 1).collect();
            for &s in &l {
                let v = self.secteurs.entry(s).or_default();
                if j.vus.contains(&s) { v.anciens = true } else { v.nouveaux = true }
            }
            vus.push(l);
        }
        self.secteurs.retain(|_, s| s.anciens || s.nouveaux);
        let mut effets: HashMap<u32, Vec<V>> = HashMap::new();
        for e in std::mem::take(&mut self.effets) {
            let s = secteur_de(c, e.pos);
            if self.secteurs.contains_key(&s) { effets.entry(s).or_default().push(e.vue()) }
        }
        let (temps, pnjs, monstres, sol, r) = (self.temps, &self.pnjs, &self.monstres, &self.sol, &self.s.regles);
        self.secteurs.par_iter_mut().for_each(|(&i, s)| {
            let poses = pnjs.lignes(i, temps).chain(sol.du_secteur(i).iter().map(|x| x.ligne(r)));
            let joueurs = dedans.get(&i).into_iter().flatten().map(|j| j.ligne(r, temps));
            let amis = amis.get(&i).into_iter().flatten().cloned();
            s.preparer(i, poses.chain(joueurs).chain(amis).chain(monstres.du_secteur(i).iter().map(|x| x.ligne(r, temps))).collect(), effets.get(&i).map_or(&[], Vec::as_slice));
        });
        drop(dedans);
        let liens: Vec<_> = (0..self.joueurs.len()).into_par_iter().map(|i| self.liens(i, foule)).collect();
        let decor = Decor { s: &self.s, secteurs: &self.secteurs, villes: &self.villes, demande: &self.demande, temps };
        self.joueurs.par_iter_mut().zip(vus).zip(liens).for_each(|((j, vus), liens)| j.envoyer(&decor, vus, liens));
    }
}
