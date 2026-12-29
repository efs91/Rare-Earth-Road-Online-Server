//! Le programme d'un joueur, brique par brique (BlockVM et RpgVM) : ses fils, ses boucles, ses variables, ses listes, ses fonctions et ses événements.
//! Il avance avant son personnage, à chaque pas, et de soixante briques au plus : une boucle sans fin ne ralentit personne.
use crate::{groupes::a_plusieurs, briques::{Bloc, Case, Chapeau, Code, debut, ecrire, propre}, joueur::{But, Joueur}, monde::{DT, Scene, Sortie}, vue::Id};
use commun::{dico, langue::{m, nombre}, variant::V};
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::{collections::HashMap, mem::replace, sync::Arc};

/// Briques par pas.
const BRIQUES: i32 = 60;
const APPELS_MAX: usize = 20;
/// Le même événement ne repart pas avant (secondes).
const REPOS: f64 = 0.5;
const VARIABLES_MAX: usize = 100;
const LISTES_MAX: usize = 30;
const LISTE_MAX: usize = 200;
const BOUTONS_MAX: usize = 6;
pub const CIBLE: &str = "__cible";

#[derive(Clone, Debug, PartialEq)]
pub enum Val { Vrai(bool), Nombre(f64), Texte(String) }
impl From<f64> for Val { fn from(x: f64) -> Self { Val::Nombre(x) } }
impl From<i64> for Val { fn from(x: i64) -> Self { Val::Nombre(x as f64) } }
impl From<Id> for Val { fn from(x: Id) -> Self { Val::Nombre(x as f64) } }
impl From<bool> for Val { fn from(x: bool) -> Self { Val::Vrai(x) } }
impl From<&str> for Val { fn from(x: &str) -> Self { Val::Texte(x.into()) } }
impl From<String> for Val { fn from(x: String) -> Self { Val::Texte(x) } }

impl Val {
    /// (BlockVM.to_num)
    pub fn nombre(&self) -> f64 { match self { Val::Nombre(x) => *x, Val::Vrai(b) => *b as i32 as f64, Val::Texte(t) => nombre(&propre(t).replace(',', ".")).unwrap_or(0.0) } }
    /// Tel que Godot l'écrit (str) : un nombre garde son « .0 ».
    pub fn brut(&self) -> String { match self { Val::Nombre(x) => ecrire(*x), Val::Vrai(b) => b.to_string(), Val::Texte(t) => t.clone() } }
    /// Tel que le joueur le lit.
    pub fn lisible(&self) -> String { if let Val::Nombre(x) = self { arrondi(*x) } else { self.brut() } }
    /// Un nom de message, de bouton ou de fonction.
    fn nom(&self) -> String { if let Val::Nombre(x) = self { arrondi(*x) } else { debut(propre(&self.brut()), 30).into() } }
    fn si_nombre(&self) -> Option<f64> { match self { Val::Nombre(x) => Some(*x), Val::Vrai(_) => None, Val::Texte(t) => nombre(t) } }
    fn vrai(&self) -> bool { match self { Val::Vrai(b) => *b, Val::Nombre(x) => *x != 0.0, Val::Texte(_) => false } }
    pub fn vue(&self) -> V { match self { Val::Vrai(b) => (*b).into(), Val::Nombre(x) => (*x).into(), Val::Texte(t) => t.as_str().into() } }
}
/// Un nombre sans virgule s'il est rond, sinon au centième (BlockVM.fmt).
fn arrondi(x: f64) -> String { if (x - x.round()).abs() < 0.0001 { (x.round() as i64).to_string() } else { ecrire((x / 0.01 + 0.5).floor() * 0.01) } }

/// Une brique à relire : sa pile et sa place.
type Ou = (Arc<[Bloc]>, usize);

/// Ce qui fait qu'une pile de briques recommence, ou non.
enum Cadre { Suite, Repeter(i64), Toujours, Jusqua(Ou), PourChaque { reste: std::vec::IntoIter<Val>, v: String }, Appel([Val; 4]), /** Les objets du sac (leurs numéros), et « cet objet » d'avant. */ Objets { reste: std::vec::IntoIter<i64>, avant: Option<i64> } }
struct Etage { l: Arc<[Bloc]>, i: usize, k: Cadre }

