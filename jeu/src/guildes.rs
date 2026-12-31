//! Les guildes (rpg_guildes.gd) : création, invitations, niveau, dons de SP, or et coffre partagés. Les chiffres sont dans regles.json (« guilde »).
//! Une guilde et un personnage qui se passent quelque chose sont toujours sauvegardés ensemble.
use crate::{catalogue::entier, groupes::refus, joueur::Joueur, monde::Monde, objets::{Refus, coffre_plein, deplacer_dans_une_page, mettre_au_coffre, occupee}, perso::{Cases, Perso}, quetes::est_objet_de_quete, registre::Rangee, regles::Regles, vue::Id};
use commun::{langue::{brut, m}, liste, variant::V};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{collections::HashMap, time::{SystemTime, UNIX_EPOCH}};

/// Ce qu'un membre a la permission de faire. Un nouveau ne peut rien ; le chef peut toujours tout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Droits {
    pub inviter: bool,
    /// Y mettre et y prendre, objets et or.
    pub coffre: bool,
    /// Donner et retirer ces permissions aux autres.
    pub gerer: bool,
}
impl Droits {
    const TOUS: Self = Self { inviter: true, coffre: true, gerer: true };
    /// Les membres d'avant les permissions (31/12/2026) gardent ce qu'ils pouvaient faire.
    fn d_avant() -> Self { Self { gerer: false, ..Self::TOUS } }
    fn vue(self) -> V { liste![self.inviter, self.coffre, self.gerer] }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Membre {
    pub nom: String,
    #[serde(deserialize_with = "entier")] pub niveau: i64,
    pub points: f64,
    #[serde(deserialize_with = "entier")] pub sp: i64,
    /// Heure de son arrivée.
    pub depuis: f64,
    #[serde(default = "Droits::d_avant")] pub droits: Droits,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Guilde {
    pub id: String,
    pub nom: String,
    pub chef: String,
    #[serde(deserialize_with = "entier")] pub niveau: i64,
    /// Vers le niveau suivant.
    pub points: f64,
    pub cree: f64,
    /// Le prochain numéro d'objet de son coffre.
    #[serde(deserialize_with = "entier")] pub uid: i64,
    pub membres: IndexMap<String, Membre>,
    pub coffre: Vec<Cases>,
    #[serde(rename = "or", default, deserialize_with = "entier")] pub or: i64,
    #[serde(flatten)] autres: Map<String, Value>,
    /// Sauver : tout de suite, ou à la prochaine sauvegarde automatique.
    #[serde(skip)] a_sauver: Option<bool>,
}

#[derive(Default)]
pub struct Guildes { l: IndexMap<String, Guilde>, /** Personnage -> guilde. */ de: HashMap<String, String>, disparues: Vec<String>, prochain: i64 }

pub fn heure() -> f64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()) }
fn regle(r: &Regles, k: &str) -> f64 { r.nombre("guilde", k, 0.0) }
fn niveau_max(r: &Regles) -> i64 { regle(r, "niveau_max") as i64 }
/// Points pour passer du niveau n au suivant.
pub fn besoin(r: &Regles, n: i64) -> i64 { (regle(r, "points_base") * (n as f64).powf(regle(r, "points_exp"))).round() as i64 }
/// Pages du coffre à ce niveau.
fn pages(r: &Regles, niveau: i64) -> i64 { (1 + niveau / regle(r, "niveaux_par_page") as i64).clamp(1, regle(r, "pages_max") as i64) }

/// Le nom demandé, nettoyé ; None s'il ne va pas.
fn nom_propre(r: &Regles, t: &str) -> Option<String> {
    let t = brut(t).split(' ').filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
    let t = t.trim();
    let bon = t.starts_with(char::is_alphanumeric) && t.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '\'' | '’' | '-'));
    (bon && (regle(r, "nom_min") as usize..=regle(r, "nom_max") as usize).contains(&t.chars().count())).then(|| t.to_owned())
}

/// Points de guilde pour 1 SP de ce personnage : le sixième de l'expérience qu'il lui faut pour gagner ce SP en chassant.
fn par_sp(r: &Regles, p: &Perso) -> i64 {
    let sp = p.sp_pour_1_xp(r);
    if sp > 0.0 { ((regle(r, "points_par_sp") / 6.0 / sp).round() as i64).max(1) } else { 1 }
}

