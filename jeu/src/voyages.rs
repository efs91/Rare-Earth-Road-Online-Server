//! Aller vite et loin : les chevaux à usage unique, les téléporteurs, le parchemin de retour et celui du repaire
//! (RpgWorld : _horse_*, _travel, _home_*, _den_*, _tick_den).
use crate::{catalogue::{Cheval, Metier}, chemin::{Point, case_de, centre}, joueur::Joueur, monde::{Contexte, Scene, Sortie, avant, place_en_ville}, objets::{Refus, sac_plein}, perso::{Objet, Perso}, pnj::Pnjs, regles::{Regles, n}};
use commun::{dico, langue::m, variant::V};

const RETOUR: &str = "parchemin_retour";
const REPAIRE: &str = "parchemin_repaire";

pub fn cle_du_cheval(n: i64) -> String { format!("cheval_{n}") }
fn cheval(r: &Regles, n: i64) -> Option<&Cheval> { r.c.chevaux.get(&cle_du_cheval(n)) }

impl Perso {
    /// Le cheval du sac qu'il monterait : le même que la dernière fois, sinon le meilleur pour son niveau.
    fn prochain_cheval(&self, r: &Regles) -> Option<String> {
        let dernier = self.texte("cheval");
        if !dernier.is_empty() && self.trouver(dernier).is_some() { return Some(dernier.into()) }
        (1..=5).rev().map(cle_du_cheval).find(|k| self.trouver(k).is_some() && r.c.chevaux.get(k).is_some_and(|d| self.niveau >= d.niveau))
    }
}

impl Joueur {
    // ------------------------------------------------------------ les chevaux

    /// Il en achète autant qu'il veut ; sac presque plein : il ne paie que ceux qui y entrent.
    pub fn acheter_un_cheval(&mut self, cx: &Scene, h: &str, combien: i64) -> Refus {
        self.a_cote_d_un(cx, |p| p.transports, "jeu.il_faut_etre_a_cote_du_vendeur")?;
        let r = &cx.s.regles;
        let Some(d) = r.c.chevaux.get(h) else { return Err(m("jeu.ce_cheval_n_existe_pas", &[])) };
        if self.perso.niveau < d.niveau { return Err(m("jeu.il_faut_etre_niveau_pour_monter", &[&d.niveau.to_string()])) }
        if self.perso.or < d.prix * combien { return Err(m("jeu.il_me_manque_pieces_d_or", &[&(d.prix * combien - self.perso.or).to_string()])) }
        let mis = self.recevoir_un_objet(r, &mut Objet::simple(h, combien));
        if mis <= 0 { return Err(sac_plein()) }
        self.payer(-d.prix * mis, "cheval");
        self.dire(&m("jeu.j_ai_un_nouveau_cheval_je", &[&d.label, &mis.to_string()]), "ok", cx.temps);
        Ok(())
    }

    /// Le bouton sous la vie et le mana : descendre, ou monter sur un cheval du sac.
    pub fn monter_ou_descendre(&mut self, cx: &Contexte, monte: bool) -> Refus {
        let r = &cx.s.regles;
        if !monte {
            let Some(d) = cheval(r, self.cheval) else { return Ok(()) };
            self.oublier_le_cheval();
            self.dire(&m("jeu.je_descends_de_cheval_mon_s_en", &[&m("-", &[&d.label])]), "info", cx.temps);
            return Ok(());
        }
        if self.cheval > 0 { return Ok(()) }
        let Some(h) = self.perso.prochain_cheval(r) else { return Err(m("jeu.je_n_ai_pas_de_cheval_dans", &[])) };
        self.monter(cx, &h)
    }

    /// Il monte : ce cheval quitte le sac, et sera perdu quand il en descendra.
    pub fn monter(&mut self, cx: &Contexte, h: &str) -> Refus {
        let r = &cx.s.regles;
        let Some(d) = r.c.chevaux.get(h) else { return Err(m("jeu.ce_cheval_n_existe_pas", &[])) };
        if self.cheval > 0 { return Err(m("jeu.je_suis_deja_a_cheval", &[])) }
        if self.perso.niveau < d.niveau { return Err(m("jeu.il_faut_etre_niveau_pour_monter", &[&d.niveau.to_string()])) }
        if self.assis() { return Err(m("jeu.je_suis_deja_sur_mon_transport", &[])) }
        if !self.depenser(r, h) { return Err(m("jeu.je_n_ai_pas_de_cheval_dans", &[])) }
        self.cheval = h.trim_start_matches("cheval_").parse().unwrap_or(1);
        self.perso.autres.insert("cheval".into(), h.into());
        self.perso.autres.insert("a_cheval".into(), serde_json::json!({ "n": self.cheval, "vie": -1.0 }));   // il le retrouve s'il se reconnecte
        self.dire(&m("jeu.je_monte_sur_mon", &[&m("-", &[&d.label])]), "ok", cx.temps);
        Ok(())
    }

