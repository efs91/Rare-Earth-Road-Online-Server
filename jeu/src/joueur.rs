//! Un joueur dans le monde : ses ordres, sa marche, ses coups, ce qu'il subit, et ce que son jeu reçoit.
use crate::{catalogue::{Catalogue, Genre, Metier, Variante}, chemin::{Point, TUILE, case_de}, combat::{Action, Attaque, COUP_MAX, Combattant, Element, Etat, Hasard, Issue, Quoi, Suite, TEMPS_ACTION, Valeurs, effet_du_coup, toucher},
    marche::{Avance, Marche, Marcheur}, monde::{avant, Attelage, Contexte, DT, Lien, Places, Scene, Socle, Sortie, VersJoueur, Ville, Vu, place_en_ville}, monstres::{SEMES, VersMonstre, fins}, objets::{Refus, VraisDes}, commerce::Demande, familiers::Familier, transports::Transport,
    perso::{Force, Perso, xp_du_niveau}, pnj::PRES_D_UN_PNJ, groupes::{Demandes, refus}, etals::Visite, programme::Atelier, quetes::{CHOSES, Cours, Sorte}, registre::Garde, sac::Journal, suivi::Cadeau, regles::{Regles, n, t}, vue::{Effet, Fiche, Id, Ligne, Secteur, dixieme}};
use bytes::Bytes;
use commun::{carte::Carte, dico, langue::m, lien::message, liste, ticket::maintenant, variant::V};
use serde_json::Value;
use std::{collections::HashMap, mem::take};
use tokio::sync::mpsc;

const SUIVRE_PERDU: f32 = 1500.0;
/// Distance pour ramasser un objet (pixels).
const RAMASSER: f32 = 32.0;
const USURE_VUE: u64 = 50;         // pas : 5 s

#[derive(Clone, Copy, PartialEq)]
pub enum But { Rien, Aller(Point), Suivre(Id), Attaquer(Id), Ramasser(Id), Parler(Id), /** Aller s'asseoir sur son transport. */ Monter, /** « lance » : le geste est parti, il n'y a plus qu'à le finir. */ Lancer { s: usize, cible: Id, lance: bool } }

/// Ce que tous les jeux regardent à la fin d'un pas.
pub struct Decor<'a> { pub s: &'a Socle, pub secteurs: &'a HashMap<u32, Secteur>, pub villes: &'a [Ville], pub demande: &'a Demande, pub temps: f64 }

pub struct Joueur {
    pub perso: Box<Perso>,
    pub moi: Combattant,
    force: Force,
    pub valeurs: Valeurs,
    pub mana: f64,
    /// Le numéro du cheval qu'il monte ; 0 : à pied.
    pub cheval: i64,
    pub familier: Option<Box<Familier>>,
    pub transport: Option<Box<Transport>>,
    /// Heure du dernier coup reçu.
    pub attaque_a: f64,
    /// Personne ne l'attaque jusque-là.
    pub protege: f64,
    /// Heure où part son parchemin de retour, et celui du repaire ; 0 : pas lancé.
    pub retour: f64,
    pub depart: f64,
    pub alerte: u8,
    pub pres_du_receleur: bool,
    /// Numéro de sa morphologie 3D.
    pub morpho: i64,
    pub but: But,
    pub marche: Marche,
    /// Le dernier monstre visé.
    pub cible: Id,
    pub ville: Option<usize>,
    /// Un gardien est là : le contenu de son coffre part dans sa fiche, une page à la fois.
    gardien: bool,
    pub page_du_coffre: i64,
    /// Son équipement s'est usé depuis la dernière fiche.
    pub usure: bool,
    pub journal: Journal,
    /// Il joue en 3D : ses coups portent quand le geste touche. En 2D, tout est immédiat.
    pub en_3d: bool,
    /// Le geste en cours, tel que les jeux l'attendent, et le dessin de la compétence.
    pub geste: V,
    pub dessin: String,
    alterne: bool,
    /// Compétences demandées pendant un geste ; vrai : par son programme.
    pub attend: Vec<(usize, Id, bool)>,
    /// Compétence -> heure où elle est prête.
    pub recharges: Vec<(usize, f64)>,
    potion_a: f64,
    pub recus: Vec<V>,
    pub langue: String,
    pub lien: Lien,
    /// Secteurs déjà envoyés, et la fiche déjà envoyée.
    pub vus: Vec<u32>,
    fiche: Fiche,
    /// Le personnage a changé : refaire la partie lourde de la fiche.
    pub change: bool,
    pub a_sauver: bool,
    /// Un niveau, une compétence, un objet jeté : à sauvegarder tout de suite.
    pub urgent: bool,
    /// Les cadeaux du site de suivi reçus depuis la dernière sauvegarde : écrits avec lui.
    pub cadeaux: Vec<Cadeau>,
    /// L'heure où il est entré dans le monde.
    pub entre: u64,
    messages: Vec<V>,
    numero_message: i64,
    dernier: (String, f64),
    /// Ce qui est dans le monde pour ses quêtes.
    pub cours: Vec<Cours>,
    pub numero_de_chose: Id,
    pub suivi_a_refaire: bool,
    /// Ce qui le lie aux autres. C'est le monde qui le change, jamais lui.
    pub groupe: Id,
    pub full: bool,
    pub duel: Id,
    pub en_echange: bool,
    pub demandes: Demandes,
    /// Le nom de sa guilde.
    pub guilde: String,
    pub guilde_a_montrer: bool,
    pub attend_une_guilde: bool,
    /// Un maître de guilde est là : ce qui est dans la guilde part dans sa fiche, une page du coffre à la fois.
    pub maitre: bool,
    pub page_de_guilde: usize,
    /// Il regarde le marché : ce qu'il y cherche.
    pub au_marche: Option<Box<Visite>>,
    pub marche_a_montrer: bool,
    pub atelier: Atelier,
    /// L'ordre qu'il suit vient de son programme.
    pub du_programme: bool,
    /// C'est son programme qui parle, pas la souris.
    pub source_programme: bool,
    /// Il vient d'entrer : son programme démarre au prochain pas.
    pub nouveau_venu: bool,
    /// Les noms des programmes gardés sur son compte.
    pub programmes_gardes: Vec<String>,
    /// Ce qu'il dit, et jusqu'à quand.
    pub bulle: (String, f64),
    /// Ce qu'il n'a pas réussi à atteindre : son programme n'y retourne pas tout de suite.
    pub injoignables: Vec<(Id, f64)>,
    /// Qui l'a frappé, et quand.
    pub coups_de: Coups,
    pub derniere_ligne: (String, f64),
}

/// Qui a frappé un joueur ou un transport, et quand.
#[derive(Default)]
pub struct Coups(Vec<(Id, f64)>);
impl Coups {
    pub fn noter(&mut self, de: Id, temps: f64) {
        if self.0.len() > 20 { self.0.clear() }
        match self.0.iter_mut().find(|x| x.0 == de) { Some(x) => x.1 = temps, None => self.0.push((de, temps)) }
    }
    pub fn recents(&self, temps: f64) -> Vec<Id> { self.0.iter().filter(|x| avant(temps, x.1 + 3.0)).map(|x| x.0).collect() }
}