impl Guilde {
    pub fn droits(&self, perso: &str) -> Droits { if self.chef == perso { Droits::TOUS } else { self.membres.get(perso).map_or(Droits::default(), |x| x.droits) } }
    /// Peut-il changer les permissions de cet autre membre ? Seul le chef touche à celles d'un membre qui en donne lui-même.
    fn peut_changer(&self, perso: &str, autre: &str) -> bool { autre != self.chef && (perso == self.chef || self.droits(perso).gerer && !self.droits(autre).gerer) }
    fn noter(&mut self, vite: bool) { self.a_sauver = Some(vite || self.a_sauver == Some(true)) }
    fn nb_pages(&self, r: &Regles) -> i64 { pages(r, self.niveau).max(self.coffre.len() as i64) }
    fn page(&mut self, r: &Regles, p: i64) -> &mut Cases {
        let nb = self.nb_pages(r) as usize;
        self.coffre.resize_with(nb, Vec::new);
        &mut self.coffre[(p.max(0) as usize).min(nb - 1)]
    }
    /// Un autre membre a pu bouger les objets depuis mon image ; cle : l'objet que j'ai cru prendre.
    fn a_bouge(&mut self, r: &Regles, p: i64, i: usize, cle: &str) -> bool { !cle.is_empty() && self.page(r, p)[i].as_ref().is_none_or(|o| cle != format!("{}/{}", o.id, o.uid)) }
}

impl Guildes {
    /// « prochain » : le numéro de la prochaine guilde.
    pub fn nouvelles(l: Vec<Guilde>, prochain: i64) -> Self {
        let de = l.iter().flat_map(|g| g.membres.keys().map(|p| (p.clone(), g.id.clone()))).collect();
        Self { l: l.into_iter().map(|g| (g.id.clone(), g)).collect(), de, disparues: vec![], prochain }
    }
    pub fn de(&self, perso: &str) -> Option<&Guilde> { self.l.get(self.de.get(perso)?) }
    fn de_mut(&mut self, perso: &str) -> Option<&mut Guilde> { self.l.get_mut(self.de.get(perso)?) }
    pub fn nom_de(&self, perso: &str) -> &str { self.de(perso).map_or("", |g| &g.nom) }
    #[cfg(test)]
    pub fn tout_permettre(&mut self) { for x in self.l.values_mut().flat_map(|g| g.membres.values_mut()) { x.droits = Droits::TOUS } }
    #[cfg(test)]
    pub fn toutes(&self) -> impl Iterator<Item = &Guilde> { self.l.values() }

    /// Celles à écrire maintenant. « tout » : aussi celles qui pouvaient attendre.
    pub fn a_garder(&mut self, tout: bool) -> Vec<Rangee> {
        let mut l: Vec<_> = std::mem::take(&mut self.disparues).into_iter().map(|id| Rangee { table: "guildes", id, donnees: None }).collect();
        l.extend(self.l.values_mut().filter(|g| g.a_sauver.is_some_and(|vite| vite || tout)).map(|g| { g.a_sauver = None; Rangee { table: "guildes", id: g.id.clone(), donnees: Some(json!(g).to_string()) } }));
        l
    }

    /// Un personnage supprimé n'est plus dans sa guilde. Renvoie celle qu'il laisse, et le nouveau chef s'il l'était.
    pub fn oublier(&mut self, perso: &str) -> Option<(String, String, Option<String>)> {
        let id = self.de.remove(perso)?;
        let g = self.l.get_mut(&id)?;
        let nom = g.membres.shift_remove(perso).map_or(String::new(), |x| x.nom);
        if g.membres.is_empty() { self.l.shift_remove(&id); self.disparues.push(id); return None }
        let mut chef = None;
        if g.chef == perso && let Some((id, x)) = g.membres.iter().min_by(|a, b| a.1.depuis.total_cmp(&b.1.depuis)) { chef = Some(x.nom.clone()); g.chef = id.clone() }
        g.noter(true);
        Some((id, nom, chef))
    }
}

impl Monde {
    pub(crate) fn supprimer_de_sa_guilde(&mut self, perso: &str) {
        let Some((id, nom, chef)) = self.guildes.oublier(perso) else { return };
        self.dire_a_la_guilde(&id, "jeu.guilde_parti", &[&nom], "info");
        if let Some(chef) = chef { self.dire_a_la_guilde(&id, "jeu.guilde_chef", &[&chef], "ok") }
    }

    /// Une phrase à tous ses membres connectés ; leur vue de la guilde est refaite.
    fn dire_a_la_guilde(&mut self, id: &str, code: &str, valeurs: &[&str], genre: &str) {
        let (texte, temps) = (m(code, valeurs), self.temps);
        let Some(g) = self.guildes.l.get(id) else { return };
        for j in self.joueurs.iter_mut().filter(|j| g.membres.contains_key(&j.perso.id)) { j.dire(&texte, genre, temps); j.guilde_a_montrer = true }
    }
    fn montrer_la_guilde(&mut self, id: &str) { if let Some(g) = self.guildes.l.get(id) { for j in self.joueurs.iter_mut().filter(|j| g.membres.contains_key(&j.perso.id)) { j.guilde_a_montrer = true } } }

