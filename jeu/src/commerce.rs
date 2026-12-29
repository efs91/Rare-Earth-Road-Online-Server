//! Les métiers (marchand, chasseur, voleur), les combats entre eux et les marchandises (RpgWorld : _job_*, _pvp_why, _cart_why, _goods_*, goods_price).
use crate::{catalogue::Metier, joueur::Joueur, monde::{Attelage, Contexte, Foule, Monde, PROCHES, Scene, Sortie, Vu}, objets::Refus, quetes::Sorte, regles::{Regles, n, t}, sol::est_une_marchandise, voyages::distance_des_villes, vue::Id};
use commun::{langue::m, variant::V};
use std::collections::HashMap;

pub const RECELEUR: &str = "receleur";

fn refus<T>(code: &str) -> Result<T, String> { Err(m(code, &[])) }

/// Ce que les villes ont déjà acheté : plus on leur en vend, moins elles paient. Ça s'oublie doucement.
#[derive(Default)]
pub struct Demande(HashMap<(String, String), f64>);
impl Demande {
    fn de(&self, ville: &str, g: &str) -> f64 { if self.0.is_empty() { return 0.0 } self.0.get(&(ville.into(), g.into())).copied().unwrap_or(0.0) }
    pub fn oublier_un_peu(&mut self) { self.0.retain(|_, x| { *x *= 0.97; *x >= 0.01 }) }
}

impl Joueur {
    pub fn metier(&self) -> Option<Metier> { Metier::lire(self.perso.texte("metier")) }
    /// En tenue de métier, on peut l'attaquer.
    pub fn en_tenue(&self) -> Option<Metier> { if self.perso.autres.get("tenue").is_some_and(|x| *x == true) { self.metier() } else { None } }
    pub fn points_de_metier(&self) -> i64 { self.perso.autres.get("metiers").map_or(0, |x| n(&x[self.perso.texte("metier")], 0.0) as i64) }
    pub fn niveau_de_metier(&self, r: &Regles) -> i64 {
        let pts = self.points_de_metier() as f64;
        if self.metier().is_none() { 0 } else { r.c.commerce.niveaux.iter().filter(|x| pts >= **x).count().max(1) as i64 }
    }
    pub fn prochain_niveau_de_metier(&self, r: &Regles) -> i64 { match self.niveau_de_metier(r) { 0 => 0, x => r.c.commerce.niveaux.get(x as usize).map_or(0, |x| *x as i64) } }
    pub fn bonus_de_metier(&self, r: &Regles) -> f64 { r.c.commerce.bonus_niveau * self.niveau_de_metier(r) as f64 }

    pub fn gagner_des_points(&mut self, r: &Regles, pts: i64, temps: f64, sortie: &mut Sortie) {
        let Some(metier) = self.metier().filter(|_| pts > 0) else { return };
        let (avant, total) = (self.niveau_de_metier(r), self.points_de_metier() + pts);
        let cle = self.perso.texte("metier").to_string();
        let l = self.perso.autres.entry("metiers").or_insert_with(|| serde_json::json!({}));
        if !l.is_object() { *l = serde_json::json!({}) }
        l[cle.as_str()] = total.into();
        (self.change, self.a_sauver) = (true, true);
        let apres = self.niveau_de_metier(r);
        if apres <= avant { return }
        self.dire(&m("jeu.niveau_de", &[&m("-", &[&r.c.commerce.metiers[&metier].label]), &apres.to_string()]), "ok", temps);
        self.montrer(70.0, m("jeu.metier_niv", &[&apres.to_string()]), "level", sortie);
    }

    // ------------------------------------------------------------ qui peut attaquer qui

    /// Adversaire en duel, ou d'un métier ennemi, tous deux en tenue : on ne le soigne pas.
    pub fn en_guerre_avec(&self, j: &Vu) -> bool { j.id != self.moi.id && (self.duel == j.id || self.en_tenue().zip(j.metier).is_some_and(|(a, b)| a.ennemi(b))) }