pub enum Attente { Temps(f64), Jusqua(Ou), Tache, /** Le parchemin de retour est lancé : la suite se fait en ville. */ Retour, Potion(String) }

/// Une pile lancée. « evenement » : elle passe avant les autres.
#[derive(Default)]
pub struct Fil { numero: usize, evenement: bool, pile: Vec<Etage>, pub attend: Option<Attente>, cur: i64, arret: i64, /** « cet objet » : le dernier trouvé dans le sac (son numéro). */ pub objet: Option<i64> }

pub struct Programme {
    code: Arc<Code>, fils: Vec<Fil>, pub vars: IndexMap<String, Val>, pub listes: IndexMap<String, Vec<Val>>,
    /// Ce qu'il faisait avant qu'un événement l'interrompe.
    tache: Option<(But, bool)>,
    message_de: f64, resultat: Val, pub derniers: HashMap<String, f64>, bas: Vec<usize>,
    /// Le joueur a donné un ordre lui-même : le programme attend qu'il soit fini.
    pub pause: bool,
}

/// Le bilan depuis le lancement : son heure, et ce qui est compté.
pub struct Bilan { pub depuis: f64, pub n: HashMap<String, i64> }
pub struct Debogage { pause: bool, pas: i64 }

/// Tout ce qu'un joueur a autour de son programme.
#[derive(Default)]
pub struct Atelier {
    pub ctx: Option<Box<Programme>>,
    pub boutons: Vec<String>,
    /// Ce que le familier a le droit de ramasser : [sorte, sceau, niveau]. Vide : tout.
    pub tri: Vec<[String; 3]>,
    pub bilan: Option<Bilan>,
    debogage: Option<Debogage>,
    /// L'heure de son dernier pas.
    pub temps: f64,
}

pub enum Suite { Continuer, Ceder, Inconnue }

impl Programme {
    pub fn mettre(&mut self, nom: &str, v: Val) { if self.vars.len() < VARIABLES_MAX || self.vars.contains_key(nom) { self.vars.insert(nom.into(), v); } }
    pub fn liste(&mut self, nom: &str) -> Option<&mut Vec<Val>> { if self.listes.len() >= LISTES_MAX && !self.listes.contains_key(nom) { None } else { Some(self.listes.entry(nom.into()).or_default()) } }
    fn evenement_en_cours(&self) -> bool { self.fils.iter().any(|f| f.evenement) }
    fn lancer(&mut self, h: &Chapeau, evenement: bool) { self.fils.push(Fil { numero: h.numero, evenement, pile: vec![Etage { l: h.l.clone(), i: 0, k: Cadre::Suite }], ..Fil::default() }) }
    /// (BlockVM.info)
    fn vue(&self, id: &str) -> V {
        let cur: Vec<V> = self.fils.iter().filter(|f| f.cur != 0 && !f.pile.is_empty()).map(|f| f.cur.into()).collect();
        let vars = self.vars.iter().map(|(k, v)| (k.into(), v.vue())).collect();
        let listes = self.listes.iter().map(|(k, l)| (k.into(), l.iter().map(Val::vue).collect::<Vec<_>>().into())).collect();
        dico! { "vars" => V::Dico(vars), "lists" => V::Dico(listes), "cur" => cur, "threads" => self.fils.len() as i64, "paused" => self.pause, "key" => id }
    }
}

fn pour_cent(a: f64, b: f64) -> f64 { a / b.max(1.0) * 100.0 }

impl Joueur {
    // ------------------------------------------------------------ le lancer, l'arrêter

    pub fn programme_actif(&self) -> &str { Some(self.perso.texte("prog_actif")).filter(|p| !p.is_empty()).unwrap_or("principal") }