    /// Le maître de guilde est à côté, et il a une guilde : son numéro.
    fn au_guichet(&self, i: usize) -> Result<String, String> {
        self.pres_du_maitre(i)?;
        self.guildes.de(&self.joueurs[i].perso.id).map(|g| g.id.clone()).ok_or_else(|| m("jeu.guilde_aucune", &[]))
    }
    fn pres_du_maitre(&self, i: usize) -> Refus { if self.pnjs.a_cote(&self.s.carte, self.joueurs[i].moi.pos, |p| p.guilde).is_some() { Ok(()) } else { refus("jeu.guilde_pas_pres") } }

    pub fn ordre_de_guilde(&mut self, i: usize, k: &str, t: Id, c: &V) -> Refus {
        let nombre = c.get("n").ent().unwrap_or(0);
        match k {
            "guild_create" => self.creer_une_guilde(i, c.get("nom").texte()),
            "guild_ask" => {
                let j = self.un_autre(i, t)?;
                let Some(g) = self.guildes.de(&self.joueurs[i].perso.id) else { return refus("jeu.guilde_aucune") };
                if !g.droits(&self.joueurs[i].perso.id).inviter { return refus("jeu.guilde_pas_droit_inviter") }
                self.peut_rejoindre(j, g)?;
                let texte = m("jeu.guilde_invite", &[&self.joueurs[i].perso.nom, &g.nom]);
                self.joueurs[j].demandes.guilde = self.joueurs[i].moi.id;
                self.proposer(i, j, "jeu.invitation_envoyee_a", texte, "guilde");
                Ok(())
            }
            "guild_accept" => {
                let de = std::mem::take(&mut self.joueurs[i].demandes.guilde);
                // Celui qui invite a pu en perdre la permission depuis.
                let Some(g) = self.rang(de).map(|j| &self.joueurs[j].perso.id).and_then(|p| self.guildes.de(p).filter(|g| g.droits(p).inviter)) else { return refus("jeu.cette_invitation_n_est_plus") };
                self.peut_rejoindre(i, g)?;
                let (id, nom) = (g.id.clone(), g.nom.clone());
                self.entrer_dans_la_guilde(i, &id);
                self.dire_a_la_guilde(&id, "jeu.guilde_rejoint", &[&self.joueurs[i].perso.nom.clone(), &nom], "ok");
                Ok(())
            }
            "guild_refuse" => { let de = std::mem::take(&mut self.joueurs[i].demandes.guilde); self.refuser(i, de, "jeu.guilde_refuse", "info") }
            "guild_leave" => self.quitter_la_guilde(i),
            "guild_droit" => self.changer_un_droit(i, c.get("id").texte(), c.get("quoi").texte(), c.get("oui").vrai(false)),
            "guild_sp" => self.donner_des_sp(i, nombre),
            "guild_or_put" | "guild_or_take" => self.bouger_l_or(i, nombre, k == "guild_or_take"),
            _ if k.starts_with("stock_") => self.coffre_de_guilde(i, k, c),
            _ => Ok(()),
        }
    }

    fn creer_une_guilde(&mut self, i: usize, demande: &str) -> Refus {
        self.pres_du_maitre(i)?;
        let s = self.s.clone();
        let (r, j) = (&s.regles, &mut self.joueurs[i]);
        if self.guildes.de(&j.perso.id).is_some() { return refus("jeu.guilde_deja") }
        let Some(nom) = nom_propre(r, demande) else { return Err(m("jeu.guilde_nom", &["nom_min", "nom_max"].map(|k| (regle(r, k) as i64).to_string()).each_ref().map(String::as_str))) };
        if let Some(non) = s.noms.refus(&nom, &j.langue) { return Err(non.into()) }
        if self.guildes.l.values().any(|g| g.nom.to_lowercase() == nom.to_lowercase()) { return Err(m("jeu.guilde_nom_pris", &[&nom])) }
        let prix = regle(r, "prix") as i64;
        if j.perso.or < prix { return Err(m("jeu.guilde_trop_cher", &[&prix.to_string()])) }
        j.payer(-prix, "guilde");
        let id = format!("g{}", self.guildes.prochain);
        self.guildes.prochain += 1;
        j.journal.fait(json!(["guilde creee", id, nom]));
        self.guildes.l.insert(id.clone(), Guilde { id: id.clone(), nom: nom.clone(), chef: j.perso.id.clone(), niveau: 1, points: 0.0, cree: heure(), uid: 1, membres: IndexMap::new(), coffre: vec![vec![]], or: 0, autres: Map::new(), a_sauver: None });
        self.entrer_dans_la_guilde(i, &id);
        self.dire(i, "jeu.guilde_creee", &[&nom], "ok");
        Ok(())
    }