    fn oublier_le_cheval(&mut self) {
        self.cheval = 0;
        self.perso.autres.shift_remove("a_cheval");
        (self.change, self.a_sauver) = (true, true);
    }

    /// Le cheval meurt sous les coups, ou avec son cavalier.
    pub fn perdre_le_cheval(&mut self, r: &Regles, temps: f64, sortie: &mut Sortie) {
        let Some(d) = cheval(r, self.cheval) else { return };
        self.oublier_le_cheval();
        self.montrer(30.0, m("jeu.cheval_perdu", &[]), "hurt", sortie);
        self.dire(&m("jeu.mon_est_tombe_je_continue_a", &[&m("-", &[&d.label])]), "bad", temps);
    }

    /// Vie du cheval ; -1 dans la sauvegarde : il est en pleine forme.
    pub fn vie_du_cheval(&self, r: &Regles) -> (f64, f64) {
        let max = (self.moi.vie_max * cheval(r, self.cheval).map_or(1.0, |c| c.vie)).max(50.0);
        let vie = self.perso.autres.get("a_cheval").map_or(-1.0, |c| n(&c["vie"], -1.0));
        (if vie < 0.0 { max } else { vie.min(max) }, max)
    }
    pub fn noter_la_vie_du_cheval(&mut self, vie: f64) { if let Some(c) = self.perso.autres.get_mut("a_cheval") { c["vie"] = ((vie * 10.0).round() / 10.0).into() } }
    pub fn blesser_le_cheval(&mut self, r: &Regles, degats: f64, temps: f64, sortie: &mut Sortie) {
        let reste = self.vie_du_cheval(r).0 - degats;
        self.a_sauver = true;
        if reste > 0.0 { self.noter_la_vie_du_cheval(reste) } else { self.perdre_le_cheval(r, temps, sortie) }
    }
    pub fn vitesse_du_cheval(&self, r: &Regles) -> f64 { cheval(r, self.cheval).map_or(1.0, |c| c.vitesse) }

    /// Celui qu'il monte et sa vie, sinon celui du sac que le bouton prendrait.
    pub fn vue_du_cheval(&self, r: &Regles) -> V {
        if self.cheval > 0 { let (vie, max) = self.vie_du_cheval(r); return dico! { "id" => cle_du_cheval(self.cheval), "monte" => true, "vie" => vie, "vie_max" => max } }
        self.perso.prochain_cheval(r).map_or(V::Dico(vec![]), |h| dico! { "id" => h, "monte" => false })
    }

    // ------------------------------------------------------------ les téléporteurs

    /// Il est transporté ailleurs d'un coup, et oublie ce qu'il faisait.
    fn arriver(&mut self, cx: &Contexte, p: Point) {
        self.moi.pos = p;
        self.vouloir(crate::joueur::But::Rien);
        self.ville = cx.villes.iter().position(|v| v.contient(p));
        (self.change, self.a_sauver, self.urgent) = (true, true, true);
    }

    pub fn voyager(&mut self, cx: &Scene, vers: &str, sortie: &mut Sortie) -> Refus {
        self.a_cote_d_un(cx, |p| p.teleport, "jeu.il_faut_etre_a_cote_d_un")?;
        if self.caisses() > 0 { return Err(m("jeu.avec_des_marchandises_pas_de", &[])) }
        if self.cheval > 0 { return Err(m("jeu.pas_de_cheval_dans_le", &[])) }
        let (r, ici) = (&cx.s.regles, cx.villes.iter().find(|v| v.contient(self.moi.pos)).map_or("", |v| &v.id));
        let Some(v) = cx.villes.iter().find(|v| v.id == vers && v.id != ici) else { return Err(m("jeu.je_ne_connais_pas_cette_ville", &[])) };
        let prix = prix_du_voyage(r, ici, vers, self.perso.niveau);
        if self.perso.or < prix { return Err(m("jeu.le_voyage_coute_or", &[&prix.to_string()])) }
        self.payer(-prix, "voyage");
        self.arriver(cx, pres_du_teleporteur(cx, cx.pnjs, vers));
        let suite = self.moi.pos.plus(Point::new(-30.0, 10.0), 1.0);
        if let Some(f) = &mut self.familier { f.arriver(suite) }
        if let Some(x) = &mut self.transport { x.arriver(suite) }
        self.perso.ville_retour = vers.into();
        self.retour = 0.0;   // il y est déjà : le parchemin s'arrête, et il le garde
        self.montrer(30.0, m("jeu.pouf", &[]), "skill", sortie);
        self.dire(&m("jeu.me_voila_a_or", &[&v.label, &prix.to_string()]), "ok", cx.temps);
        if let Some(p) = cx.pnjs.teleporteur(vers) { self.parler(cx, &p.qui, sortie); }
        Ok(())
    }