impl Joueur {
    pub fn nouveau(r: &Regles, villes: &[Ville], id: Id, mut perso: Box<Perso>, pos: Point, langue: String, lien: Lien) -> Self {
        let force = perso.calculer(r);
        let mut moi = Combattant::new(id, perso.niveau, pos);
        moi.vie_max = force.vie_max;
        moi.vie = if perso.vie <= 0.0 { force.vie_max } else { perso.vie.min(force.vie_max) };
        let mana = if perso.mana < 0.0 { force.mana_max } else { perso.mana.min(force.mana_max) };
        perso.pos = vec![];
        Self {
            moi, mana, valeurs: Valeurs::from(&force.stats), cheval: perso.autres.get("a_cheval").map_or(0, |c| n(&c["n"], 0.0) as i64), familier: None, transport: None, attaque_a: -1000.0, protege: 0.0, retour: 0.0, depart: 0.0, alerte: 0, pres_du_receleur: false, morpho: perso.numero_du_corps(),
            but: But::Rien, marche: Marche::default(), cible: 0, ville: villes.iter().position(|v| v.contient(pos)), gardien: false, page_du_coffre: 0, usure: false, journal: Journal::default(), en_3d: false, geste: liste![], dessin: String::new(), alterne: false,
            attend: vec![], recharges: vec![], potion_a: 0.0, recus: vec![], langue, lien, vus: vec![], fiche: Fiche::default(), change: true, a_sauver: true, urgent: false, cadeaux: vec![], entre: maintenant(), messages: vec![],
            numero_message: 0, dernier: (String::new(), -99.0), cours: vec![], numero_de_chose: 0, suivi_a_refaire: true, groupe: 0, full: false, duel: 0, en_echange: false, demandes: Demandes::default(),
            guilde: String::new(), guilde_a_montrer: false, attend_une_guilde: false, maitre: false, page_de_guilde: 0, au_marche: None, marche_a_montrer: false, force, perso, atelier: Atelier::default(), du_programme: false, source_programme: false, nouveau_venu: false, programmes_gardes: vec![], bulle: (String::new(), 0.0), injoignables: vec![], coups_de: Coups::default(), derniere_ligne: (String::new(), -99.0),
        }
    }

    /// Pour le familier d'un ami qui partage tout : a-t-il de la place ?
    fn places_a_partager(&self, r: &Regles) -> Places {
        if self.perso.places_libres(r) > 0 { return Places::Oui }
        Places::Piles(self.perso.inv.iter().flatten().filter(|o| o.q < r.pile(&o.id)).map(|o| o.id.clone()).collect())
    }

    pub fn vu(&self, c: &Carte, r: &Regles, temps: f64) -> Vu {
        let (x, y) = case_de(c, self.moi.pos);
        let attelage = self.transport.as_ref().map(|t| { let (x, y) = case_de(c, t.moi.pos); Attelage { id: t.moi.id, nom: self.nom_du_transport(r), pos: t.moi.pos, en_ville: c.en_ville(x, y), vie: t.moi.vie, vie_max: t.moi.vie_max, etats: t.moi.etats.clone(), attaquants: t.coups_de.recents(temps) } });
        Vu { id: self.moi.id, perso: self.perso.id.clone(), pos: self.moi.pos, nom: self.perso.nom.clone(), niveau: self.moi.niveau, mort: self.moi.mort, en_ville: c.en_ville(x, y), en_3d: self.en_3d, etats: self.moi.etats.clone(), groupe: self.groupe, full: self.full,
            vie: self.moi.vie, vie_max: self.moi.vie_max, fait: self.metier(), attaquants: self.coups_de.recents(temps), metier: self.en_tenue(), protege: temps < self.protege, attelage, places: if self.full { self.places_a_partager(r) } else { Places::Non } }
    }

    pub fn dire(&mut self, texte: &str, genre: &str, temps: f64) {
        // Pas de répétition : un programme peut redemander la même chose dix fois par seconde.
        if self.dernier.0 == texte && temps - self.dernier.1 < 3.0 { return }
        self.dernier = (texte.into(), temps);
        self.ecrire(texte, genre, temps);
    }
    /// Une ligne de son journal, sans répéter la précédente.
    pub fn ecrire(&mut self, texte: &str, genre: &str, temps: f64) {
        if self.derniere_ligne.0 == texte && temps - self.derniere_ligne.1 < 3.0 { return }
        self.derniere_ligne = (texte.into(), temps);
        self.numero_message += 1;
        self.messages.push(liste![self.numero_message, texte, genre, temps]);
    }

    #[cfg(test)]
    pub fn dits(&self) -> &[V] { &self.messages }

    pub fn evenement(&mut self, e: V, temps: f64) {
        self.derniere_ligne = (String::new(), temps);
        self.numero_message += 1;
        self.messages.push(liste![self.numero_message, "", "event", temps, e]);
    }

