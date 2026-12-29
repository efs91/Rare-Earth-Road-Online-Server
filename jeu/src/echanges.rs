//! Les échanges entre deux joueurs (RpgWorld : _trade_*). Chacun dépose jusqu'à 5 objets et de l'or. Celui qui a proposé confirme d'abord, puis l'autre.
//! Rien ne quitte les sacs avant la fin : tout passe d'un coup, ou rien ne bouge.
use crate::{groupes::refus, joueur::Joueur, monde::{Monde, Sortie}, objets::{Refus, VraisDes}, perso::Objet, quetes::est_objet_de_quete, sol::{Tombe, a_cote}, vue::Id};
use commun::{dico, langue::m, variant::V};
use serde_json::json;

const OBJETS_MAX: usize = 5;
/// Pixels ; deux fois plus loin, l'échange est annulé.
const ECHANGE: f32 = 300.0;

/// Les objets sont notés tels qu'ils étaient en les déposant.
pub struct Cote { qui: Id, objets: Vec<Objet>, or: i64, ok: bool }
/// Le premier est celui qui a proposé.
pub struct Echange([Cote; 2]);

impl Joueur {
    /// Où est cet objet, s'il est toujours tel qu'il l'a déposé. Une pile a le droit d'avoir grandi, pas d'avoir diminué.
    fn case_de(&self, o: &Objet) -> Option<usize> { self.perso.inv.iter().position(|x| x.as_ref().is_some_and(|x| x.uid == o.uid && x.q >= o.q && *o == Objet { q: o.q, ..x.clone() })) }
}

impl Monde {
    /// Son échange, et son côté.
    fn echange_de(&self, id: Id) -> Option<(usize, usize)> { self.echanges.iter().enumerate().find_map(|(e, x)| x.0.iter().position(|c| c.qui == id).map(|c| (e, c))) }

    pub fn echanger(&mut self, i: usize, k: &str, t: Id, c: &V, sortie: &mut Sortie) -> Refus {
        let moi = self.joueurs[i].moi.id;
        match k {
            "trade_ask" => return self.proposer_un_echange(i, t),
            "trade_accept" => return self.accepter_l_echange(i),
            "trade_refuse" => { let de = std::mem::take(&mut self.joueurs[i].demandes.echange); return self.refuser(i, de, "jeu.ne_veut_pas_echanger", "warn") }
            "trade_cancel" => { let nom = self.joueurs[i].perso.nom.clone(); self.finir_l_echange(i, &m("jeu.a_annule_l_echange", &[&nom])); return Ok(()) }
            _ => {}
        }
        let Some((e, cote)) = self.echange_de(moi) else { return refus("jeu.aucun_echange_en_cours") };
        if k == "trade_ok" { return self.confirmer(i, e, cote, sortie) }
        let (r, p, x) = (&self.s.regles, &self.joueurs[i].perso, &mut self.echanges[e].0);
        match k {
            "trade_put" => {
                let Some(o) = p.case(c.get("i").ent().unwrap_or(-1)).and_then(|i| p.inv[i].as_ref()) else { return Ok(()) };
                if est_objet_de_quete(r, &o.id) { return refus("jeu.objet_de_quete") }
                let l = &mut x[cote].objets;
                l.retain(|x| x.uid != o.uid || x == o);   // entamé depuis : la nouvelle quantité remplace l'ancienne
                if l.contains(o) { return Ok(()) }
                if l.len() >= OBJETS_MAX { return Err(m("jeu.objets_au_maximum_dans_un", &[&OBJETS_MAX.to_string()])) }
                l.push(o.clone());
            }
            "trade_take" => { let u = c.get("u").ent(); x[cote].objets.retain(|o| Some(o.uid) != u) }
            "trade_gold" => {
                let n = c.get("n").ent().unwrap_or(0);
                if n > p.or { return Err(m("jeu.je_n_ai_que_pieces_d_or", &[&p.or.to_string()])) }
                x[cote].or = n.max(0);
            }
            _ => return Ok(()),
        }
        // L'offre a changé : les deux doivent confirmer à nouveau.
        for c in x { c.ok = false }
        Ok(())
    }

    fn proposer_un_echange(&mut self, i: usize, t: Id) -> Refus {
        let j = self.un_autre(i, t)?;
        let (moi, lui) = (&self.joueurs[i], &self.joueurs[j]);
        if lui.moi.mort { return refus("jeu.il_faut_choisir_un_autre_2") }
        if moi.en_echange || lui.en_echange { return refus("jeu.un_echange_est_deja_en_cours") }
        if moi.moi.pos.loin(lui.moi.pos) > ECHANGE { return Err(m("jeu.approche_toi_de_pour_echanger", &[&lui.perso.nom])) }
        let (id, texte) = (moi.moi.id, m("jeu.te_propose_un_echange", &[&moi.perso.nom]));
        self.joueurs[j].demandes.echange = id;
        self.proposer(i, j, "jeu.proposition_d_echange_envoyee_a", texte, "trade");
        Ok(())
    }

    fn accepter_l_echange(&mut self, i: usize) -> Refus {
        let de = std::mem::take(&mut self.joueurs[i].demandes.echange);
        let Some(j) = self.rang(de).filter(|j| *j != i && !self.joueurs[*j].moi.mort && !self.joueurs[*j].en_echange && !self.joueurs[i].en_echange) else { return refus("jeu.cette_proposition_n_est_plus") };
        if self.joueurs[j].moi.pos.loin(self.joueurs[i].moi.pos) > ECHANGE { return Err(m("jeu.est_trop_loin_pour_echanger", &[&self.joueurs[j].perso.nom])) }
        self.echanges.push(Echange([de, self.joueurs[i].moi.id].map(|qui| Cote { qui, objets: vec![], or: 0, ok: false })));
        for k in [i, j] { (self.joueurs[k].en_echange, self.joueurs[k].change) = (true, true) }
        let nom = self.joueurs[i].perso.nom.clone();
        self.dire(j, "jeu.accepte_l_echange", &[&nom], "ok");
        Ok(())
    }