    // ------------------------------------------------------------ le parchemin de retour
    // Il part au bout de dix secondes, s'il n'a pas été attaqué depuis un moment. En attendant, il peut bouger et se battre ; le parchemin n'est dépensé qu'au départ.

    fn retour_impossible(&self) -> Option<String> {
        if self.caisses() > 0 { return Some(m("jeu.avec_des_marchandises_pas_de_2", &[])) }
        (self.cheval > 0).then(|| m("jeu.pas_de_parchemin_de_retour_a", &[]))
    }

    /// Le lancer ; l'utiliser encore l'annule.
    fn lancer_le_retour(&mut self, r: &Regles, temps: f64) -> Refus {
        if self.retour > 0.0 { if !self.source_programme { self.annuler_le_retour("jeu.j_arrete_le_parchemin_de_retour", temps) } return Ok(()) }   // un programme, lui, attend le départ
        if let Some(pourquoi) = self.retour_impossible() { return Err(pourquoi) }
        let d = r.objet(RETOUR);
        let (calme, duree) = (n(&d["calme"], 30.0), n(&d["duree"], 10.0));
        let reste = self.attaque_a + calme - temps;
        if reste > 0.0 { return Err(m("jeu.on_m_a_attaque_il_y_a_peu", &[&(calme as i64).to_string(), &(reste.ceil() as i64).to_string()])) }
        self.retour = temps + duree;
        self.dire(&m("jeu.parchemin_de_retour_lance", &[&(duree as i64).to_string()]), "ok", temps);
        Ok(())
    }
    pub fn annuler_le_retour(&mut self, code: &str, temps: f64) { if self.retour > 0.0 { self.retour = 0.0; self.dire(&m(code, &[]), "warn", temps) } }

    fn rentrer(&mut self, cx: &Contexte) {
        let r = &cx.s.regles;
        let pourquoi = if self.perso.trouver(RETOUR).is_none() { Some(m("jeu.je_n_ai_plus_de_parchemin_de_retour", &[])) } else { self.retour_impossible() };
        self.retour = 0.0;
        if let Some(pourquoi) = pourquoi { return self.dire(&pourquoi, "warn", cx.temps) }
        self.depenser(r, RETOUR);
        self.arriver(cx, place_en_ville(cx.villes, &self.perso.ville_retour));
        self.dire(&m("jeu.hop_me_voila_en_ville", &[]), "ok", cx.temps);
    }

    // ------------------------------------------------------------ le parchemin du repaire
    // Il part au bout de cinq minutes. En attendant, il peut marcher et se battre, pas charger de caisses ; chargé, il attire des bandits.

    fn repaire_impossible(&self, cx: &Contexte) -> Option<String> {
        let invite = || self.perso.quetes.keys().any(|q| cx.s.regles.quetes.get(q).is_some_and(|d| d.repaire));
        if self.metier() != Some(Metier::Voleur) && !invite() { return Some(m("jeu.seuls_les_voleurs_peuvent_se", &[])) }
        if self.duel != 0 { return Some(m("jeu.pas_pendant_un_duel", &[])) }
        if self.caisses() > 0 && self.en_ville(&cx.s.carte) { return Some(m("jeu.avec_des_marchandises_pas_de_3", &[])) }
        (self.transport.is_some() && self.transport_proche().is_err()).then(|| m("jeu.mon_transport_est_trop_loin_il", &[]))
    }

    fn lancer_le_repaire(&mut self, cx: &Scene) -> Refus {
        if self.depart > 0.0 { if !self.source_programme { self.annuler_le_repaire("jeu.j_arrete_le_parchemin_de", cx.temps) } return Ok(()) }
        if self.a_cote_d_un(cx, |p| p.receleur, "").is_ok() { return Err(m("jeu.j_y_suis_deja", &[])) }
        if let Some(pourquoi) = self.repaire_impossible(cx) { return Err(pourquoi) }
        let duree = n(&cx.s.regles.objet(REPAIRE)["duree"], 300.0);
        (self.depart, self.alerte) = (cx.temps + duree, 0);
        self.dire(&m("jeu.parchemin_de_repaire_lance", &[&((duree / 60.0).ceil() as i64).to_string()]), "ok", cx.temps);
        Ok(())
    }
    pub fn annuler_le_repaire(&mut self, code: &str, temps: f64) { if self.depart > 0.0 { self.depart = 0.0; self.dire(&m(code, &[]), "warn", temps) } }