    /// Pourquoi il ne peut pas attaquer ce joueur. « nom » : comment on l'appelle.
    pub fn peut_attaquer(&self, cx: &Contexte, j: &Vu, nom: &str) -> Refus {
        if j.id == self.moi.id { return refus("jeu.je_ne_peux_pas_attaquer_ca") }
        if !self.en_tenue().zip(j.metier).is_some_and(|(a, b)| a.ennemi(b)) { return refus("jeu.on_n_attaque_pas_un_autre") }
        if j.en_ville || self.en_ville(&cx.s.carte) { return refus("jeu.on_ne_se_bat_pas_en_ville") }
        if j.protege { return Err(m("jeu.est_protege_quelques_instants", &[nom])) }
        if (self.perso.niveau - j.niveau) as f64 > cx.s.regles.c.commerce.ecart_niveau { return Err(m("jeu.est_beaucoup_plus_faible_que", &[nom])) }
        Ok(())
    }
    pub fn peut_attaquer_un_transport(&self, cx: &Contexte, maitre: &Vu, x: &Attelage) -> Refus {
        if maitre.id == self.moi.id { return refus("jeu.c_est_mon_propre_transport") }
        if x.en_ville { return refus("jeu.on_ne_se_bat_pas_en_ville") }
        self.peut_attaquer(cx, maitre, &m("jeu.le_transport_de", &[&maitre.nom]))
    }

    /// K.O. par un joueur : pas de perte d'expérience, et quelques minutes de protection.
    pub fn ko_de_metier(&mut self, r: &Regles, tueur: &str, temps: f64) {
        let duree = r.c.commerce.protection;
        self.protege = temps + duree;
        self.dire(&m("jeu.m_a_mis_k_o_pas_de", &[tueur, &(duree as i64).to_string()]), "bad", temps);
    }

    // ------------------------------------------------------------ choisir un métier, sa tenue

    pub fn choisir_un_metier(&mut self, cx: &Scene, quoi: &str) -> Refus {
        self.a_cote_d_un(cx, |p| p.metiers, "jeu.il_faut_etre_a_cote_du_maitre_2")?;
        let (k, metier) = (&cx.s.regles.c.commerce, Metier::lire(quoi));
        if !quoi.is_empty() && metier.is_none() { return refus("jeu.je_ne_connais_pas_ce_metier") }
        if self.caisses() > 0 { return refus("jeu.je_dois_d_abord_vendre_ou") }
        self.perso.autres.insert("metier".into(), quoi.into());
        self.perso.autres.insert("tenue".into(), false.into());
        if !self.perso.autres.get("metiers").is_some_and(|x| x.is_object()) { self.perso.autres.insert("metiers".into(), serde_json::json!({})); }
        let texte = match metier.map(|x| &k.metiers[&x]) {
            None => (m("jeu.je_n_ai_plus_de_metier", &[]), "info"),
            Some(d) => (m("jeu.me_voila_niveau", &[&m("-", &[&d.label]), &self.niveau_de_metier(&cx.s.regles).to_string(), &d.desc]), "ok"),
        };
        self.dire(&texte.0, texte.1, cx.temps);
        Ok(())
    }

    fn mettre_la_tenue(&mut self, r: &Regles, oui: bool, temps: f64) {
        let Some(metier) = self.metier() else { return };
        self.perso.autres.insert("tenue".into(), oui.into());
        (self.change, self.a_sauver) = (true, true);
        self.dire(&m(if oui { "jeu.j_enfile_ma_tenue_de" } else { "jeu.j_enleve_ma_tenue_de" }, &[&m("-", &[&r.c.commerce.metiers[&metier].label])]), "info", temps);
    }
    pub fn enfiler_la_tenue(&mut self, r: &Regles, temps: f64) { if self.en_tenue().is_none() { self.mettre_la_tenue(r, true, temps) } }

    pub fn changer_de_tenue(&mut self, cx: &Contexte, oui: bool) -> Refus {
        if self.metier().is_none() { return refus("jeu.je_n_ai_pas_de_metier_il") }
        if oui == self.en_tenue().is_some() { return Ok(()) }
        if cx.temps - self.moi.combat_a < 5.0 { return refus("jeu.pas_pendant_un_combat") }
        if !oui && self.caisses() > 0 { return refus("jeu.avec_des_marchandises_je_garde") }
        self.mettre_la_tenue(&cx.s.regles, oui, cx.temps);
        Ok(())
    }

    // ------------------------------------------------------------ les marchandises