    fn entrer_dans_la_guilde(&mut self, i: usize, id: &str) {
        let (j, g) = (&mut self.joueurs[i], self.guildes.l.get_mut(id).expect("guilde"));
        g.membres.insert(j.perso.id.clone(), Membre { nom: j.perso.nom.clone(), niveau: j.perso.niveau_vu(), points: 0.0, sp: 0, depuis: heure(), droits: Droits::default() });
        g.noter(true);
        self.guildes.de.insert(j.perso.id.clone(), id.into());
        (j.demandes.guilde, j.page_de_guilde, j.guilde) = (0, 0, g.nom.clone());
        (j.a_sauver, j.urgent) = (true, true);
        self.montrer_la_guilde(id);
    }

    /// Secondes à attendre avant de pouvoir rejoindre une guilde.
    fn attente(&self, p: &Perso) -> f64 {
        let parti = p.autres.get("guilde_quittee").and_then(Value::as_f64).unwrap_or(0.0);
        if parti > 0.0 { (parti + regle(&self.s.regles, "attente") - heure()).max(0.0) } else { 0.0 }
    }
    /// En minutes, pour sa fiche.
    pub fn attente_de_guilde(&self, j: &Joueur) -> i64 { (self.attente(&j.perso) / 60.0).ceil() as i64 }

    fn peut_rejoindre(&self, i: usize, g: &Guilde) -> Refus {
        let (p, max) = (&self.joueurs[i].perso, regle(&self.s.regles, "membres_max") as usize);
        if self.guildes.de(&p.id).is_some() { return Err(m("jeu.guilde_a_deja", &[&p.nom])) }
        let attente = self.attente(p);
        if attente > 0.0 { return Err(m("jeu.guilde_attend", &[&p.nom, &((attente / 3600.0).ceil() as i64).to_string()])) }
        if g.membres.len() >= max { return Err(m("jeu.guilde_pleine", &[&max.to_string()])) }
        Ok(())
    }

    fn quitter_la_guilde(&mut self, i: usize) -> Refus {
        let id = self.au_guichet(i)?;
        let g = &self.guildes.l[&id];
        // Le dernier parti, plus personne n'aurait accès au coffre.
        if g.membres.len() == 1 && (g.or > 0 || g.coffre.iter().any(|p| !p.is_empty())) { return refus("jeu.guilde_coffre_a_vider") }
        let nom = g.nom.clone();
        let perso = self.joueurs[i].perso.id.clone();
        self.supprimer_de_sa_guilde(&perso);
        let heures = (regle(&self.s.regles, "attente") / 3600.0).round() as i64;
        let j = &mut self.joueurs[i];
        j.journal.fait(json!(["guilde quittee", id]));
        j.perso.autres.insert("guilde_quittee".into(), heure().into());
        j.guilde.clear();
        (j.attend_une_guilde, j.guilde_a_montrer, j.a_sauver, j.urgent) = (true, true, true, true);
        self.dire(i, "jeu.guilde_quittee", &[&nom, &heures.to_string()], "ok");
        Ok(())
    }

    /// Le chef, ou un membre qui en a la permission, donne ou retire une permission à un autre.
    fn changer_un_droit(&mut self, i: usize, autre: &str, quoi: &str, oui: bool) -> Refus {
        let id = self.au_guichet(i)?;
        let (j, g) = (&mut self.joueurs[i], self.guildes.l.get_mut(&id).expect("guilde"));
        if !g.droits(&j.perso.id).gerer { return refus("jeu.guilde_pas_droit_gerer") }
        let peut = g.peut_changer(&j.perso.id, autre);
        let Some(x) = g.membres.get_mut(autre) else { return refus("jeu.guilde_plus_membre") };
        if !peut { return Err(m("jeu.guilde_droit_chef_seul", &[&x.nom])) }
        let droit = match quoi { "inviter" => &mut x.droits.inviter, "coffre" => &mut x.droits.coffre, "gerer" => &mut x.droits.gerer, _ => return Ok(()) };
        if std::mem::replace(droit, oui) == oui { return Ok(()) }
        g.noter(true);
        j.journal.fait(json!(["guilde droit", id, autre, quoi, oui]));
        j.a_sauver = true;
        let nom = j.perso.nom.clone();
        if let Some(k) = self.joueurs.iter().position(|j| j.perso.id == autre) {
            self.dire(k, if oui { "jeu.guilde_droit_oui" } else { "jeu.guilde_droit_non" }, &[&nom, &m(&format!("jeu.guilde_droit_{quoi}"), &[])], if oui { "ok" } else { "warn" });
        }
        self.montrer_la_guilde(&id);
        Ok(())
    }