    /// Le programme repart du début, et son bilan de zéro.
    pub fn charger_le_programme(&mut self, cx: &Scene) {
        let r = &cx.s.regles;
        (self.atelier.tri, self.atelier.bilan) = (vec![], Some(Bilan { depuis: cx.temps, n: HashMap::new() }));
        let prog = self.perso.autres.get("programmes").and_then(|p| p.get(self.programme_actif()));
        let Some(code) = prog.and_then(|p| r.briques.ordonner(p, &r.textes)) else { return self.atelier.ctx = None };
        self.atelier.ctx = Some(Box::new(Programme { code: code.clone(), fils: vec![], vars: IndexMap::new(), listes: IndexMap::new(), tache: None, message_de: 0.0, resultat: 0.0.into(), derniers: HashMap::new(), bas: vec![], pause: false }));
        // Chaque « quand je clique sur le bouton » crée son bouton.
        let mut boutons: Vec<String> = vec![];
        for h in code.chapeaux.get("ev_button").into_iter().flatten() {
            let nom = debut(&self.etiquette(cx, &mut Fil::default(), h.tete.get("b")), 16).to_owned();
            if !nom.is_empty() && !boutons.contains(&nom) && boutons.len() < BOUTONS_MAX { boutons.push(nom) }
        }
        self.atelier.boutons = boutons;
        for h in code.chapeaux.get("start").into_iter().flatten() { self.ctx().lancer(h, false) }
    }

    pub fn garder_ce_programme(&mut self, prog: Value) {
        let actif = self.programme_actif().to_owned();
        let l = self.perso.autres.entry("programmes").or_insert_with(|| json!({}));
        if !l.is_object() { *l = json!({}) }
        l[actif] = prog;
        self.a_sauver = true;
    }

    pub fn commencer_en_entrant(&mut self, cx: &Scene) { if self.perso.autres.get("prog_on").is_none_or(|x| *x != false) { self.charger_le_programme(cx) } }

    pub fn marche_ou_arret(&mut self, cx: &Scene, marche: bool) {
        self.perso.autres.insert("prog_on".into(), marche.into());
        self.a_sauver = true;
        if marche { return self.charger_le_programme(cx) }
        (self.atelier.ctx, self.atelier.boutons, self.atelier.tri) = (None, vec![], vec![]);
        if !self.moi.mort { self.vouloir(But::Rien) }
    }

    pub fn deboguer(&mut self, op: &str) {
        let d = self.atelier.debogage.get_or_insert(Debogage { pause: false, pas: 0 });
        match op { "pause" => d.pause = true, "resume" => (d.pause, d.pas) = (false, 0), "step" => d.pas += 1, _ => {} }
    }

    pub fn ajouter_un_bouton(&mut self, nom: &str) { let l = &mut self.atelier.boutons; let nom = debut(nom, 16); if !nom.is_empty() && l.len() < BOUTONS_MAX && !l.iter().any(|b| b == nom) { l.push(nom.into()) } }

