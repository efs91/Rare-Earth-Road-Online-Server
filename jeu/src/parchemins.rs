//! Les parchemins qui refont le personnage : son corps (version 3D), une compétence, ses points de STR ou d'INT
//! (RpgWorld : _set_body, _offrir_la_refonte, _lire_a_la_main). Toujours lus à la main, jamais par un programme.
use crate::{catalogue::Catalogue, groupes::refus, joueur::{But, Joueur}, monde::Contexte, objets::Refus, perso::{Objet, Perso}, regles::Regles};
use commun::{langue::m, variant::V};
use serde_json::{Value, json};

/// Celui qu'on offre se lit d'abord ; l'autre s'achète.
const REFONTE: [&str; 2] = ["parchemin_apparence_offert", "parchemin_apparence"];
const OFFERT: &str = "cadeau_3d";

impl Perso {
    fn jamais_joue(&self) -> bool { self.niveau <= 1 && self.xp == 0 }

    /// Ce qu'une compétence a coûté, tous ses rangs compris.
    pub fn sp_rendus(&self, c: &Catalogue, sid: &str) -> i64 {
        let rang = self.competences.get(sid).copied().unwrap_or(0);
        c.competences.get(sid).map_or(0, |d| (1..=rang).map(|r| d.prix(r)).sum())
    }

    fn oter_de_la_barre(&mut self, sid: &str) {
        let Some(Value::Array(b)) = self.autres.get_mut("barre") else { return };
        for case in b.iter_mut().filter(|c| c["t"] == "skill" && c["id"] == sid) { *case = json!({}) }
    }
}

impl Joueur {
    /// Son jeu est en 3D. S'il a déjà joué sans jamais choisir son corps (un personnage né dans la version 2D), il reçoit un parchemin
    /// de refonte, une seule fois. Sac plein : à sa prochaine entrée.
    pub fn arriver_en_3d(&mut self, r: &Regles, temps: f64) {
        self.en_3d = true;
        let p = &self.perso;
        if p.corps().is_some() || p.jamais_joue() || p.autres.contains_key(OFFERT) { return }
        if self.recevoir_un_objet(r, &mut Objet::simple(REFONTE[0], 1)) == 0 { return self.dire(&m("jeu.refonte_sac_plein", &[]), "warn", temps) }
        self.perso.autres.insert(OFFERT.into(), true.into());
        self.dire(&m("jeu.refonte_offerte", &[]), "ok", temps);
    }

    /// À la page de création, c'est gratuit ; ensuite, il faut un parchemin de refonte.
    pub fn choisir_son_corps(&mut self, r: &Regles, corps: &V, temps: f64) -> Refus {
        if !matches!(corps, V::Dico(_)) { return refus("jeu.apparence_invalide") }
        let creation = self.perso.corps().is_none() && self.perso.jamais_joue();
        if !creation && !REFONTE.iter().any(|id| self.depenser(r, id)) { return refus("jeu.refonte_il_faut") }
        self.perso.changer_le_corps(corps);
        self.morpho = self.perso.numero_du_corps();
        self.a_sauver = true;
        if !creation { self.dire(&m("jeu.refonte_faite", &[]), "ok", temps) }
        Ok(())
    }

    /// « i » : la case du parchemin ; « choix » : la compétence à remettre à zéro.
    pub fn lire_a_la_main(&mut self, cx: &Contexte, i: usize, effet: &str, choix: &str) -> Refus {
        if self.source_programme { return refus("jeu.parchemin_a_la_main") }
        match effet {
            "competence" => self.oublier_une_competence(cx, i, choix),
            "str" | "int" => self.reprendre_ses_points(cx, i, effet),
            _ => refus("jeu.parchemin_en_3d"),   // la version 3D ouvre sa page, puis envoie « corps »
        }
    }

    fn oublier_une_competence(&mut self, cx: &Contexte, i: usize, sid: &str) -> Refus {
        let (r, c) = (&cx.s.regles, &cx.s.regles.c);
        let Some(s) = c.competences.get_index_of(sid).filter(|_| self.perso.competences.get(sid).is_some_and(|rang| *rang > 0)) else { return refus("jeu.parchemin_choisir") };
        let sp = self.perso.sp_rendus(c, sid);
        self.prendre(r, i, 1);
        self.perso.competences.shift_remove(sid);
        self.perso.sp += sp;
        self.perso.oter_de_la_barre(sid);
        self.attend.retain(|(k, ..)| *k != s);
        if matches!(self.but, But::Lancer { s: x, .. } if x == s) { self.vouloir(But::Rien) }
        self.recalculer(r);
        self.dire(&m("jeu.parchemin_competence_fait", &[&c.competences[s].label, &sp.to_string()]), "ok", cx.temps);
        Ok(())
    }

    fn reprendre_ses_points(&mut self, cx: &Contexte, i: usize, quoi: &str) -> Refus {
        let (r, p) = (&cx.s.regles, &mut self.perso);
        let depart = r.nombre("stats", &format!("{quoi}_depart"), 10.0) as i64;
        let stat = if quoi == "str" { &mut p.force } else { &mut p.intelligence };
        let (nom, points) = (quoi.to_uppercase(), *stat - depart);
        if points <= 0 { return Err(m("jeu.parchemin_aucun_point", &[&nom])) }
        (*stat, p.points) = (depart, p.points + points);
        self.prendre(r, i, 1);
        self.recalculer(r);
        self.dire(&m(if quoi == "str" { "jeu.parchemin_points_fait" } else { "jeu.parchemin_points_fait_int" }, &[&nom, &depart.to_string(), &points.to_string()]), "ok", cx.temps);
        Ok(())
    }
}