    // -------------------------------------------------------- points et niveau

    /// L'expérience gagnée par un membre : une petite part va aussi à sa guilde, sans rien lui prendre.
    pub fn xp_de_guilde(&mut self, i: usize, xp: i64) {
        let p = &self.joueurs[i].perso;
        let (perso, niveau, points) = (p.id.clone(), p.niveau_vu(), xp as f64 * regle(&self.s.regles, "part_xp"));
        if let Some(x) = self.guildes.de_mut(&perso).and_then(|g| g.membres.get_mut(&perso)) { x.niveau = niveau }
        self.ajouter_des_points(&perso, points);
    }

    fn ajouter_des_points(&mut self, perso: &str, points: f64) {
        let (s, max) = (self.s.clone(), niveau_max(&self.s.regles));
        let r = &s.regles;
        let Some(g) = self.guildes.de_mut(perso).filter(|g| points > 0.0 && g.niveau < max) else { return };
        if let Some(x) = g.membres.get_mut(perso) { x.points += points }
        g.points += points;
        let avant = g.niveau;
        while g.niveau < max && g.points >= besoin(r, g.niveau) as f64 { g.points -= besoin(r, g.niveau) as f64; g.niveau += 1 }
        if g.niveau >= max { g.points = 0.0 }
        g.noter(g.niveau > avant);
        let (id, nom, niveau) = (g.id.clone(), g.nom.clone(), g.niveau);
        if niveau > avant {
            self.dire_a_la_guilde(&id, "jeu.guilde_niveau", &[&nom, &niveau.to_string()], "ok");
            if pages(r, niveau) > pages(r, avant) { self.dire_a_la_guilde(&id, "jeu.guilde_page", &[&pages(r, niveau).to_string()], "ok") }
        } else { self.montrer_la_guilde(&id) }
    }

    fn donner_des_sp(&mut self, i: usize, combien: i64) -> Refus {
        let id = self.au_guichet(i)?;
        let s = self.s.clone();
        let (r, j, g) = (&s.regles, &mut self.joueurs[i], self.guildes.l.get_mut(&id).expect("guilde"));
        if g.niveau >= niveau_max(r) { return refus("jeu.guilde_au_max") }
        if combien < 1 || combien > j.perso.sp { return Err(m("jeu.guilde_sp_combien", &[&j.perso.sp.to_string()])) }
        let vaut = par_sp(r, &j.perso);
        // Au dernier niveau, plus rien ne servirait : on ne prend que ce qu'il faut.
        let reste = (g.niveau..niveau_max(r)).map(|n| besoin(r, n) as f64).sum::<f64>() - g.points;
        let combien = combien.min((reste / vaut as f64).ceil() as i64);
        j.perso.sp -= combien;
        j.journal.fait(json!(["guilde sp", id, combien]));
        (j.change, j.a_sauver, j.urgent) = (true, true, true);
        if let Some(x) = g.membres.get_mut(&j.perso.id) { x.sp += combien }
        g.noter(true);
        let (perso, nom, points) = (j.perso.id.clone(), j.perso.nom.clone(), combien * vaut);
        self.dire_a_la_guilde(&id, "jeu.guilde_sp", &[&nom, &combien.to_string(), &points.to_string()], "ok");
        self.ajouter_des_points(&perso, points as f64);
        Ok(())
    }

    // -------------------------------------------------------- l'or et le coffre

    fn bouger_l_or(&mut self, i: usize, combien: i64, prendre: bool) -> Refus {
        let id = self.au_guichet(i)?;
        let (j, g) = (&mut self.joueurs[i], self.guildes.l.get_mut(&id).expect("guilde"));
        if !g.droits(&j.perso.id).coffre { return refus("jeu.guilde_pas_droit_coffre") }
        let dispo = if prendre { g.or } else { j.perso.or };
        if combien < 1 { return refus("ecran.tape_un_nombre_de_pieces_d_or") }
        if combien > dispo { return Err(m(if prendre { "jeu.guilde_or_que" } else { "jeu.je_n_ai_que_pieces_d_or" }, &[&dispo.to_string()])) }
        let vers_moi = if prendre { combien } else { -combien };
        g.or -= vers_moi;
        g.noter(true);
        j.payer(vers_moi, &format!("guilde {id}"));
        j.urgent = true;
        self.montrer_la_guilde(&id);
        self.dire(i, if prendre { "jeu.guilde_or_pris" } else { "jeu.guilde_or_mis" }, &[&combien.to_string()], "ok");
        Ok(())
    }