    /// « Tu es entré » : la taille du monde, la carte dessinée et le programme du personnage.
    pub fn bonjour(&mut self, s: &Socle) {
        let programme = self.perso.autres.get("programmes").and_then(|p| p.get(self.programme_actif())).map_or(liste![], V::from);
        let info = dico! { "w" => s.carte.largeur, "h" => s.carte.hauteur, "tile" => TUILE as i32, "sector" => s.carte.secteur,
            "horloge" => std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()),
            "grandes_routes" => V::Octets(s.atlas.clone()), "villes_interieurs" => true, "villes_quartiers" => true, "wid" => "main", "cid" => &self.perso.id, "prog" => programme };
        let _ = self.lien.sortie.try_send(vec![message("s_rpg_joined", [info])]);
    }

    /// Son jeu a tout perdu : tout lui renvoyer.
    pub fn tout_renvoyer(&mut self) {
        (self.vus, self.change, self.au_marche) = (vec![], true, None);
        self.fiche.oublier();
    }

    /// Il continue de jouer depuis une autre connexion. Son nouveau jeu dira lui-même s'il est en 3D.
    pub fn reprendre(&mut self, s: &Socle, langue: String, lien: Lien) {
        let _ = self.lien.sortie.try_send(vec![message("s_replaced", [])]);
        (self.lien, self.langue, self.en_3d, self.entre) = (lien, langue, false, maintenant());
        self.tout_renvoyer();
        self.bonjour(s);
    }

    /// Le personnage tel qu'il est maintenant, pour la base, et ce qu'il a fait de ses objets.
    pub fn a_garder(&mut self) -> Garde {
        let p = &mut self.perso;
        let dixieme = |x: f32| (x as f64 * 10.0).round() / 10.0;
        (p.pos, p.vie, p.mana) = (vec![dixieme(self.moi.pos.x), dixieme(self.moi.pos.y)], self.moi.vie, self.mana);
        p.version += 1;
        (self.a_sauver, self.urgent) = (false, false);
        Garde { perso: Perso::clone(p), journal: self.journal.vider(), cadeaux: std::mem::take(&mut self.cadeaux) }
    }

    /// Niveau, points, équipement ou compétence : ses caractéristiques changent.
    pub fn recalculer(&mut self, r: &Regles) {
        self.force = self.perso.calculer(r);
        self.valeurs = Valeurs::from(&self.force.stats);
        (self.moi.niveau, self.moi.vie_max) = (self.perso.niveau, self.force.vie_max);
        (self.moi.vie, self.mana) = (self.moi.vie.min(self.force.vie_max), self.mana.min(self.force.mana_max));
        (self.change, self.a_sauver, self.urgent) = (true, true, true);
    }

    pub fn arme(&self) -> &str { &self.force.stats.arme }
    pub fn vouloir(&mut self, but: But) { (self.but, self.du_programme) = (but, self.source_programme); self.marche.oublier() }
    pub fn mana_max(&self) -> f64 { self.force.mana_max }
    pub fn boit_encore(&self, temps: f64) -> bool { avant(temps, self.potion_a) }
    /// Il renonce, et dit pourquoi.
    pub fn abandonner(&mut self, pourquoi: &str, temps: f64) { self.vouloir(But::Rien); self.dire(pourquoi, "warn", temps) }

    // ------------------------------------------------------------ ses ordres

    /// Un ordre venu de son jeu.
    pub fn obeir(&mut self, cx: &Scene, c: &V, sortie: &mut Sortie) {
        self.atelier.temps = cx.temps;
        let k = c.get("k").texte();
        match k {   // toujours possibles, même K.O.
            "vue_3d" => return self.arriver_en_3d(&cx.s.regles, cx.temps),
            "prog_set" => {
                self.garder_ce_programme(cx.s.regles.briques.nettoyer(&c.get("prog").json(), &cx.s.regles.textes));
                if self.atelier.ctx.is_some() { self.charger_le_programme(cx) }
                return;
            }
            "prog_run" => return self.marche_ou_arret(cx, c.get("on").vrai(true)),
            "debug" => return self.deboguer(c.get("op").texte()),
            _ if self.moi.mort && !matches!(k, "respawn" | "corps") => return,
            // Il prend la main : son programme attend la fin de cette action.
            "move" | "attack" | "pickup" | "talk" | "skill" | "cart_ride" => if let Some(p) = &mut self.atelier.ctx { p.pause = true },
            _ => {}
        }
        let fait = self.ordonner(cx, c, sortie);
        self.conclure(fait, cx.temps);
    }
    /// Refusé : il dit pourquoi (sauf une compétence en recharge : ça encombre le combat), et son programme l'apprend.
    pub fn conclure(&mut self, fait: Refus, temps: f64) -> bool {
        self.atelier.temps = temps;
        if let Err(pourquoi) = &fait {
            if !pourquoi.is_empty() { self.dire(pourquoi, "warn", temps) }
            self.signaler("ev_failed", None);
        }
        fait.is_ok()
    }

    pub fn ordonner(&mut self, cx: &Scene, c: &V, sortie: &mut Sortie) -> Refus {
        let (r, temps, k) = (&cx.s.regles, cx.temps, c.get("k").texte());
        let id = c.get("t").ent().and_then(|x| Id::try_from(x).ok()).unwrap_or(0);
        match k {
            "respawn" if !self.moi.mort => return refus("jeu.je_ne_suis_pas_k_o"),
            "respawn" => self.revenir(cx),
            "button" => { if self.atelier.ctx.is_none() { return refus("jeu.mon_programme_est_arrete_le") } self.cliquer_sur_un_bouton(cx, c.get("b").texte()) }
            "move" => if let (Some(x), Some(y)) = (c.get("x").reel(), c.get("y").reel()) { self.vouloir(But::Aller(Point::new(x as f32, y as f32))) },
            "stop" => self.vouloir(But::Rien),
            "follow" => match cx.foule.get(id).filter(|j| j.id != self.moi.id && !j.mort) {
                Some(j) => { self.vouloir(But::Suivre(id)); self.dire(&m("jeu.je_suis", &[&j.nom]), "info", temps) }
                None => return refus("jeu.il_faut_choisir_un_autre"),
            },
            "attack" => {
                let fait = self.pourquoi_pas(cx, id).and_then(|()| self.arme_cassee(r)).and_then(|()| if cx.monstres.get(id).is_some_and(|x| self.tous_deux_en_ville(cx, x.moi.pos)) { Err(m("jeu.on_ne_se_bat_pas_en_ville", &[])) } else { Ok(()) });
                fait?;
                self.descendre();
                self.vouloir(But::Attaquer(id));
            }
            "pickup" => if self.au_sol(cx, id).is_some() { self.vouloir(But::Ramasser(id)) } else { return refus("jeu.il_n_y_a_rien_a_ramasser") },
            "talk" if self.compagnon(id).is_some() => { self.vouloir(But::Rien); self.parler_a_un_compagnon(id, temps) }
            "talk" => match cx.pnjs.get(id).or_else(|| cx.pnjs.nomme(c.get("npc").texte())) {
                Some(p) => self.vouloir(But::Parler(p.id)),
                None => return refus("jeu.je_ne_trouve_pas_ce_personnage"),
            },
            "skill" => return self.demander(cx, c.get("s").texte(), id, sortie),
            "mastery_up" => return self.monter_la_maitrise(r, c.get("a").texte(), temps),
            "learn" => return self.apprendre(cx, c.get("s").texte(), sortie),
            "stat" => {
                let (nombre, p) = (c.get("n").ent().unwrap_or(1).clamp(1, 100), &mut self.perso);
                let stat = match c.get("s").texte() { "str" => &mut p.force, "int" => &mut p.intelligence, _ => return refus("jeu.je_ne_connais_que_str_et_int") };
                if p.points < nombre { return refus("jeu.je_n_ai_pas_assez_de_points") }
                (*stat, p.points) = (*stat + nombre, p.points - nombre);
                self.recalculer(r);
            }
            "use" => return self.utiliser(cx, c.get("i").ent().unwrap_or(-1), c.get("s").texte(), sortie),
            "quest_accept" => return self.accepter_une_quete(cx, c.get("q").texte()),
            "quest_done" => return self.valider_une_quete(cx, c.get("q").texte(), sortie),
            "quest_drop" => self.abandonner_une_quete(cx, c.get("q").texte(), sortie),
            "quest_choix" => return self.choisir(cx, c.get("q").texte(), c.get("c"), sortie),
            "hotbar" => if self.perso.changer_la_barre(c.get("b")) { (self.change, self.a_sauver) = (true, true) },
            "corps" => return self.choisir_son_corps(r, c.get("corps"), temps),
            _ => match self.manier(cx, c, &mut VraisDes, sortie).or_else(|| self.commercer(cx, c, sortie)) { None => self.pas_encore(temps), Some(fait) => return fait },
        }
        Ok(())
    }

    fn pas_encore(&mut self, temps: f64) {
        let t = if self.langue == "en" { "Not available yet on the new server." } else { "Pas encore disponible sur le nouveau serveur." };
        self.dire(t, "warn", temps)
    }

    fn utiliser(&mut self, cx: &Scene, i: i64, choix: &str, sortie: &mut Sortie) -> Refus {
        let (r, temps, case) = (&cx.s.regles, cx.temps, i);
        let i = self.perso.case_ou_refus(i)?;
        let d = r.objet(self.perso.inv[i].as_ref().map_or("", |o| &o.id));
        let au_dessus = self.moi.pos.plus(Point::new(0.0, -20.0), 1.0);
        match t(&d["type"]) {
            "potion" => {
                if crate::monde::avant(temps, self.potion_a) { return Err(m("jeu.j_ai_deja_bu_une_potion_il", &[])) }
                let (valeur, bas, soin) = (n(&d["valeur"], 0.0), self.moi.vie < self.moi.vie_max * 0.4, d["effet"] == "vie");
                let genre = self.perso.inv[i].as_ref().map_or(String::new(), |o| o.id.clone());
                if d["effet"] == "vie" {
                    self.moi.vie = self.moi.vie_max.min(self.moi.vie + valeur);
                    sortie.effets.push(Effet::new(au_dessus, format!("+{}", valeur as i64), "heal"));
                } else {
                    self.mana = self.force.mana_max.min(self.mana + valeur);
                    sortie.effets.push(Effet::new(au_dessus, m("jeu.mana", &[&(valeur as i64).to_string()]), "mana"));
                }
                self.potion_a = temps + n(&d["recharge"], 1.0);
                self.prendre(r, i, 1);
                if self.source_programme && soin && bas { self.progresser(cx, Sorte::PotionProgramme, sortie) }
                if self.perso.trouver(&genre).is_none() { self.signaler("ev_no_potion", None) }
            }
            "pilule" => {
                let force = n(&d["force"], 20.0);
                let (mut soignes, mut raccourcis) = (vec![], vec![]);
                for q in crate::combat::MAUVAIS {
                    let Some(e) = self.moi.etats.0.iter_mut().find(|e| e.quoi == q && e.mauvais()) else { continue };
                    let nom = if q == Quoi::Vitesse { m("jeu.ralenti", &[]) } else { q.etiquette() };
                    if e.niveau as f64 <= force { self.moi.etats.retirer(q); soignes.push(nom) } else { e.fin = temps + (e.fin - temps) * 0.5; raccourcis.push(nom) }
                }
                if soignes.is_empty() && raccourcis.is_empty() { return Err(m("jeu.je_n_ai_aucun_mauvais_effet_a", &[])) }
                self.prendre(r, i, 1);
                sortie.effets.push(Effet::new(au_dessus, m(if raccourcis.is_empty() { "jeu.soigne" } else { "jeu.pilule" }, &[]), "heal"));
                if !soignes.is_empty() { self.dire(&m("jeu.la_pilule_soigne", &[&soignes.join(", ")]), "ok", temps) }
                if !raccourcis.is_empty() { self.dire(&m("jeu.trop_fort_pour_cette_pilule_l", &[&raccourcis.join(", ")]), "warn", temps) }
            }
            "arme" | "armure" | "bijou" => { self.perso.equiper(r, case, "")?; self.recalculer(r) }
            "parchemin" if d["effet"] == "resurrection" => return Err(m("jeu.ce_parchemin_sert_a_ressusciter", &[])),
            "parchemin" if d["a_la_main"] == true => self.lire_a_la_main(cx, i, t(&d["effet"]), choix)?,
            "parchemin" => self.lire_un_parchemin(cx, t(&d["effet"]))?,
            "monture" => self.monter(cx, t(&d["monture"]))?,
            "transport" => self.sortir_un_transport(cx, i)?,
            "familier" => self.siffler(cx, t(&d["familier"]))?,
            _ => return Err(m("jeu.je_ne_peux_pas_utiliser_ca", &[])),
        }
        Ok(())
    }

    // ------------------------------------------------------------ un pas

    pub fn avancer(&mut self, cx: &Scene, sortie: &mut Sortie) {
        // Un ordre est arrivé entre deux pas : il compte dès la fin du pas d'avant.
        let avant = Scene { cx: Contexte { temps: cx.temps - DT, ..cx.cx }, ..*cx };
        if take(&mut self.nouveau_venu) { self.commencer_en_entrant(&avant) }
        for c in take(&mut self.recus) { self.obeir(&avant, &c, sortie) }
        self.atelier.temps = cx.temps;
        self.suivre_son_programme(cx, sortie);
        if cx.pas.is_multiple_of(5) {
            self.ville = cx.villes.iter().position(|v| v.contient(self.moi.pos));
            let gardien = cx.pnjs.gardien_en_vue(&cx.s.carte, self.moi.pos);
            if gardien != self.gardien { (self.gardien, self.change) = (gardien, true) }
            let maitre = cx.pnjs.maitre_en_vue(&cx.s.carte, self.moi.pos);
            self.pres_du_receleur = self.perso.transport.is_some() && self.a_cote_d_un(cx, |p| p.receleur, "").is_ok();
            if maitre != self.maitre { (self.maitre, self.guilde_a_montrer) = (maitre, true) }
            if self.au_marche.is_some() && !cx.pnjs.marche_en_vue(&cx.s.carte, self.moi.pos) { self.quitter_le_marche() }
        }
        self.passage_des_quetes(cx, sortie);
        if cx.pas.is_multiple_of(USURE_VUE) && take(&mut self.usure) { self.change = true }
        self.vivre(cx, sortie);
        self.reprendre_apres_un_ordre(cx.temps);
        self.promener_les_compagnons(cx);
        self.promener_le_familier(cx, sortie);
        self.conduire(cx, sortie);
    }

    fn vivre(&mut self, cx: &Scene, sortie: &mut Sortie) {
        let temps = cx.temps;
        self.subir_le_temps(cx, sortie);
        self.moi.retenir_le_geste(temps);
        while let Some(p) = self.moi.arrivee(temps) { self.suite(cx, p, sortie) }
        if self.moi.mort { return }
        self.moi.attente = (self.moi.attente - DT).max(0.0);
        self.attendre_les_parchemins(cx, sortie);
        if self.moi.etats.fige() { return }
        if cx.pas.is_multiple_of(20) && let Some(v) = self.ville.map(|i| &cx.villes[i]) && self.perso.ville_retour != v.id {
            (self.perso.ville_retour, self.a_sauver) = (v.id.clone(), true);
            self.dire(&m("jeu.j_arrive_a", &[&v.label]), "ok", temps);
        }
        self.se_reposer(cx);
        if temps < self.moi.occupe { return }   // le geste va à son bout avant la suite
        while !self.attend.is_empty() {
            let (s, cible, prog) = self.attend.remove(0);
            self.moi.prog = prog || self.du_programme;
            let _ = self.lancer_sur(cx, s, cible, sortie);
            if temps < self.moi.occupe { return }
        }
        self.agir(cx, sortie);
        if self.moi.bouge_a == temps { self.a_sauver = true }
    }

    fn agir(&mut self, cx: &Scene, sortie: &mut Sortie) {
        let temps = cx.temps;
        match self.but {
            But::Rien => {}
            But::Aller(p) => if self.marcher(cx, p, 4.0, Marcheur::JoueurPresse) { self.vouloir(But::Rien) },
            But::Suivre(id) => match cx.foule.get(id) {
                Some(j) if !j.mort && j.pos.loin(self.moi.pos) <= SUIVRE_PERDU => if self.moi.pos.loin(j.pos) > 70.0 { self.marcher(cx, j.pos, 48.0, Marcheur::Joueur); } else { self.marche.pause() },
                autre => { let nom = autre.map_or(m("jeu.ce_joueur", &[]), |j| j.nom.clone()); self.abandonner(&m("jeu.j_ai_perdu_de_vue", &[&nom]), temps) }
            },
            But::Attaquer(id) => match self.ennemi(cx, id) {
                Some(p) => match self.arme_cassee(&cx.s.regles) { Ok(()) => { self.cible = id; self.combattre(cx, id, p, sortie) } Err(pourquoi) => self.abandonner(&pourquoi, temps) },
                None => self.vouloir(But::Rien),
            },
            But::Ramasser(id) => match self.au_sol(cx, id) {
                Some(p) => if self.marcher(cx, p, RAMASSER, Marcheur::JoueurPresse) {
                    self.vouloir(But::Rien);
                    if id >= CHOSES { self.ramasser_une_chose(cx, id, sortie) } else { sortie.ramasses.push((self.moi.id, id, false)) }
                },
                None => self.abandonner(&m("jeu.l_objet_n_est_plus_la", &[]), temps),
            },
            But::Parler(id) => {
                let Some(p) = cx.pnjs.get(id) else { return self.vouloir(But::Rien) };
                let assez = if p.joignable(&cx.s.carte, self.moi.pos) { PRES_D_UN_PNJ - 20.0 } else { 4.0 };
                if self.marcher(cx, p.pos, assez, Marcheur::JoueurPresse) && p.joignable(&cx.s.carte, self.moi.pos) {
                    self.vouloir(But::Rien);
                    let mots = self.parler(cx, &p.qui, sortie);
                    sortie.bulles.push((id, self.bulle_du_pnj(&cx.s.regles, &p.qui)));
                    self.evenement(dico! { "k" => "npc", "npc" => &p.qui, "id" => id, "mots" => mots }, temps);
                }
            }
            But::Monter => {
                let Some(p) = self.transport.as_ref().map(|t| t.moi.pos) else { return self.abandonner(&m("jeu.je_n_ai_plus_de_transport", &[]), temps) };
                if self.marcher(cx, p, 45.0, Marcheur::JoueurPresse) { self.vouloir(But::Rien); if let Some(t) = &mut self.transport { t.assis = true } }
            }
            But::Lancer { lance: true, .. } => self.vouloir(But::Rien),
            But::Lancer { s, cible, .. } => {
                let Some(p) = self.ennemi(cx, cible) else { return self.abandonner(&m("jeu.ma_cible_a_disparu", &[]), temps) };
                let portee = self.portee(&cx.s.regles.c.competences[s]);
                if self.moi.pos.loin(p) > portee + 10.0 { self.marcher(cx, p, portee - 4.0, Marcheur::JoueurPresse); return }
                self.marche.pause();
                if self.moi.attente > 0.0 { return }
                self.moi.prog = self.du_programme;
                match self.lancer(cx, s, cible, p, sortie) {
                    Ok(()) if temps < self.moi.occupe => self.but = But::Lancer { s, cible, lance: true },
                    Ok(()) => self.vouloir(But::Rien),
                    Err(pourquoi) => self.abandonner(&pourquoi, temps),
                }
            }
        }
    }

    /// Un pas vers p. S'il ne peut pas y aller, il abandonne ce qu'il faisait.
    fn marcher(&mut self, cx: &Contexte, p: Point, arrive: f32, qui: Marcheur) -> bool {
        let vitesse = self.vitesse(&cx.s.regles);
        match self.marche.avancer(cx, &mut self.moi, vitesse, p, arrive, qui) {
            Avance::Arrive => true,
            Avance::EnRoute => false,
            Avance::Abandon(pourquoi) => { self.laisser_tomber(cx.temps); self.abandonner(&m(pourquoi, &[]), cx.temps); false }
        }
    }

    /// Ce qu'il visait est hors d'atteinte : son programme n'y retourne pas avant 30 secondes.
    fn laisser_tomber(&mut self, temps: f64) {
        let (But::Attaquer(id) | But::Ramasser(id) | But::Suivre(id) | But::Parler(id) | But::Lancer { cible: id, .. }) = self.but else { return };
        self.injoignables.retain(|x| x.0 != id && temps < x.1);
        self.injoignables.push((id, temps + 30.0));
    }

    pub fn vitesse(&self, r: &Regles) -> f64 {
        if self.assis() { return self.vitesse_du_transport(r) }
        self.force.vitesse * self.vitesse_du_cheval(r) * (1.0 + self.moi.etats.ralenti()).max(0.2)
    }

    fn se_reposer(&mut self, cx: &Contexte) {
        let st = &cx.s.regles.c.stats;
        if cx.temps - self.moi.combat_a <= st.delai_hors_combat { return }
        let (x, y) = case_de(&cx.s.carte, self.moi.pos);
        let ici = if cx.s.carte.en_ville(x, y) { 3.0 } else { 1.0 };
        self.moi.vie = self.moi.vie_max.min(self.moi.vie + self.moi.vie_max * st.regen_vie * DT * ici);
        self.mana = self.force.mana_max.min(self.mana + self.force.mana_max * st.regen_mana * DT * ici);
        if self.cheval > 0 && st.regen_mana > 0.0 && cx.pas.is_multiple_of(10) {
            let (vie, max) = self.vie_du_cheval(&cx.s.regles);
            let vie = vie + max * st.regen_mana * DT * 10.0 * ici;
            self.noter_la_vie_du_cheval(if vie >= max { -1.0 } else { vie });
        }
    }

    /// Fin des effets, poison, brûlure et régénération.
    fn subir_le_temps(&mut self, cx: &Contexte, sortie: &mut Sortie) {
        self.recharges.retain(|(_, fin)| *fin > cx.temps);
        if self.moi.etats.0.is_empty() { return }
        for e in self.moi.finis(cx.temps) {
            if e.quoi != Quoi::Resiste { self.dire(&m("jeu.effet_termine", &[&e.quoi.etiquette()]), "info", cx.temps) }
        }
        for (quoi, perte, _) in self.moi.pertes(cx.pas, |_| 1.0) {
            // Le poison ne met pas K.O.
            let perte = perte.min((self.moi.vie - 1.0).max(0.0));
            self.moi.vie -= perte;
            sortie.effets.push(Effet::new(self.moi.pos, (perte as i64).to_string(), if quoi == Quoi::Brulure { "burn" } else { "hit" }));
        }
        if cx.pas.is_multiple_of(10) && let Some(e) = self.moi.etats.get(Quoi::Regen) { self.moi.vie = self.moi.vie_max.min(self.moi.vie + self.moi.vie_max * e.valeur) }
    }

    // ------------------------------------------------------------ ses coups

    /// Pourquoi il ne peut pas frapper celui-là : un monstre debout, son adversaire en duel, un ennemi de métier ou son transport.
    pub fn pourquoi_pas(&self, cx: &Scene, id: Id) -> Refus {
        let personne = || Err(m("jeu.il_n_y_a_pas_de_monstre", &[]));
        // Très loin d'un coup : il s'est téléporté.
        let ici = |p: Point| if p.loin(self.moi.pos) < SEMES { Ok(()) } else { personne() };
        if let Some(j) = cx.foule.get(id).filter(|j| !j.mort) { return if self.duel == id { Ok(()) } else { self.peut_attaquer(cx, j, &j.nom).and_then(|()| ici(j.pos)) } }
        if let Some((j, x)) = cx.foule.transport(id) { return self.peut_attaquer_un_transport(cx, j, x).and_then(|()| ici(x.pos)) }
        if cx.monstres.get(id).is_some_and(|x| !x.moi.mort) { Ok(()) } else { personne() }
    }
    /// Où est celui qu'il peut frapper.
    pub fn ennemi(&self, cx: &Scene, id: Id) -> Option<Point> {
        if let Some(x) = cx.monstres.get(id) { return (!x.moi.mort).then_some(x.moi.pos) }
        self.pourquoi_pas(cx, id).ok()?;
        cx.foule.get(id).map(|j| j.pos).or_else(|| cx.foule.transport(id).map(|(_, x)| x.pos))
    }
    pub fn tous_deux_en_ville(&self, cx: &Contexte, p: Point) -> bool { let (x, y) = case_de(&cx.s.carte, p); cx.s.carte.en_ville(x, y) && self.en_ville(&cx.s.carte) }
    /// Ce qu'il peut ramasser : au sol pour tous, ou pour lui seul.
    fn au_sol(&self, cx: &Scene, id: Id) -> Option<Point> { if id >= CHOSES { self.chose(id).map(|x| x.pos) } else { cx.sol.get(id).map(|x| x.pos) } }

    fn combattre(&mut self, cx: &Scene, id: Id, p: Point, sortie: &mut Sortie) {
        let v = self.valeurs.avec(&cx.s.regles.c, &self.moi.etats);
        let portee = v.portee as f32 + 14.0;
        if self.moi.pos.loin(p) > portee { self.marcher(cx, p, portee - 6.0, Marcheur::JoueurPresse); return }
        self.marche.pause();
        if self.moi.attente > 0.0 { return self.moi.regarder(p) }
        self.moi.attente = v.cadence;
        self.moi.prog = self.du_programme;
        self.moi.agir(Action::Attaque, p, cx.temps);
        (self.dessin, self.geste) = (String::new(), liste![]);
        // Un coup simple n'est magique qu'avec un bâton ou un sceptre.
        let mag = if self.force.stats.coup_magique { v.mag } else { 0.0 };
        if !self.en_3d { return self.frapper(cx, id, v.phys, mag, 0.0, None, sortie) }
        let (nom, quand) = self.choisir_geste(&cx.s.regles.c, None);
        let vol = self.vol(p, None, cx);
        self.geste = liste![nom, id, (vol * 100.0).round() / 100.0];
        self.moi.prevoir(cx.temps, quand[0], vol, Suite::Coup { cible: id, phys: v.phys, mag, lent: 0.0, element: None });
    }

    /// Le nom de son geste, et quand porte chacun de ses coups.
    pub fn choisir_geste(&mut self, c: &Catalogue, s: Option<usize>) -> (String, Vec<f64>) {
        let g = &c.gestes;
        let arme = Some(self.force.stats.arme.as_str()).filter(|a| !a.is_empty()).unwrap_or("mains");
        let nom = match s {
            None => {
                self.alterne = !self.alterne;
                if arme == "arc" { "coup_arc".into() } else { format!("coup_{arme}_{}", if self.alterne { 1 } else { 2 }) }
            }
            Some(s) => { let sid = c.competences.get_index(s).expect("compétence").0; Some(format!("{sid}@{arme}")).filter(|n| g.heros.contains_key(n)).unwrap_or_else(|| sid.clone()) }
        };
        if self.cheval > 0 || self.assis() {   // en selle, des gestes simples
            let sort = s.filter(|_| self.moi.action != Action::Attaque).map(|s| c.competences[s].genre);
            let genre = match sort { None => arme, Some(Genre::Zone) => "sort_zone", Some(_) if arme == "baton" => "sort_baton", Some(_) => "sort" };
            return (nom, vec![g.selle.get(genre).copied().unwrap_or(0.4)]);
        }
        let quand = g.heros.get(&nom).filter(|l| !l.is_empty()).cloned().unwrap_or_else(|| vec![0.4]);
        (nom, quand)
    }

    pub fn touchable(&self, cx: &Scene, id: Id) -> bool { self.ennemi(cx, id).is_some_and(|p| p.loin(self.moi.pos) <= COUP_MAX) }

    /// Le coup arrive : il part vers sa cible, s'il est encore possible.
    #[allow(clippy::too_many_arguments)]
    pub fn frapper(&mut self, cx: &Scene, cible: Id, phys: f64, mag: f64, lent: f64, element: Option<Element>, sortie: &mut Sortie) {
        if !self.touchable(cx, cible) { return }
        let v = self.valeurs.avec(&cx.s.regles.c, &self.moi.etats);
        self.moi.combat_a = cx.temps;
        let impregne = self.moi.etats.get(Quoi::Impregnation).and_then(|e| Some((e.element?, e.valeur * (v.mag + v.int * 0.8 + self.moi.niveau as f64 * 3.0))));
        let (duel, joueur, convoi) = (cible == self.duel, cx.foule.get(cible), cx.foule.transport(cible));
        // Un chasseur frappe plus fort les voleurs et les bandits d'un convoi.
        let chasse = self.en_tenue() == Some(Metier::Chasseur) && !duel && (joueur.is_some_and(|j| j.metier == Some(Metier::Voleur)) || cx.monstres.get(cible).is_some_and(|x| x.est_un_bandit()));
        let attaque = Attaque {
            de: self.moi.id, pos: self.moi.pos, niveau: self.moi.niveau, joueur: true, duel, en_plus: if chasse { self.bonus_de_metier(&cx.s.regles) } else { 0.0 }, phys, mag, lent, element, taux: v.taux, critique: v.critique, impregne, etat_x: None,
            oeil: self.passif(&cx.s.regles, "oeil_aigle", Quoi::Critique), fleche: self.arme() == "arc", cale: self.en_3d, prog: self.moi.prog };
        if joueur.is_some() { sortie.vers_joueurs.push((cible, VersJoueur::Coup(attaque))) }
        else if let Some((j, _)) = convoi { sortie.vers_joueurs.push((j.id, VersJoueur::CoupTransport { a: attaque, nom: self.perso.nom.clone() })) }
        else { sortie.vers_monstres.push((cible, VersMonstre::Coup(attaque))) }
    }

    /// Ce qu'ajoute une compétence toujours active, bonus du moment compris.
    fn passif(&self, r: &Regles, id: &str, quoi: Quoi) -> f64 {
        let (Some(rang), Some(d)) = (self.perso.competences.get(id), r.c.competences.get(id)) else { return 0.0 };
        d.bonus * r.c.progression.effet_du_rang(*rang) * (1.0 + self.moi.etats.get(quoi).map_or(0.0, |e| e.valeur))
    }

    // ------------------------------------------------------------ ce qui lui arrive

    pub fn recevoir(&mut self, cx: &Contexte, v: VersJoueur, sortie: &mut Sortie, h: Hasard) {
        match v {
            VersJoueur::Victoire { id, espece, variante, part, groupe, de_lui, fatal } => {
                if de_lui {
                    self.compter("monstres");
                    self.noter("monstres", 1);
                    self.noter(&format!("mo:{}", cx.s.regles.c.especes.get_index(espece).map_or("", |(k, _)| k)), 1);
                }
                self.victoire(&cx.s.regles, espece, variante, part, groupe, cx.temps, sortie);
                self.battu(cx, espece, variante, sortie);
                if fatal.is_some_and(|prog| prog || self.du_programme) { self.progresser(cx, Sorte::TuerProgramme, sortie) }
                if de_lui { self.signaler("ev_kill", Some(id)) }
            }
            VersJoueur::Repere(id) => self.signaler("ev_spotted", Some(id)),
            VersJoueur::Vague { q, e } => self.vague_d_un_ami(cx, q, e, sortie),
            VersJoueur::ArmeUsee => self.user_son_arme(&cx.s.regles, cx.temps),
            VersJoueur::Touche { arme } => { self.protege = 0.0; if arme { self.user_son_arme(&cx.s.regles, cx.temps) } }
            VersJoueur::Dire { texte, genre } => self.dire(&texte, genre, cx.temps),
            VersJoueur::Bandit { niveau } => if self.en_tenue() == Some(Metier::Chasseur) { self.gagner_des_points(&cx.s.regles, niveau * 10, cx.temps, sortie) },
            VersJoueur::KO { nom, niveau, voleur } => {
                self.dire(&m("jeu.j_ai_mis_k_o", &[&nom]), "ok", cx.temps);
                if voleur && self.metier() == Some(Metier::Chasseur) { self.gagner_des_points(&cx.s.regles, 50 * niveau, cx.temps, sortie) }
            }
            VersJoueur::CoupTransport { a, nom } => self.on_frappe_mon_transport(cx, &a, &nom, sortie, h),
            VersJoueur::EtatTransport(e) => self.affaiblir_mon_transport(e),
            _ if self.moi.mort => {}
            VersJoueur::Coup(a) if a.duel => self.encaisser_en_duel(cx, &a, sortie, h),
            VersJoueur::Coup(a) => self.encaisser(cx, &a, sortie, h),
            VersJoueur::Etat(mut e) => if cx.foule.get(e.de).is_some_and(|j| self.en_guerre_avec(j)) {
                if e.quoi == Quoi::Poison { e.valeur *= 1.0 - self.valeurs.poison / 100.0 }
                self.moi.etats.poser(e)
            },
            VersJoueur::Soin(x) => self.soigner(x, sortie),
            VersJoueur::Bonus { etat, de } => {
                let Some(d) = etat.don.as_ref().map(|(s, _)| &cx.s.regles.c.competences[*s]) else { return };
                self.moi.etats.poser(etat);
                self.dire(&m("jeu.buff_recu", &[&de, &d.label, &d.desc, &(d.duree as i64).to_string()]), "ok", cx.temps);
            }
        }
    }

    pub fn soigner(&mut self, x: f64, sortie: &mut Sortie) {
        self.moi.vie = self.moi.vie_max.min(self.moi.vie + x);
        sortie.effets.push(Effet::new(self.moi.pos.plus(Point::new(0.0, -20.0), 1.0), format!("+{}", x as i64), "heal"));
    }

    fn encaisser(&mut self, cx: &Contexte, a: &Attaque, sortie: &mut Sortie, h: Hasard) {
        let (r, temps, id) = (&cx.s.regles, cx.temps, self.moi.id);
        (self.moi.combat_a, self.attaque_a) = (temps, temps);
        self.coups_de.noter(a.de, temps);
        let d = self.valeurs.avec(&r.c, &self.moi.etats);
        let issue = toucher(&r.c, a, &d, self.passif(r, "pas_chasseur", Quoi::Esquive), None, h);
        let mut effet = effet_du_coup(a, id, self.moi.pos, &issue, true);
        if issue == (Issue::Esquive { de_justesse: true }) { sortie.effets.push(Effet::sort("pas_chasseur", String::new(), self.moi.pos, self.moi.pos, id)) }
        let Issue::Touche { degats, oeil, .. } = issue else { if a.joueur { self.moi.ralentir(a, &d, temps) } return sortie.effets.push(effet) };
        if oeil { sortie.effets.push(Effet::sort("oeil_aigle", String::new(), a.pos, a.pos, a.de)) }
        self.moi.touche_a = temps;
        let en_selle = self.cheval > 0;
        if a.joueur { sortie.vers_joueurs.push((a.de, VersJoueur::Touche { arme: !en_selle })) }
        if en_selle {   // à cheval, c'est le cheval qui prend le coup
            effet.genre = "hit";
            sortie.effets.push(effet);
            self.blesser_le_cheval(r, degats, temps, sortie);
            self.signaler("ev_attacked", Some(a.de));
        } else {
            self.moi.vie -= degats;
            let impregne = a.impregne.filter(|_| a.phys > 0.0).map(|(e, _)| (e, r.c.etats.impregnation));
            if let Some((e, x)) = a.etat_x.or(impregne) { self.subir(r, a, &d, e, x, degats, temps, sortie, h) }
            sortie.effets.push(effet);
            let pieces = self.perso.eq.len();
            if pieces > 0 { self.user(r, ((h() * pieces as f64) as usize).min(pieces - 1), 0.03, temps) }
            self.signaler("ev_attacked", Some(a.de));
            if self.moi.vie <= 0.0 { return self.tomber(cx, a, sortie) }
        }
        // L'élément d'une compétence, puis son ralentissement.
        if !a.joueur { return }
        if let Some(e) = a.element { self.subir(r, a, &d, e, 1.0, degats, temps, sortie, h) }
        self.moi.ralentir(a, &d, temps);
    }

    /// L'état anormal que laisse un coup, si la chance s'en mêle.
    #[allow(clippy::too_many_arguments)]
    fn subir(&mut self, r: &Regles, a: &Attaque, d: &Valeurs, e: Element, x: f64, degats: f64, temps: f64, sortie: &mut Sortie, h: Hasard) {
        let Some((effet, pris)) = self.moi.subir_etat(&r.c, a, e, degats, x, d, None, temps, h) else { return };
        sortie.effets.push(effet);
        let Some(q) = pris else { return };
        if self.moi.etats.fige() { self.marche.pause() }
        self.dire(&m("jeu.etat_subi", &[&r.c.etats.de(e).label, &q.etiquette()]), "warn", temps);
    }

    /// Il tombe, sous les coups d'un monstre ou d'un joueur.
    fn tomber(&mut self, cx: &Contexte, a: &Attaque, sortie: &mut Sortie) {
        let (r, temps) = (&cx.s.regles, cx.temps);
        self.annuler_le_repaire("jeu.je_suis_k_o_le_parchemin_de", temps);
        self.annuler_le_retour("jeu.je_suis_k_o_parchemin_de_retour", temps);
        let Some(j) = cx.foule.get(a.de).filter(|_| a.joueur) else { return self.mourir(r, temps) };
        self.s_effondrer(temps);
        self.ko_de_metier(r, &j.nom, temps);
        self.signaler("ev_dead", None);
        sortie.vers_joueurs.push((a.de, VersJoueur::KO { nom: self.perso.nom.clone(), niveau: self.perso.niveau, voleur: self.metier() == Some(Metier::Voleur) }));
    }

    /// Un coup de son adversaire. Un duel est amical : personne n'est K.O., rien ne s'use, et le cheval n'y est pour rien.
    fn encaisser_en_duel(&mut self, cx: &Contexte, a: &Attaque, sortie: &mut Sortie, h: Hasard) {
        if self.duel != a.de { return }
        let (r, temps, id) = (&cx.s.regles, cx.temps, self.moi.id);
        (self.moi.combat_a, self.attaque_a) = (temps, temps);
        let d = self.valeurs.avec(&r.c, &self.moi.etats);
        let issue = toucher(&r.c, a, &d, self.passif(r, "pas_chasseur", Quoi::Esquive), None, h);
        let mut effet = effet_du_coup(a, id, self.moi.pos, &issue, true);
        match issue {
            Issue::Esquive { de_justesse: true } => sortie.effets.push(Effet::sort("pas_chasseur", String::new(), self.moi.pos, self.moi.pos, id)),
            Issue::Touche { degats, oeil, .. } => {
                if oeil { sortie.effets.push(Effet::sort("oeil_aigle", String::new(), a.pos, a.pos, a.de)) }
                self.moi.touche_a = temps;
                self.moi.vie -= degats;
                (effet.genre, effet.texte) = ("hurt", (degats as i64).to_string());
                if self.moi.vie <= 1.0 { self.moi.vie = 1.0; sortie.duels.push((id, a.de)) }
                if let Some(e) = a.element { self.subir(r, a, &d, e, 1.0, degats, temps, sortie, h) }
            }
            _ => {}
        }
        sortie.effets.push(effet);
        self.moi.ralentir(a, &d, temps);
    }

    pub fn mourir(&mut self, r: &Regles, temps: f64) {
        self.s_effondrer(temps);
        let p = &mut self.perso;
        let perdu = (xp_du_niveau(r, p.niveau_vu()) as f64 * r.c.progression.mort_perte_xp) as i64;
        p.xp = (p.xp - perdu).max(0);
        self.dire(&m("jeu.je_suis_k_o_xp_clique_sur", &[&perdu.to_string()]), "bad", temps);
        self.signaler("ev_dead", None);
    }
    fn s_effondrer(&mut self, temps: f64) {
        self.moi.tomber(temps);
        self.vouloir(But::Rien);
        (self.cible, self.change, self.a_sauver, self.urgent) = (0, true, true, true);
        self.attend.clear();
        self.compter("morts");
        self.noter("ko", 1);
    }
    fn user_son_arme(&mut self, r: &Regles, temps: f64) { if let Some(i) = self.perso.eq.get_index_of("arme") { self.user(r, i, 0.05, temps) } }

    fn compter(&mut self, quoi: &str) {
        let l = self.perso.autres.entry("stats").or_insert_with(|| serde_json::json!({}));
        l[quoi] = (n(&l[quoi], 0.0) as i64 + 1).into();
    }

    /// De retour en ville, avec la moitié de sa vie et de son mana.
    fn revenir(&mut self, cx: &Contexte) {
        self.relever(0.5);
        self.moi.pos = place_en_ville(cx.villes, &self.perso.ville_retour);
        self.signaler("ev_revive", None);
    }
    pub fn relever(&mut self, part: f64) {
        self.moi.mort = false;
        (self.moi.vie, self.mana) = (self.moi.vie_max * part, self.force.mana_max * part);
        self.vouloir(But::Rien);
        (self.change, self.a_sauver) = (true, true);
    }

    // ------------------------------------------------------------ l'expérience

    /// Un monstre est vaincu : sa part de l'expérience, seul ou en groupe.
    #[allow(clippy::too_many_arguments)]
    pub fn victoire(&mut self, r: &Regles, espece: usize, variante: Variante, part: f64, groupe: bool, temps: f64, sortie: &mut Sortie) {
        let (p, e) = (&r.c.progression, &r.c.especes[espece]);
        let vaut = p.xp_monstre(e.niveau) * r.c.variantes[&variante].xp * part * p.ecart_xp(self.moi.niveau, e.niveau);
        let (xp_x, sp_x) = p.retard(self.perso.niveau, self.perso.maitrises.values().copied().max().unwrap_or(0));
        let xp = (vaut * xp_x).round() as i64;
        sortie.effets.push(Effet::new(self.moi.pos.plus(Point::new(0.0, -64.0), 1.0), m("jeu.xp", &[&xp.to_string()]), "xp"));
        self.ecrire(&m(if groupe { "jeu.xp_en_groupe" } else { "jeu.xp_2" }, &[&xp.to_string(), &e.label]), "ok", temps);
        self.gagner(r, xp, self.perso.sp_pour(r, vaut) * sp_x, temps, sortie);
    }

    /// Un monstre donne 1,3 SP par exemple : ce qui dépasse est gardé pour les suivants.
    pub fn gagner(&mut self, r: &Regles, xp: i64, sp: f64, temps: f64, sortie: &mut Sortie) {
        let (p, c) = (&mut self.perso, &r.c.progression);
        let en_tout = p.autres.get("sp_part").map_or(0.0, |x| n(x, 0.0)) + sp;
        let entiers = (en_tout + 0.000001).floor();
        p.autres.insert("sp_part".into(), (en_tout - entiers).max(0.0).into());
        (p.sp, p.xp) = (p.sp + entiers as i64, p.xp + xp);
        (self.change, self.a_sauver) = (true, true);
        self.noter("xp", xp);
        self.noter("sp", entiers as i64);
        if !self.guilde.is_empty() { sortie.xp_guilde.push((self.moi.id, xp)) }
        loop {
            let p = &mut self.perso;
            let besoin = xp_du_niveau(r, p.niveau_vu()).max(1);
            if p.xp < besoin { break }
            p.xp -= besoin;
            // Au-delà du maximum, le niveau est compté et affiché, sans rien donner de plus.
            let en_plus = p.niveau >= c.niveau_max;
            if en_plus { let x = p.niveau_vu() - p.niveau + 1; p.autres.insert("niveaux_plus".into(), x.into()); }
            else { p.niveau += 1; p.points += c.points_par_niveau }
            self.noter("niveaux", 1);
            let p = &self.perso;
            let (niveau, points, vu) = (p.niveau, p.points, p.niveau_vu());
            self.recalculer(r);
            (self.moi.vie, self.mana) = (self.moi.vie_max, self.force.mana_max);
            let bravo = m("jeu.niveau", &[&if vu <= c.niveau_max { vu.to_string() } else { format!("{} ({vu})", c.niveau_max) }]);
            sortie.effets.push(Effet::new(self.moi.pos.plus(Point::new(0.0, -46.0), 1.0), bravo.clone(), "level"));
            self.dire(&if en_plus { bravo } else { m("jeu.niveau_j_ai_points_a_repartir", &[&niveau.to_string(), &points.to_string()]) }, "ok", temps);
            self.signaler("ev_level", None);
        }
    }

    // ------------------------------------------------------------ ce que les jeux reçoivent

    /// Ce que les autres voient de lui (RpgWorld.view, « rows »).
    pub fn ligne(&self, r: &Regles, temps: f64) -> Ligne {
        let (p, c) = (&self.perso, &self.moi);
        let metier = if self.en_tenue().is_some() { p.texte("metier") } else { "" };
        let siege = self.transport.as_ref().filter(|t| t.assis).map_or(0, |t| t.moi.id);
        let agit = temps - c.action_a < TEMPS_ACTION;
        let bonus: Vec<V> = c.etats.0.iter().filter(|e| e.valeur > 0.0).filter_map(|e| e.don.as_ref().map(|(s, de)| liste![r.c.competences.get_index(*s).map_or("", |(k, _)| k), dixieme(e.fin), de])).collect();
        let v = vec![c.id.into(), "pc".into(), "gloupon".into(), dixieme(c.pos.x as f64), dixieme(c.pos.y as f64), dixieme(c.vie), dixieme(c.vie_max),
            p.niveau_vu().into(), c.drapeaux(temps).into(), c.face.into(), if avant(temps, self.bulle.1) { self.bulle.0.as_str() } else { "" }.into(), p.nom.as_str().into(), p.couleur.as_str().into(), "normal".into(), 0.into(),
            dixieme(c.action_a), (c.action as i32).into(), V::Vec2(c.direction.x, c.direction.y), dixieme(c.touche_a), dixieme(c.chute_a),
            p.allure(), if agit { self.dessin.as_str() } else { "" }.into(), metier.into(), siege.into(), if c.mort || siege != 0 { 0 } else { self.cheval }.into(), fins(&c.etats), self.morpho.into(),
            self.guilde.as_str().into(), bonus.into(), if agit { self.geste.clone() } else { liste![] }];
        Ligne { id: c.id, v, corps: p.corps().filter(|_| self.morpho != 0).map(|c| (self.morpho.into(), V::from(&Value::Object(c.clone())))) }
    }

    pub fn envoyer(&mut self, d: &Decor, vus: Vec<u32>, liens: Vec<(&'static str, V)>) {
        let temps = d.temps;
        let mut l: Vec<Bytes> = vus.iter().filter_map(|i| { let s = &d.secteurs[i]; if self.vus.contains(i) { s.suite.clone() } else { s.entier.clone() } }).collect();
        let regardes = if vus != self.vus { V::Ents(vus.iter().map(|s| *s as i32).collect()) } else { V::Nul };
        self.vus = vus;
        let mut valeurs = self.valeurs_de_la_fiche(d);
        valeurs.extend(liens);
        (self.guilde_a_montrer, self.marche_a_montrer) = (false, false);
        let fiche = self.fiche.changements(valeurs);
        l.push(message("p", [dixieme(temps), self.moi.id.into(), fiche, take(&mut self.messages).into(), regardes]));
        if let Err(mpsc::error::TrySendError::Full(_)) = self.lien.sortie.try_send(l) { self.lien.couper.notify_one() }
    }

    /// La fiche (RpgWorld.view, « c »). La partie lourde n'est refaite que si le personnage a changé.
    fn valeurs_de_la_fiche(&mut self, d: &Decor) -> Vec<(&'static str, V)> {
        let (p, r, temps) = (&self.perso, &d.s.regles, d.temps);
        let (but, cible) = match self.but { But::Rien => ("idle", 0), But::Aller(_) => ("move", 0), But::Suivre(id) => ("follow", id), But::Attaquer(id) => ("attack", id), But::Ramasser(id) => ("pickup", id), But::Parler(id) => ("talk", id), But::Monter => ("ride", 0), But::Lancer { cible, .. } => ("skill", cible) };
        let ville = self.ville.map_or("", |i| &d.villes[i].id);
        // Les heures de fin : le jeu compte lui-même le temps qui reste.
        let mut recharges: Vec<(V, V)> = self.recharges.iter().filter_map(|(s, fin)| Some((V::from(r.c.competences.get_index(*s)?.0), dixieme(*fin)))).collect();
        if self.potion_a > temps { recharges.push(("potion".into(), dixieme(self.potion_a))) }
        let effets = self.moi.etats.0.iter().map(|e: &Etat| (e.quoi.nom().into(), liste![(e.valeur * 100.0).round() / 100.0, dixieme(e.fin)])).collect();
        // Au clavier, son jeu le fait avancer à l'écran sans nous attendre : il lui faut sa vitesse, et savoir quand il ne peut pas marcher.
        let vitesse = if self.moi.mort || self.moi.etats.fige() || temps < self.moi.occupe { 0.0 } else { self.vitesse(r) };
        let mut l = vec![("vitesse", dixieme(vitesse)), ("vie", dixieme(self.moi.vie)), ("mana", dixieme(self.mana)), ("ville", ville.into()), ("task", but.into()), ("target", cible.into()), 
            ("retour", dixieme(self.retour)), ("repaire", dixieme(self.depart)), ("protege", if self.protege > temps { dixieme(self.protege) } else { 0.0.into() }),
            ("transport", self.vue_du_transport(r)), ("cours", self.cours_du_jour(r, d.demande, ville)),
            ("dead", self.moi.mort.into()), ("recharges", V::Dico(recharges)), ("buffs", V::Dico(effets))];
        if self.cheval > 0 || self.change { l.push(("cheval", self.vue_du_cheval(r))) }
        if self.change || take(&mut self.suivi_a_refaire) { l.push(("suivi", self.suivi(r))) }
        l.extend(self.vues_du_programme());
        if !take(&mut self.change) { return l }
        let json = |v: serde_json::Result<Value>| v.map_or(V::Nul, |v| V::from(&v));
        let metier = p.texte("metier");
        let quetes = p.quetes.iter().map(|(k, q)| (V::from(k), q.vue())).collect();
        let dispo: Vec<V> = self.quetes_proposees(r).map(|(id, _)| id.into()).collect();
        let pretes: Vec<V> = self.quetes_pretes(r).map(|(id, _)| id.into()).collect();
        let page = if self.page_du_coffre == 0 { Some(&p.stock) } else { p.stock_pages.as_ref().and_then(|l| l.get(self.page_du_coffre as usize - 1)) };
        let (stock, coffre) = if self.gardien { (page.map_or(liste![], |l| json(serde_json::to_value(l))), liste![self.page_du_coffre, p.tailles_du_coffre(r).into_iter().map(V::from).collect::<Vec<_>>()]) } else { (liste![], liste![]) };
        l.extend([
            ("nom", p.nom.as_str().into()), ("couleur", p.couleur.as_str().into()), ("niveau", p.niveau.into()), ("niveau_vu", p.niveau_vu().into()), ("xp", p.xp.into()),
            ("xp_need", xp_du_niveau(r, p.niveau_vu()).into()), ("sp", p.sp.into()), ("str", p.force.into()), ("int", p.intelligence.into()), ("points", p.points.into()), ("or", p.or.into()),
            ("vie_max", self.force.vie_max.into()), ("mana_max", self.force.mana_max.into()), ("st", self.force.stats.vue()),
            ("maitrises", json(serde_json::to_value(&p.maitrises))), ("competences", json(serde_json::to_value(&p.competences))), ("barre", p.barre(r)),
            ("inv", json(serde_json::to_value(&p.inv))), ("eq", json(serde_json::to_value(&p.eq))), ("quetes", V::Dico(quetes)), ("briques", p.briques().into()),
            ("reparation", p.prix_reparation(r).into()), ("metier", metier.into()), ("tenue", self.en_tenue().is_some().into()),
            ("metier_niv", self.niveau_de_metier(r).into()), ("metier_pts", self.points_de_metier().into()), ("metier_suivant", self.prochain_niveau_de_metier(r).into()),
            ("stock", stock), ("coffre", coffre), ("dispo", dispo.into()), ("pretes", pretes.into()), ("choses", self.choses(r)),
            ("fam", self.vue_du_familier(r)),
            ("pause", false.into()), ("control", "libre".into()), ("progs_saves", self.programmes_gardes.iter().map(V::from).collect::<Vec<_>>().into()),
        ]);
        l
    }
}