    pub fn acheter_des_caisses(&mut self, cx: &Scene, g: &str, combien: i64) -> Refus {
        let comptoir = self.a_cote_d_un(cx, |p| p.comptoir, "jeu.il_faut_etre_a_cote_du_comptoir")?;
        let (r, d) = (&cx.s.regles, cx.s.regles.objet(g));
        if !est_une_marchandise(r, g) || t(&d["ville"]) != comptoir.ville { return refus("jeu.ce_comptoir_ne_vend_pas_ca") }
        if self.metier() != Some(Metier::Marchand) { return refus("jeu.il_faut_etre_marchand_pour") }
        let place = self.place_pour_des_caisses(r)?;
        let prix = n(&d["prix"], 0.0) as i64;
        let q = combien.min(place).min(self.perso.or / prix.max(1));
        if q <= 0 { return Err(m("jeu.je_n_ai_pas_assez_d_or", &[&prix.to_string()])) }
        self.payer(-prix * q, "marchandises");
        self.charger(r, g, q, prix * q, cx.temps);
        self.dire(&m("jeu.j_ai_charge", &[&q.to_string(), r.label(g)]), "ok", cx.temps);
        Ok(())
    }

    /// Ce qu'on lui donne d'une caisse, dans cette ville ou chez le receleur ; 0 : personne n'en veut ici.
    pub fn prix_d_une_caisse(&self, r: &Regles, demande: &Demande, g: &str, ou: &str) -> i64 {
        if !est_une_marchandise(r, g) { return 0 }
        let (k, d, bonus) = (&r.c.commerce, r.objet(g), 1.0 + self.bonus_de_metier(r));
        let prix = n(&d["prix"], 0.0);
        match self.metier() {
            Some(Metier::Voleur) if ou == RECELEUR => (prix * k.prix_receleur * bonus) as i64,
            Some(Metier::Marchand) if ou != RECELEUR && d["ville"] != ou => distance_des_villes(r, t(&d["ville"]), ou).map_or(0, |loin| (prix * (1.0 + loin / k.distance_prix) / (1.0 + demande.de(ou, g)) * bonus) as i64),
            _ => 0,
        }
    }

    /// Le prix de chacune de ses caisses ici, pour son écran.
    pub fn cours_du_jour(&self, r: &Regles, demande: &Demande, ville: &str) -> V {
        let ou = if self.pres_du_receleur { RECELEUR } else { ville };
        let Some(convoi) = self.perso.transport.as_ref().filter(|_| !ou.is_empty()) else { return V::Dico(vec![]) };
        V::Dico(convoi.cargo.keys().map(|g| (V::from(g), self.prix_d_une_caisse(r, demande, g, ou).into())).collect())
    }

    /// Les ordres des voyages, des métiers et des convois. None : c'est un autre ordre.
    pub fn commercer(&mut self, cx: &Scene, c: &V, sortie: &mut Sortie) -> Option<Refus> {
        let (texte, oui) = (|k: &str| c.get(k).texte(), c.get("on").vrai(true));
        let combien = c.get("n").ent().unwrap_or(1).clamp(1, 100);
        let fait = match texte("k") {
            "travel" => self.voyager(cx, texte("ville"), sortie),
            "retour_stop" => { self.annuler_le_retour("jeu.j_arrete_le_parchemin_de_retour", cx.temps); Ok(()) }
            "horse_buy" => self.acheter_un_cheval(cx, texte("h"), combien),
            "horse_ride" => self.monter_ou_descendre(cx, oui),
            "job_set" => self.choisir_un_metier(cx, texte("m")),
            "job_suit" => self.changer_de_tenue(cx, oui),
            "cart_buy" => self.acheter_un_transport(cx, texte("t")),
            "cart_dismiss" => self.ranger_le_transport(cx),
            "cart_ride" => self.s_asseoir(oui),
            "goods_buy" => self.acheter_des_caisses(cx, texte("g"), combien),
            "pet_put" | "pet_take" | "pet_move" | "pet_split" | "pet_garde" => self.sac_du_familier(&cx.s.regles, c),
            _ => return None,
        };
        (self.change, self.a_sauver) = (true, true);
        Some(fait)
    }
}