    fn confirmer(&mut self, i: usize, e: usize, cote: usize, sortie: &mut Sortie) -> Refus {
        let Some(j) = self.rang(self.echanges[e].0[1 - cote].qui) else { return Ok(()) };
        if cote == 0 {
            self.echanges[e].0[0].ok = true;
            let nom = self.joueurs[i].perso.nom.clone();
            self.dire(j, "jeu.a_confirme_l_echange_a_toi_de", &[&nom], "ok");
            return Ok(());
        }
        if !self.echanges[e].0[0].ok { return Err(m("jeu.attends_que_confirme_d_abord", &[&self.joueurs[j].perso.nom])) }
        self.conclure([j, i], e, sortie);
        Ok(())
    }

    /// Tout passe d'un coup, ou rien ne bouge.
    fn conclure(&mut self, qui: [usize; 2], e: usize, sortie: &mut Sortie) {
        let s = self.s.clone();
        let (r, places) = (&s.regles, s.regles.places_du_sac());
        let mut cases: [Vec<usize>; 2] = Default::default();
        for (k, c) in self.echanges[e].0.iter().enumerate() {
            let j = &self.joueurs[qui[k]];
            match c.objets.iter().map(|o| j.case_de(o)).collect::<Option<Vec<_>>>() { Some(l) => cases[k] = l, None => return self.finir_l_echange(qui[0], &m("jeu.un_objet_a_bouge_echange_annule", &[])) }
            if j.perso.or < c.or { return self.finir_l_echange(qui[0], &m("jeu.pas_assez_d_or_echange_annule", &[])) }
        }
        // Les cases données se libèrent.
        let place = |k: usize| self.joueurs[qui[k]].perso.places_libres(r) + cases[k].iter().filter(|i| **i < places).count();
        if place(0) < cases[1].len() || place(1) < cases[0].len() { return self.finir_l_echange(qui[0], &m("jeu.un_des_sacs_est_trop_plein", &[])) }

        let fini = self.echanges.swap_remove(e).0;
        let donnes = [0, 1].map(|k| { let p = &mut self.joueurs[qui[k]].perso; cases[k].iter().filter_map(|i| p.inv[*i].take()).collect::<Vec<_>>() });
        let ids = qui.map(|i| self.joueurs[i].perso.id.clone());
        for k in 0..2 {
            let (j, autre) = (&mut self.joueurs[qui[k]], 1 - k);
            j.perso.or += fini[autre].or - fini[k].or;
            j.journal.fait(json!(["echange", ids[autre], { "donne": donnes[k], "recoit": donnes[autre], "or": fini[autre].or - fini[k].or }]));
            for mut o in donnes[autre].clone() {
                j.recevoir_un_objet(r, &mut o);
                if o.q > 0 { sortie.chutes.push(Tombe { pos: a_cote(&s.carte, j.moi.pos, &mut VraisDes), objet: o, pour: ids[k].clone() }) }
            }
            j.en_echange = false;
            j.recalculer(r);   // les deux sont sauvegardés ensemble, tout de suite
            self.dire(qui[k], "jeu.echange_reussi", &[], "ok");
        }
    }

    pub fn finir_l_echange(&mut self, i: usize, pourquoi: &str) {
        let Some((e, _)) = self.echange_de(self.joueurs[i].moi.id) else { return };
        let temps = self.temps;
        for c in self.echanges.swap_remove(e).0 {
            let Some(j) = self.rang(c.qui).map(|j| &mut self.joueurs[j]) else { continue };
            (j.en_echange, j.change) = (false, true);
            j.dire(pourquoi, "warn", temps);
        }
    }

    /// Annulé si l'un s'éloigne ou tombe K.O.
    pub fn surveiller_les_echanges(&mut self) {
        let finis: Vec<usize> = self.echanges.iter().filter_map(|x| {
            let [a, b] = [0, 1].map(|k| self.rang(x.0[k].qui));
            let (a, b) = (a?, b?);
            let (x, y) = (&self.joueurs[a].moi, &self.joueurs[b].moi);
            (x.mort || y.mort || x.pos.loin(y.pos) > ECHANGE * 2.0).then_some(a)
        }).collect();
        for i in finis { self.finir_l_echange(i, &m("jeu.trop_loin_echange_annule", &[])) }
    }

    pub fn vue_de_l_echange(&self, j: &Joueur) -> V {
        let Some((e, cote)) = self.echange_de(j.moi.id).filter(|_| j.en_echange) else { return V::Dico(vec![]) };
        let x = &self.echanges[e].0;
        let Some(lui) = self.rang(x[1 - cote].qui).map(|i| &self.joueurs[i]) else { return V::Dico(vec![]) };
        // Les objets tels qu'ils sont maintenant : une pile entamée se voit.
        let vue = |c: &Cote, j: &Joueur| {
            let l: Vec<V> = c.objets.iter().filter_map(|o| j.perso.inv.iter().flatten().find(|x| x.uid == o.uid)).map(|o| V::from(&json!(o))).collect();
            dico! { "items" => l, "or" => c.or, "ok" => c.ok }
        };
        dico! { "avec" => &lui.perso.nom, "init" => cote == 0, "moi" => vue(&x[cote], j), "lui" => vue(&x[1 - cote], lui) }
    }
}