    fn coffre_de_guilde(&mut self, i: usize, k: &str, c: &V) -> Refus {
        let s = self.s.clone();
        let r = &s.regles;
        let e = |k: &str, defaut: i64| c.get(k).ent().unwrap_or(defaut);
        let mienne = self.guildes.de(&self.joueurs[i].perso.id).map(|g| g.id.clone());
        if k == "stock_page" {   // tourner la page se fait de loin aussi
            let nb = mienne.map_or(1, |id| self.guildes.l[&id].nb_pages(r));
            let j = &mut self.joueurs[i];
            (j.page_de_guilde, j.guilde_a_montrer) = (e("p", 0).clamp(0, nb - 1) as usize, true);
            return Ok(());
        }
        let id = self.au_guichet(i)?;
        let (j, g) = (&mut self.joueurs[i], self.guildes.l.get_mut(&id).expect("guilde"));
        if !g.droits(&j.perso.id).coffre { return refus("jeu.guilde_pas_droit_coffre") }
        let (p, cle) = (e("p", j.page_de_guilde as i64), c.get("cle").texte());
        let bouge = || refus("jeu.guilde_coffre_bouge");
        match k {
            "stock_put" => {
                let case = j.perso.case_ou_refus(e("i", -1))?;
                let Some(o) = j.perso.inv[case].take_if(|o| !est_objet_de_quete(r, &o.id)) else { return refus("jeu.objet_de_quete") };
                let (avant, uid) = (o.clone(), o.uid);
                // Un numéro propre à ce coffre : ceux des personnages se ressemblent.
                let (page_uid, page) = (g.uid, g.page(r, p));
                let reste = mettre_au_coffre(r, page, crate::perso::Objet { uid: page_uid, ..o }).map(|o| crate::perso::Objet { uid, ..o });
                g.uid += 1;
                let mis = avant.q - reste.as_ref().map_or(0, |o| o.q);
                if mis > 0 { j.journal.fait(json!(["guilde +objet", id, crate::perso::Objet { q: mis, ..avant }])) }
                j.perso.inv[case] = reste;
                self.noter_le_coffre(i, &id);
                return if self.joueurs[i].perso.inv[case].is_some() { Err(coffre_plein()) } else { Ok(()) };
            }
            "stock_take" => {
                let Some(a) = occupee(g.page(r, p), e("i", -1)) else { return refus("jeu.il_n_y_a_rien_a_cet_2") };
                if g.a_bouge(r, p, a, cle) { return bouge() }
                let o = g.page(r, p).remove(a).expect("case pleine");
                let pris = o.clone();
                if let Some(o) = j.perso.reprendre_un_objet(r, o, true) { g.page(r, p).insert(a, Some(o)); return refus("jeu.mon_inventaire_est_plein") }
                j.journal.fait(json!(["guilde -objet", id, pris]));
            }
            "stock_move" => {
                let (Some(a), b) = (occupee(g.page(r, p), e("a", -1)), e("b", -1)) else { return Ok(()) };
                if occupee(g.page(r, p), b).is_none_or(|b| a == b) { return Ok(()) }
                if g.a_bouge(r, p, a, cle) { return bouge() }
                deplacer_dans_une_page(r, g.page(r, p), a as i64, b);
            }
            "stock_vers" => {
                let vers = e("vers", -1);
                if p.min(vers) < 0 || p.max(vers) >= g.nb_pages(r) || p == vers { return Ok(()) }
                let Some(a) = occupee(g.page(r, p), e("a", -1)) else { return Ok(()) };
                if g.a_bouge(r, p, a, cle) { return bouge() }
                let o = g.page(r, p).remove(a).expect("case pleine");
                if let Some(o) = mettre_au_coffre(r, g.page(r, vers), o) { g.page(r, p).insert(a, Some(o)); self.noter_le_coffre(i, &id); return Err(coffre_plein()) }
            }
            _ => return Ok(()),
        }
        self.noter_le_coffre(i, &id);
        Ok(())
    }

    /// Un objet a bougé : la guilde et le personnage sont sauvegardés ensemble, tout de suite.
    fn noter_le_coffre(&mut self, i: usize, id: &str) {
        let j = &mut self.joueurs[i];
        (j.change, j.a_sauver, j.urgent) = (true, true, true);
        if let Some(g) = self.guildes.l.get_mut(id) { g.noter(true) }
        self.montrer_la_guilde(id);
    }