#[cfg(test)]
mod essais {
    use super::*;
    use crate::{chemin::Point, essais::socle, monde::{Foule, Lien, Numeros}, quetes::est_objet_de_quete};
    use commun::dico;

    fn joueur(niveau: i64) -> Joueur {
        let r = &socle().regles;
        let mut p = Box::new(Perso::nouveau(r, "p1".into(), "u1".into(), "Essai", ""));
        p.niveau = niveau;
        Joueur::nouveau(r, &[], 10, p, Point::new(0.0, 0.0), "fr".into(), Lien { numero: 0, sortie: tokio::sync::mpsc::channel(1).0, couper: Default::default() })
    }
    fn a(j: &Joueur, id: &str) -> i64 { j.perso.combien(id) }
    fn corps(age: f64) -> V { dico! { "macros" => dico! { "age" => age } } }

    /// Un seul parchemin offert, jamais perdu si le sac est plein, et la page de création reste gratuite.
    #[test]
    fn la_refonte_offerte() {
        let s = socle();
        let r = &s.regles;
        assert!(est_objet_de_quete(r, REFONTE[0]) && !est_objet_de_quete(r, REFONTE[1]));
        let mut neuf = joueur(1);
        neuf.arriver_en_3d(r, 1.0);
        assert_eq!(a(&neuf, REFONTE[0]), 0, "un nouveau passe par la page de création");
        assert!(neuf.choisir_son_corps(r, &corps(0.3), 1.0).is_ok());
        assert!(neuf.choisir_son_corps(r, &corps(0.4), 1.0).is_err(), "la deuxième fois, il faut un parchemin");
        let mut j = joueur(12);
        let sac = std::mem::replace(&mut j.perso.inv, vec![Some(Objet::simple("epee_1", 1)); r.places_du_sac()]);
        j.arriver_en_3d(r, 1.0);
        assert_eq!(a(&j, REFONTE[0]), 0);
        j.perso.inv = sac;
        for _ in 0..3 { j.arriver_en_3d(r, 2.0) }
        assert_eq!(a(&j, REFONTE[0]), 1);
        j.recevoir_un_objet(r, &mut Objet::simple(REFONTE[1], 2));
        for (offerts, achetes) in [(0, 2), (0, 1), (0, 0)] {
            assert!(j.choisir_son_corps(r, &corps(0.6), 3.0).is_ok());
            assert_eq!((a(&j, REFONTE[0]), a(&j, REFONTE[1])), (offerts, achetes), "l'offert d'abord");
        }
        assert!(j.choisir_son_corps(r, &corps(0.7), 3.0).is_err());
        j.arriver_en_3d(r, 4.0);
        assert_eq!(a(&j, REFONTE[0]), 0, "un seul cadeau");
    }

    /// Chaque compétence rend ce qu'elle a coûté, STR et INT rendent leurs points : rien de gagné, rien de perdu, un parchemin à chaque fois.
    #[test]
    fn rien_de_perdu_en_remettant_a_zero() {
        let s = socle();
        let r = &s.regles;
        let detours = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
        let (foule, numeros) = (Foule::default(), Numeros::default());
        let cx = Contexte { s: &s, detours: &detours, villes: &[], foule: &foule, groupes: crate::monde::sans_groupes(), numeros: &numeros, temps: 5.0, pas: 1 };
        for (sid, d) in &r.c.competences {
            let mut j = joueur(100);
            let paye: i64 = (1..=d.rangs).map(|x| d.prix(x)).sum();
            j.perso.competences.insert(sid.clone(), d.rangs);
            j.perso.inv[5] = Some(Objet::simple("parchemin_competence", 2));
            j.perso.changer_la_barre(&V::Liste(vec![dico! { "t" => "skill", "id" => sid }]));
            assert!(j.lire_a_la_main(&cx, 5, "competence", "rien").is_err() && a(&j, "parchemin_competence") == 2);
            j.source_programme = true;
            assert!(j.lire_a_la_main(&cx, 5, "competence", sid).is_err() && a(&j, "parchemin_competence") == 2);
            j.source_programme = false;
            assert!(j.lire_a_la_main(&cx, 5, "competence", sid).is_ok());
            assert_eq!((j.perso.sp, a(&j, "parchemin_competence"), j.perso.competences.len()), (paye, 1, 0), "{sid}");
            assert!(!j.perso.barre(r).json().to_string().contains(sid.as_str()));
            assert!(j.lire_a_la_main(&cx, 5, "competence", sid).is_err() && a(&j, "parchemin_competence") == 1);
        }
        let mut j = joueur(50);
        (j.perso.force, j.perso.intelligence, j.perso.points) = (110, 40, 7);
        for (id, quoi, apres) in [("parchemin_force", "str", (10, 40, 107)), ("parchemin_intelligence", "int", (10, 10, 137))] {
            j.perso.inv[5] = Some(Objet::simple(id, 2));
            assert!(j.lire_a_la_main(&cx, 5, quoi, "").is_ok());
            assert_eq!((j.perso.force, j.perso.intelligence, j.perso.points), apres);
            assert!(j.lire_a_la_main(&cx, 5, quoi, "").is_err() && a(&j, id) == 1, "plus rien à rendre : il garde son parchemin");
        }
    }

    /// Les nouveaux n'ont plus la case du parchemin de retour ; ceux d'avant la gardent.
    #[test]
    fn la_barre_de_depart() {
        let r = &socle().regles;
        let mut j = joueur(1);
        let retour = |j: &Joueur| j.perso.barre(r).json().to_string().contains("parchemin_retour");
        assert!(!retour(&j));
        j.perso.autres.remove("barre_v");
        assert!(retour(&j));
    }
}