    fn attendre_le_repaire(&mut self, cx: &Scene, sortie: &mut Sortie) {
        let (r, temps, reste, en_ville) = (&cx.s.regles, cx.temps, self.depart - cx.temps, self.en_ville(&cx.s.carte));
        let charge = self.caisses() > 0;
        if self.alerte < 1 && reste <= n(&r.objet(REPAIRE)["duree"], 300.0) * 0.5 { self.alerte = 1; if charge && !en_ville { self.attirer_des_bandits(cx, sortie) } }
        if self.alerte < 2 && reste <= 60.0 { self.alerte = 2; self.dire(&m("jeu.depart_pour_le_repaire_dans_1", &[]), "info", temps) }
        if self.alerte < 3 && reste <= 10.0 { self.alerte = 3; self.dire(&m("jeu.depart_pour_le_repaire_dans_10", &[]), "info", temps) }
        if charge && en_ville { return self.annuler_le_repaire("jeu.je_suis_entre_en_ville_avec_des", temps) }
        if avant(0.0, reste) { return }
        let pourquoi = if self.perso.trouver(REPAIRE).is_none() { Some(m("jeu.je_n_ai_plus_de_parchemin_de", &[])) } else { self.repaire_impossible(cx) };
        self.depart = 0.0;
        if let Some(pourquoi) = pourquoi { return self.dire(&pourquoi, "warn", temps) }
        let Some(p) = cx.pnjs.nomme("receleur") else { return };
        self.depenser(r, REPAIRE);
        let (x, y) = case_de(&cx.s.carte, p.pos);
        self.arriver(cx, centre((x, y + 2)));
        if let Some(t) = &mut self.transport { t.arriver(self.moi.pos.plus(Point::new(-34.0, 12.0), 1.0)) }
        self.dire(&m("jeu.me_voila_au_repaire_des_voleurs", &[]), "ok", temps);
    }

    /// Les deux parchemins avancent même s'il est gelé.
    pub fn attendre_les_parchemins(&mut self, cx: &Scene, sortie: &mut Sortie) {
        if self.depart > 0.0 { self.attendre_le_repaire(cx, sortie) }
        if self.retour > 0.0 && !avant(cx.temps, self.retour) { self.rentrer(cx) }
    }

    pub fn lire_un_parchemin(&mut self, cx: &Scene, effet: &str) -> Refus {
        match effet { "retour" => self.lancer_le_retour(&cx.s.regles, cx.temps), "repaire" => self.lancer_le_repaire(cx), _ => Err(m("jeu.je_ne_peux_pas_utiliser_ca", &[])) }
    }
}

/// Les distances des tarifs sont celles des règles, pas celles de la carte.
pub fn distance_des_villes(r: &Regles, a: &str, b: &str) -> Option<f64> {
    let l = r.section("villes");
    let ou = |v: &str| l.get(v).map(|v| (n(&v["x"], 0.0), n(&v["y"], 0.0)));
    let ((ax, ay), (bx, by)) = (ou(a)?, ou(b)?);
    Some((ax - bx).hypot(ay - by))
}

fn prix_du_voyage(r: &Regles, de: &str, vers: &str, niveau: i64) -> i64 {
    let Some(d) = distance_des_villes(r, de, vers) else { return 0 };
    ((r.nombre("voyage", "prix_base", 30.0) + r.nombre("voyage", "prix_niveau", 4.0) * niveau as f64) * (d / 100.0).max(0.5)).round() as i64
}

/// À deux pas du téléporteur, devant lui d'abord, là où l'on peut lui parler.
fn pres_du_teleporteur(cx: &Contexte, pnjs: &Pnjs, ville: &str) -> Point {
    let c = &cx.s.carte;
    let place = |p: &crate::pnj::Pnj| [36.0, 48.0, 24.0].iter().flat_map(|d| [0.0f32, 0.6, -0.6, 1.2, -1.2, 1.8, -1.8, 2.4, -2.4, std::f32::consts::PI].map(|a| p.pos.plus(Point::new(-a.sin(), a.cos()), *d)))
        .find(|q| { let (x, y) = case_de(c, *q); c.passable(x, y, false) && p.joignable(c, *q) });
    pnjs.teleporteur(ville).and_then(place).unwrap_or_else(|| place_en_ville(cx.villes, ville))
}