    /// Ce qu'il voit de sa guilde ; près d'un maître de guilde, aussi la liste des membres et le coffre.
    pub fn vue_de_la_guilde(&self, j: &Joueur) -> V {
        let r = &self.s.regles;
        let Some(g) = self.guildes.de(&j.perso.id) else { return V::Dico(vec![]) };
        let mut v = vec![("nom".into(), V::from(&g.nom)), ("niveau".into(), g.niveau.into()), ("points".into(), (g.points as i64).into()), ("besoin".into(), if g.niveau < niveau_max(r) { besoin(r, g.niveau) } else { 0 }.into()),
            ("droits".into(), g.droits(&j.perso.id).vue())];
        if j.maitre {
            let mut l: Vec<_> = g.membres.iter().collect();
            l.sort_by_key(|(_, x)| std::cmp::Reverse(x.points as i64));
            let membres: Vec<V> = l.into_iter().map(|(id, x)| liste![&x.nom, x.niveau, x.points as i64, self.joueurs.iter().any(|j| j.perso.id == *id), g.chef == *id,
                id, g.droits(id).vue(), g.peut_changer(&j.perso.id, id)]).collect();
            let (nb, vide) = (g.nb_pages(r) as usize, vec![]);
            let page = j.page_de_guilde.min(nb - 1);
            let tailles: Vec<V> = (0..nb).map(|p| g.coffre.get(p).map_or(0, Vec::len).into()).collect();
            v.extend([("membres".into(), membres.into()), ("or".into(), g.or.into()), ("stock".into(), V::from(&json!(g.coffre.get(page).unwrap_or(&vide)))), ("coffre".into(), liste![page, tailles])]);
        }
        V::Dico(v)
    }
}

#[cfg(test)]
mod essais {
    use super::*;
    use crate::monde::{Lien, Ordre};
    use commun::dico;