impl Monde {
    /// Il vend ses caisses, une par une. Les chasseurs de son convoi touchent leur part.
    pub fn vendre_des_caisses(&mut self, i: usize, seulement: &str, sortie: &mut Sortie) -> Refus {
        let (s, temps) = (self.s.clone(), self.temps);
        let (r, personne) = (&s.regles, Foule::default());
        let cx = Contexte { s: &s, detours: &self.detours, villes: &self.villes, foule: &personne, groupes: &self.groupes, numeros: &self.numeros, temps, pas: self.pas };
        let j = &mut self.joueurs[i];
        let ici = |cond: &dyn Fn(&crate::pnj::Pnj) -> bool| self.pnjs.a_cote(&s.carte, j.moi.pos, cond);
        let ou = match (ici(&|p| p.comptoir), ici(&|p| p.receleur)) { (Some(p), _) => p.ville.clone(), (None, Some(_)) => RECELEUR.into(), _ => return refus("jeu.il_faut_etre_a_cote_d_un_3") };
        j.transport_proche()?;
        let cargo: Vec<(String, i64)> = j.perso.transport.iter().flat_map(|x| &x.cargo).filter(|(g, _)| seulement.is_empty() || *g == seulement).map(|(g, q)| (g.clone(), *q)).collect();
        let (mut total, mut benefice, mut vendues) = (0, 0, 0);
        for (g, q) in cargo {
            let mut recu = 0;
            for _ in 0..q {
                let prix = j.prix_d_une_caisse(r, &self.demande, &g, &ou);
                if prix <= 0 { break }
                recu += prix;
                if ou != RECELEUR { *self.demande.0.entry((ou.clone(), g.clone())).or_default() += 0.01 }
            }
            if recu <= 0 { continue }
            let paye = j.perso.achats.as_mut().and_then(|l| l.shift_remove(&g)).unwrap_or(0);
            if let Some(x) = &mut j.perso.transport { x.cargo.shift_remove(&g); }
            (total, benefice, vendues) = (total + recu, benefice + recu - paye, vendues + q);
            j.caisses_vendues(&cx, &g, q, &ou, sortie);
        }
        if vendues == 0 { return refus(if ou == RECELEUR { "jeu.le_receleur_n_achete_qu_aux" } else { "jeu.ce_comptoir_n_achete_rien_de_ma" }) }
        j.payer(total, "commerce");
        j.montrer(30.0, m("jeu.or", &[&total.to_string()]), "gold", sortie);
        if ou == RECELEUR {
            j.gagner_des_points(r, total, temps, sortie);
            j.dire(&m("jeu.le_receleur_m_achete_caisses_or", &[&vendues.to_string(), &total.to_string()]), "ok", temps);
            return Ok(());
        }
        j.gagner_des_points(r, benefice.max(0), temps, sortie);
        j.dire(&m("jeu.vendu_caisses_or_benefice", &[&vendues.to_string(), &total.to_string(), &benefice.to_string()]), "ok", temps);
        let nom = j.perso.nom.clone();
        if benefice <= 0 { return Ok(()) }
        let part = (benefice as f64 * r.c.commerce.part_chasseur) as i64;
        for k in self.proches(i, PROCHES) {
            let j = &mut self.joueurs[k];
            if k == i || j.en_tenue() != Some(Metier::Chasseur) { continue }
            j.payer(part, "escorte");
            j.gagner_des_points(r, part, temps, sortie);
            j.dire(&m("jeu.ma_part_pour_l_escorte_de_or", &[&nom, &part.to_string()]), "ok", temps);
        }
        Ok(())
    }

    /// Les caisses qu'il touche, et toutes celles qui sont juste à côté, vont dans son transport.
    pub fn charger_des_caisses(&mut self, i: usize, quoi: Id, sortie: &mut Sortie) {
        let (s, temps) = (self.s.clone(), self.temps);
        let (c, r, j) = (&s.carte, &s.regles, &mut self.joueurs[i]);
        let Some(ici) = self.sol.get(quoi).map(|x| x.pos) else { return };
        let mut l = vec![quoi];
        l.extend(self.sol.autour(c, ici).filter(|x| x.id != quoi && est_une_marchandise(r, &x.objet.id) && x.pos.loin(ici) < 120.0 && x.permis(&j.perso.id, temps)).map(|x| x.id));
        for id in l {
            let Some(x) = self.sol.prendre(id) else { continue };
            let Some((reste, pourquoi)) = j.ramasser_des_caisses(r, x, temps, sortie) else { self.numeros.rendre(id); continue };
            self.sol.remettre(c, reste);
            return j.dire(&pourquoi, "warn", temps);
        }
    }
}

impl Joueur {
    /// Des caisses vendues : les quêtes de convoi avancent.
    pub fn caisses_vendues(&mut self, cx: &Contexte, g: &str, q: i64, ou: &str, sortie: &mut Sortie) {
        let r = &cx.s.regles;
        for quete in self.quetes_en_cours(r) {
            let Some((o, _)) = self.etape(r, quete) else { continue };
            if o.k == Sorte::Voler && ou == RECELEUR || o.k == Sorte::Vendre && o.marchandise == g && o.ville == ou { self.avancer_et_raconter(cx, quete, q, sortie) }
        }
    }
}