    pub fn vues_du_programme(&self) -> [(&'static str, V); 5] {
        let (a, vide) = (&self.atelier, V::Dico(vec![]));
        [("boutons", a.boutons.iter().map(|b| b.into()).collect::<Vec<V>>().into()), ("prog", a.ctx.is_some().into()), ("prog_pause", a.ctx.as_ref().is_some_and(|c| c.pause).into()),
            ("debug", a.debogage.as_ref().map_or(vide.clone(), |d| dico! { "paused" => d.pause, "step" => d.pas })), ("dbg", a.ctx.as_ref().map_or(vide, |c| c.vue(&self.perso.id)))]
    }

    fn ctx(&mut self) -> &mut Programme { self.atelier.ctx.as_mut().expect("programme lancé") }

    // ------------------------------------------------------------ les événements

    /// Il se passe quelque chose : les piles « quand... » de son programme partent. « de » : le numéro de celui qui en est la cause.
    pub fn signaler(&mut self, quoi: &str, de: Option<Id>) {
        let temps = self.atelier.temps;
        let Some(c) = &self.atelier.ctx else { return };
        let code = c.code.clone();
        let Some(l) = code.chapeaux.get(quoi) else { return };
        if c.derniers.get(quoi).is_some_and(|x| crate::monde::avant(temps, x + REPOS)) { return }
        self.ctx().derniers.insert(quoi.into(), temps);
        for h in l { self.interrompre(h, de) }
    }

    fn interrompre(&mut self, h: &Chapeau, de: Option<Id>) {
        let faisait = (!matches!(self.but, But::Rien)).then_some((self.but, self.du_programme));
        let c = self.ctx();
        if c.fils.iter().any(|f| f.numero == h.numero && f.evenement) { return }   // pas d'interruption sans fin
        if let Some(de) = de { c.message_de = de as f64 }
        if c.tache.is_none() && !c.evenement_en_cours() { c.tache = faisait }
        c.lancer(h, true);
    }

    pub fn cliquer_sur_un_bouton(&mut self, cx: &Scene, b: &str) {
        let Some(c) = &self.atelier.ctx else { return };
        let code = c.code.clone();
        let nom = propre(debut(b, 16)).to_lowercase();
        for h in code.chapeaux.get("ev_button").into_iter().flatten() { if self.etiquette(cx, &mut Fil::default(), h.tete.get("b")).to_lowercase() == nom { self.interrompre(h, None) } }
    }

    /// « Quand ma vie passe sous n % » : au passage sous le seuil.
    fn surveiller(&mut self, cx: &Scene, quoi: &str, x: f64, jauge: &str) {
        let code = self.ctx().code.clone();
        for h in code.chapeaux.get(quoi).into_iter().flatten() {
            let sa_jauge = h.tete.mot("jg");
            if !jauge.is_empty() && if sa_jauge.is_empty() { "vie" } else { sa_jauge } != jauge { continue }
            let bas = x < self.nombre(cx, &mut Fil::default(), h.tete.get("n"));
            let c = self.ctx();
            let deja = c.bas.contains(&h.numero);
            if bas && !deja { c.bas.push(h.numero); self.interrompre(h, None) } else if !bas && deja { c.bas.retain(|n| *n != h.numero) }
        }
    }

    /// L'ordre donné à la main est fini : le programme reprend.
    pub fn reprendre_apres_un_ordre(&mut self, temps: f64) {
        if !matches!(self.but, But::Rien) || !self.atelier.ctx.as_ref().is_some_and(|c| c.pause) { return }
        self.ctx().pause = false;
        self.ecrire(&m("prog.action_manuelle_terminee_mon", &[]), "info", temps);
        self.signaler("ev_manual", None);
    }

    // ------------------------------------------------------------ un pas (RpgVM.tick, BlockVM.run_ctx)

    pub fn suivre_son_programme(&mut self, cx: &Scene, sortie: &mut Sortie) {
        let Some(c) = &self.atelier.ctx else { return };
        if self.moi.mort && !c.code.chapeaux.contains_key("ev_dead") { return }
        let (vie, mana) = (pour_cent(self.moi.vie, self.moi.vie_max), pour_cent(self.mana, self.mana_max()));
        for (quoi, x, jauge) in [("ev_hp_low", vie, "vie"), ("ev_hp_low", mana, "mana"), ("ev_mp_low", mana, "")] { self.surveiller(cx, quoi, x, jauge) }
        self.reprendre_apres_un_ordre(cx.temps);
        if self.ctx().pause { return }

        let mut permis = BRIQUES;
        if let Some(d) = self.atelier.debogage.as_mut().filter(|d| d.pause) {   // pas à pas
            if d.pas <= 0 { return }
            (permis, d.pas) = (1, d.pas - 1);
        }
        let (mut fait, evenement, mut finis) = (0, self.ctx().evenement_en_cours(), vec![]);
        for i in 0..self.ctx().fils.len() {
            let f = &mut self.ctx().fils[i];
            if evenement && !f.evenement { continue }   // un événement passe d'abord : le reste attend
            // Pendant qu'il tourne, sa place dit encore que cet événement est en cours.
            let mut f = replace(f, Fil { numero: f.numero, evenement: f.evenement, ..Fil::default() });
            fait += self.derouler(cx, &mut f, (permis - fait).max(1), sortie);
            if f.pile.is_empty() { finis.push(i) }
            self.ctx().fils[i] = f;
            if fait >= permis { break }
        }
        let c = self.ctx();
        for i in finis.into_iter().rev() { c.fils.remove(i); }
        if evenement && !c.evenement_en_cours() && let Some((but, du_programme)) = c.tache.take() { self.reprendre_sa_tache(cx, but, du_programme) }
    }

    /// Après un événement, il reprend ce qu'il faisait, si c'est encore possible.
    fn reprendre_sa_tache(&mut self, cx: &Scene, but: But, du_programme: bool) {
        if self.moi.mort || !matches!(self.but, But::Rien) { return }
        if let But::Attaquer(id) = but && cx.monstres.get(id).map(|x| x.moi.mort).or_else(|| cx.foule.get(id).map(|j| j.mort)).or_else(|| cx.foule.transport(id).map(|_| false)).unwrap_or(true) { return }
        self.vouloir(but);
        self.du_programme = du_programme;
    }

    /// Une pile avance jusqu'à ce qu'elle attende, qu'une boucle ait fait un tour, ou qu'elle ait assez travaillé.
    fn derouler(&mut self, cx: &Scene, f: &mut Fil, permis: i32, sortie: &mut Sortie) -> i32 {
        if let Some(a) = f.attend.take() && let Some(a) = self.attendre(cx, f, a, sortie) { f.attend = Some(a); return 1 }
        let mut fait = 0;
        while fait < permis {
            let Some(e) = f.pile.last_mut() else { return fait };
            if e.i >= e.l.len() {
                let encore = match &mut e.k {
                    Cadre::Repeter(n) => { *n -= 1; *n > 0 }
                    Cadre::Toujours => true,
                    Cadre::Jusqua(ou) => { let (l, i) = ou.clone(); !self.vrai(cx, f, l[i].get("cond")) }
                    Cadre::PourChaque { reste, v } => match reste.next() { Some(x) => { let v = v.clone(); self.ctx().mettre(&v, x); true } None => false },
                    Cadre::Objets { reste, avant } => {
                        fait += 1;
                        let suivant = reste.find(|uid| self.perso.case_du_numero(*uid).is_some());
                        f.objet = suivant.or(*avant);
                        if suivant.is_some() { e.i = 0 } else { f.pile.pop(); }
                        continue;
                    }
                    Cadre::Suite | Cadre::Appel(_) => false,
                };
                if !encore { f.pile.pop(); continue }
                if let Some(e) = f.pile.last_mut() { e.i = 0 }
                return fait + 1;
            }
            let (l, i) = (e.l.clone(), e.i);
            let b = &l[i];
            if b.arret && f.arret != b.id {
                self.atelier.debogage = Some(Debogage { pause: true, pas: 0 });
                f.arret = b.id;
                self.ecrire(&m("prog.point_d_arret", &[&cx.s.regles.briques.texte(b)]), "warn", cx.temps);
                return fait + 1;
            }
            (e.i, f.arret, f.cur, fait) = (i + 1, 0, b.id, fait + 1);
            if !self.executer(cx, f, &l, i, sortie) || f.attend.is_some() { return fait }
        }
        fait
    }

    /// Rend l'attente si elle n'est pas finie.
    fn attendre(&mut self, cx: &Scene, f: &mut Fil, a: Attente, sortie: &mut Sortie) -> Option<Attente> {
        match a {
            Attente::Temps(x) => (x - DT > 0.0).then_some(Attente::Temps(x - DT)),
            Attente::Jusqua((l, i)) => (!self.vrai(cx, f, l[i].get("cond"))).then_some(Attente::Jusqua((l, i))),
            Attente::Tache => (!self.moi.mort && !matches!(self.but, But::Rien)).then_some(Attente::Tache),
            Attente::Retour => (!self.moi.mort && self.retour > 0.0).then_some(Attente::Retour),
            Attente::Potion(id) => {
                if self.moi.mort { return None }
                if self.boit_encore(cx.temps) { return Some(Attente::Potion(id)) }
                if let Some(i) = self.perso.trouver(&id) { self.commander(cx, dico! { "k" => "use", "i" => i as i64 }, sortie); }
                None
            }
        }
    }

    /// Une brique (BlockVM._exec). Faux : elle rend la main jusqu'au prochain pas.
    fn executer(&mut self, cx: &Scene, f: &mut Fil, l: &Arc<[Bloc]>, i: usize, sortie: &mut Sortie) -> bool {
        let b = &l[i];
        let etage = |l: &Arc<[Bloc]>, k: Cadre| Etage { l: l.clone(), i: 0, k };
        match b.t.as_str() {
            "wait" => f.attend = Some(Attente::Temps(self.nombre(cx, f, b.get("n")).max(0.0))),
            "wait_until" => if !self.vrai(cx, f, b.get("cond")) { f.attend = Some(Attente::Jusqua((l.clone(), i))) },
            "repeat" => { let n = self.nombre(cx, f, b.get("n")) as i64; if n > 0 && !b.c.is_empty() { f.pile.push(etage(&b.c, Cadre::Repeter(n))) } }
            "forever" => { if b.c.is_empty() { return false } f.pile.push(etage(&b.c, Cadre::Toujours)) }
            "until" => if !self.vrai(cx, f, b.get("cond")) { f.pile.push(etage(&b.c, Cadre::Jusqua((l.clone(), i)))) },
            "if" => if self.vrai(cx, f, b.get("cond")) { f.pile.push(etage(&b.c, Cadre::Suite)) },
            "if_else" => { let suite = if self.vrai(cx, f, b.get("cond")) { &b.c } else { &b.e }; f.pile.push(etage(suite, Cadre::Suite)) }
            "for_each" => {
                let mut reste = self.ctx().liste(b.mot("l")).cloned().unwrap_or_default().into_iter();
                if let Some(x) = reste.next() { let v = b.mot("v"); self.ctx().mettre(v, x); f.pile.push(etage(&b.c, Cadre::PourChaque { reste, v: v.into() })) }
            }
            "print" => { let x = self.texte(cx, f, b.get("s")); self.ecrire(&x, "info", cx.temps) }
            "set_var" => { let x = self.valeur(cx, f, b.get("n")); self.ctx().mettre(b.mot("v"), x) }
            "change_var" => { let v = b.mot("v"); let x = self.ctx().vars.get(v).map_or(0.0, Val::nombre) + self.nombre(cx, f, b.get("n")); self.ctx().mettre(v, x.into()) }
            "list_add" => { self.ctx().liste(b.mot("l")); let x = self.valeur(cx, f, b.get("s")); if let Some(l) = self.ctx().liste(b.mot("l")).filter(|l| l.len() < LISTE_MAX) { l.push(x) } }
            "list_del" => { self.ctx().liste(b.mot("l")); let i = self.nombre(cx, f, b.get("n")) as i64 - 1; if let Some(l) = self.ctx().liste(b.mot("l")).filter(|l| i >= 0 && i < l.len() as i64) { l.remove(i as usize); } }
            "list_clear" => if let Some(l) = self.ctx().liste(b.mot("l")) { l.clear() },
            "list_set" => {
                self.ctx().liste(b.mot("l"));
                let i = self.nombre(cx, f, b.get("n")) as i64 - 1;
                if !self.ctx().liste(b.mot("l")).is_some_and(|l| i >= 0 && i < l.len() as i64) { return true }
                let x = self.valeur(cx, f, b.get("s"));
                if let Some(case) = self.ctx().liste(b.mot("l")).and_then(|l| l.get_mut(i as usize)) { *case = x }
            }
            "call" => {
                let nom = self.valeur(cx, f, b.get("fn")).nom();
                let Some(suite) = self.ctx().code.fonctions.get(&nom).cloned() else { self.ecrire(&m("prog.la_fonction_n_existe_pas", &[&nom]), "error", cx.temps); return true };
                if f.pile.iter().filter(|e| matches!(e.k, Cadre::Appel(_))).count() >= APPELS_MAX { self.ecrire(&m("prog.trop_d_appels_de_fonctions", &[&nom]), "error", cx.temps); return false }
                let valeurs = ["a1", "a2", "a3", "a4"].map(|k| self.valeur(cx, f, b.get(k)));
                f.pile.push(etage(&suite, Cadre::Appel(valeurs)));
            }
            "ret" => { let x = self.valeur(cx, f, b.get("n")); self.ctx().resultat = x; while let Some(e) = f.pile.pop() { if matches!(e.k, Cadre::Appel(_)) { break } } }
            "g_each" => {
                let mut reste = self.numeros_du_tri(&cx.s.regles, b).into_iter();
                if !b.c.is_empty() && let Some(x) = reste.next() { let avant = f.objet.replace(x); f.pile.push(etage(&b.c, Cadre::Objets { reste, avant })) }
            }
            _ => return match self.agir_par_programme(cx, f, b, sortie) {
                Suite::Continuer => true,
                Suite::Ceder => false,
                Suite::Inconnue => { self.ecrire(&m("prog.ce_bloc_ne_marche_pas_dans", &[&cx.s.regles.briques.texte(b)]), "warn", cx.temps); true }
            },
        }
        true
    }

    // ------------------------------------------------------------ les valeurs (BlockVM._val, _cond, _rep)

    pub fn valeur(&mut self, cx: &Scene, f: &mut Fil, v: &Case) -> Val {
        match v {
            Case::Vide => 0.0.into(),
            Case::Bloc(b) => self.calculer(cx, f, b),
            Case::Mot(x) => x.nombre.map(Val::Nombre).or_else(|| self.atelier.ctx.as_ref()?.vars.get(&x.propre).cloned()).unwrap_or_else(|| Val::Texte(x.propre.clone())),
        }
    }
    pub fn nombre(&mut self, cx: &Scene, f: &mut Fil, v: &Case) -> f64 { if let Case::Mot(x) = v && let Some(x) = x.nombre { x } else { self.valeur(cx, f, v).nombre() } }
    pub fn texte(&mut self, cx: &Scene, f: &mut Fil, v: &Case) -> String { let x = self.valeur(cx, f, v).lisible(); if x.len() > 120 { debut(&x, 120).into() } else { x } }
    pub fn vrai(&mut self, cx: &Scene, f: &mut Fil, v: &Case) -> bool { if let Case::Bloc(b) = v { self.calculer(cx, f, b).vrai() } else { false } }
    /// Un nom écrit dans une case : tel quel, même si une variable porte ce nom.
    pub fn etiquette(&mut self, cx: &Scene, f: &mut Fil, v: &Case) -> String { match v { Case::Bloc(b) => self.calculer(cx, f, b).nom(), Case::Mot(x) => debut(&x.propre, 30).into(), Case::Vide => "<null>".into() } }

    fn calculer(&mut self, cx: &Scene, f: &mut Fil, b: &Bloc) -> Val {
        let (a, z) = (b.get("a"), b.get("b"));
        let t = &cx.s.regles.textes;
        match b.t.as_str() {
            "lt" => (self.comparer(cx, f, b) < 0).into(),
            "gt" => (self.comparer(cx, f, b) > 0).into(),
            "eq" => (self.comparer(cx, f, b) == 0).into(),
            "and" => (self.vrai(cx, f, a) && self.vrai(cx, f, z)).into(),
            "or" => (self.vrai(cx, f, a) || self.vrai(cx, f, z)).into(),
            "not" => (!self.vrai(cx, f, a)).into(),
            "add" => (self.nombre(cx, f, a) + self.nombre(cx, f, z)).into(),
            "sub" => (self.nombre(cx, f, a) - self.nombre(cx, f, z)).into(),
            "mul" => (self.nombre(cx, f, a) * self.nombre(cx, f, z)).into(),
            "div" => { let d = self.nombre(cx, f, z); if d.abs() < 1e-9 { 0.0.into() } else { (self.nombre(cx, f, a) / d).into() } }
            "join" => { let x = self.texte(cx, f, a) + &self.texte(cx, f, z); debut(&x, 200).into() }
            "var" => self.ctx().vars.get(b.mot("v")).cloned().unwrap_or(0.0.into()),
            "list" => self.ctx().liste(b.mot("l")).map_or(String::new(), |l| l.iter().map(Val::lisible).collect::<Vec<_>>().join(" ")).into(),
            "item" => { self.ctx().liste(b.mot("l")); let i = self.nombre(cx, f, a) as i64 - 1; self.ctx().liste(b.mot("l")).and_then(|l| l.get(usize::try_from(i).ok()?).cloned()).unwrap_or("".into()) }
            "len" => (self.ctx().liste(b.mot("l")).map_or(0, |l| l.len()) as i64).into(),
            "str_has" => { let x = self.texte(cx, f, a); t.contient(&x, &self.texte(cx, f, z)).into() }
            "str_len" => (t.lire(&self.texte(cx, f, a), &self.langue).chars().count() as i64).into(),
            "str_letter" => { let x = self.texte(cx, f, a); let i = self.nombre(cx, f, z) as i64 - 1; usize::try_from(i).ok().and_then(|i| t.lire(&x, &self.langue).chars().nth(i)).map_or(String::new(), String::from).into() }
            "has" => {
                let x = self.valeur(cx, f, a);
                let pareil = |y: &Val| if let (Val::Nombre(x), Val::Nombre(y)) = (&x, y) { (x - y).abs() < 1e-9 } else { t.pareil(&x.brut(), &y.brut()) };
                self.ctx().liste(b.mot("l")).is_some_and(|l| l.iter().any(pareil)).into()
            }
            "msg_val" => 0.0.into(),   // les personnages ne s'envoient pas de messages
            "msg_from" => self.ctx().message_de.into(),
            "arg1" | "arg2" | "arg3" | "arg4" => { let i = (b.t.as_bytes()[3] - b'1') as usize; f.pile.iter().rev().find_map(|e| if let Cadre::Appel(l) = &e.k { Some(l[i].clone()) } else { None }).unwrap_or(0.0.into()) }
            "fn_result" => self.ctx().resultat.clone(),
            _ => self.capter(cx, f, b).unwrap_or(0.0.into()),
        }
    }

    fn comparer(&mut self, cx: &Scene, f: &mut Fil, b: &Bloc) -> i32 {
        let (a, z) = (self.valeur(cx, f, b.get("a")), self.valeur(cx, f, b.get("b")));
        if let (Some(x), Some(y)) = (a.si_nombre(), z.si_nombre()) { return if (x - y).abs() < 1e-9 { 0 } else if x < y { -1 } else { 1 } }
        let (t, a, z) = (&cx.s.regles.textes, a.brut(), z.brut());
        if t.pareil(&a, &z) { return 0 }
        if t.lire(&a, &self.langue).to_lowercase() < t.lire(&z, &self.langue).to_lowercase() { -1 } else { 1 }
    }

    // ------------------------------------------------------------ le bilan (RpgWorld.noter)

    pub fn noter(&mut self, quoi: &str, combien: i64) { if combien > 0 && let Some(b) = &mut self.atelier.bilan { match b.n.get_mut(quoi) { Some(x) => *x += combien, None => { b.n.insert(quoi.into(), combien); } } } }
    pub fn noter_un_objet(&mut self, o: &crate::perso::Objet, combien: i64) {
        self.noter("objets", combien);
        self.noter(&format!("ob:{}", o.id), combien);
        if o.rar >= 1 { self.noter("sceaux", combien) }
    }
    fn temps_du_bilan(&self, temps: f64) -> f64 { self.atelier.bilan.as_ref().map_or(0.0, |b| (temps - b.depuis).max(0.0)) }
    pub fn bilan(&self, quoi: &str, temps: f64) -> f64 { if quoi == "minutes" { (self.temps_du_bilan(temps) / 60.0 + 1e-9).floor() } else { self.atelier.bilan.as_ref().and_then(|b| b.n.get(quoi)).copied().unwrap_or(0) as f64 } }
    pub fn bilan_par_heure(&self, quoi: &str, temps: f64) -> f64 { (self.bilan(quoi, temps) / (self.temps_du_bilan(temps) / 3600.0).max(1.0 / 60.0)).round() }
    pub fn ecrire_le_bilan(&mut self, temps: f64) {
        for (code, l) in [("prog.bilan_1", &["minutes", "monstres", "ko"][..]), ("prog.bilan_2", &["xp", "/xp", "niveaux", "sp"]), ("prog.bilan_3", &["or", "/or", "depense"]), ("prog.bilan_4", &["objets", "sceaux"])] {
            let l: Vec<String> = l.iter().map(|k| k.strip_prefix('/').map_or_else(|| self.bilan(k, temps), |k| self.bilan_par_heure(k, temps)).to_string()).collect();
            self.ecrire(&m(code, &l.iter().map(String::as_str).collect::<Vec<_>>()), "ok", temps);
        }
    }

    /// Un ordre de son programme : les mêmes règles que la souris. Faux : refusé.
    pub fn commander(&mut self, cx: &Scene, c: V, sortie: &mut Sortie) -> bool {
        if self.moi.mort && c.get("k").texte() != "respawn" { return false }
        if a_plusieurs(&c) { sortie.ordres.push((self.moi.id, c)); return true }   // le monde le fera juste après
        self.source_programme = true;
        let fait = self.ordonner(cx, &c, sortie);
        self.source_programme = false;
        self.conclure(fait, cx.temps)
    }
}