    #[test]
    fn permissions() {
        let s = crate::essais::socle();
        let r = &s.regles;
        let (vers, _registre) = tokio::sync::mpsc::unbounded_channel();
        let mut m = Monde::nouveau(s.clone(), vers, Guildes::nouvelles(vec![], 1)).unwrap();
        let ici = r.place("guilde_1").unwrap();
        let mut lus = vec![];
        for i in 0..4u64 {
            let mut p = Perso::nouveau(r, format!("p{i}"), "u1".into(), &format!("Joueur {i}"), "");
            (p.niveau, p.or, p.pos) = (50, 20_000, vec![ici.x as f64, ici.y as f64 + 40.0]);
            let (sortie, lu) = tokio::sync::mpsc::channel(4000);
            lus.push(lu);
            m.entrer(Box::new(p), "fr".into(), Lien { numero: i, sortie, couper: Default::default() });
        }
        let droits = |m: &Monde, p: &str| m.guildes.de(p).map(|g| { let d = g.droits(p); [d.inviter, d.coffre, d.gerer] });
        let or = |m: &Monde| m.guildes.de("p0").unwrap().or;
        let ordre = |m: &mut Monde, i: u64, o: V| { for j in &mut m.joueurs { j.moi.pos = ici.plus(crate::chemin::Point::new(0.0, 40.0), 1.0) } m.obeir(Ordre::Commande(i, o)); m.avancer() };
        let inviter = |m: &mut Monde, i: u64, j: usize| { let t = m.joueur(&format!("p{j}")).unwrap().moi.id; ordre(m, i, dico! { "k" => "guild_ask", "t" => t }) };
        let donner = |m: &mut Monde, i: u64, a: &str, quoi: &str, oui: bool| ordre(m, i, dico! { "k" => "guild_droit", "id" => a, "quoi" => quoi, "oui" => oui });
        let mettre = |m: &mut Monde, i: u64| { ordre(m, i, dico! { "k" => "guild_or_put", "n" => 10 }); ordre(m, i, dico! { "k" => "stock_put", "g" => true, "i" => 0, "p" => 0 }) };
        let accepter = |m: &mut Monde, i: u64| ordre(m, i, dico! { "k" => "guild_accept" });
        let pieces = |m: &Monde| m.guildes.de("p0").unwrap().coffre.iter().flatten().flatten().count();

        ordre(&mut m, 0, dico! { "k" => "guild_create", "nom" => "Les Essais" });
        assert_eq!(droits(&m, "p0"), Some([true; 3]), "le chef peut tout");
        inviter(&mut m, 0, 1);
        accepter(&mut m, 1);
        assert_eq!(droits(&m, "p1"), Some([false; 3]), "un nouveau ne peut rien");
        // Sans permission : ni inviter, ni le coffre, ni se servir soi-même en permissions.
        inviter(&mut m, 1, 2);
        accepter(&mut m, 2);
        mettre(&mut m, 1);
        donner(&mut m, 1, "p1", "coffre", true);
        assert_eq!((droits(&m, "p2"), or(&m), pieces(&m), droits(&m, "p1")), (None, 0, 0, Some([false; 3])));
        // Le coffre.
        donner(&mut m, 0, "p1", "coffre", true);
        mettre(&mut m, 1);
        assert_eq!((or(&m), pieces(&m)), (10, 1));
        donner(&mut m, 0, "p1", "coffre", false);
        ordre(&mut m, 1, dico! { "k" => "guild_or_take", "n" => 5 });
        ordre(&mut m, 1, dico! { "k" => "stock_take", "g" => true, "i" => 0, "p" => 0 });
        assert_eq!((or(&m), pieces(&m)), (10, 1), "permission retirée");
        // Inviter ; une invitation ne vaut plus rien si la permission est partie entre-temps.
        donner(&mut m, 0, "p1", "inviter", true);
        inviter(&mut m, 1, 2);
        donner(&mut m, 0, "p1", "inviter", false);
        accepter(&mut m, 2);
        assert_eq!(droits(&m, "p2"), None);
        donner(&mut m, 0, "p1", "inviter", true);
        inviter(&mut m, 1, 2);
        accepter(&mut m, 2);
        assert_eq!(droits(&m, "p2"), Some([false; 3]));
        // Donner les permissions : à tous, sauf au chef, à soi-même et à ceux qui en donnent aussi.
        donner(&mut m, 0, "p1", "gerer", true);
        for quoi in ["coffre", "gerer"] { donner(&mut m, 1, "p2", quoi, true) }
        donner(&mut m, 1, "p2", "coffre", false);
        donner(&mut m, 1, "p1", "coffre", true);
        donner(&mut m, 1, "p0", "coffre", false);
        donner(&mut m, 1, "p3", "coffre", true);
        donner(&mut m, 0, "p2", "n'importe quoi", true);
        assert_eq!(["p0", "p1", "p2", "p3"].map(|p| droits(&m, p)), [Some([true; 3]), Some([true, false, true]), Some([false, true, true]), None]);
        donner(&mut m, 0, "p2", "gerer", false);
        donner(&mut m, 1, "p2", "coffre", false);
        assert_eq!(droits(&m, "p2"), Some([false; 3]));
        // Ce que chacun voit : son droit de changer les autres.
        for j in &mut m.joueurs { j.maitre = true }
        for (p, attendu) in [("p0", [false, true, true]), ("p1", [false, false, true]), ("p2", [false; 3])] {
            let mut l: Vec<(String, bool)> = m.vue_de_la_guilde(m.joueurs.iter().find(|j| j.perso.id == p).unwrap()).json()["membres"].as_array().unwrap().iter().map(|x| (x[5].as_str().unwrap().into(), x[7] == true)).collect();
            l.sort();
            assert_eq!(l.iter().map(|x| x.1).collect::<Vec<_>>(), attendu, "ce que {p} peut changer");
        }
        // De loin, rien ne se change.
        for j in &mut m.joueurs { j.moi.pos = ici.plus(crate::chemin::Point::new(0.0, 900.0), 1.0) }
        m.obeir(Ordre::Commande(0, dico! { "k" => "guild_droit", "id" => "p2", "quoi" => "coffre", "oui" => true }));
        m.avancer();
        assert_eq!(droits(&m, "p2"), Some([false; 3]));
        // Relue de la base : pareil. Une guilde d'avant les permissions : chacun garde ce qu'il pouvait faire.
        let mut g = json!(m.guildes.de("p0").unwrap());
        let relue: Guilde = serde_json::from_value(g.clone()).unwrap();
        assert_eq!(json!(relue), g);
        for x in g["membres"].as_object_mut().unwrap().values_mut() { x.as_object_mut().unwrap().remove("droits").unwrap(); }
        assert_eq!(serde_json::from_value::<Guilde>(g).unwrap().droits("p2"), Droits { inviter: true, coffre: true, gerer: false });
        // Le chef s'en va : le plus ancien prend sa place, et peut tout.
        ordre(&mut m, 0, dico! { "k" => "guild_leave" });
        assert_eq!((droits(&m, "p0"), droits(&m, "p1")), (None, Some([true; 3])));
    }

    #[test]
    fn noms_de_guilde() {
        let s = crate::essais::socle();
        let r = &s.regles;
        for (t, attendu) in [("  Les   Gloupons ", Some("Les Gloupons")), ("L'Étoile-7", Some("L'Étoile-7")), ("ab", None), ("-abc", None), ("a_b_c", None), ("abcdefghijklmnopqrstu", None), ("⟦Ici⟧", Some("Ici"))] { assert_eq!(nom_propre(r, t).as_deref(), attendu, "{t}") }
    }
}
