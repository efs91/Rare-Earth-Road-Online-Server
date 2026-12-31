//! Ce qui se fait à plusieurs : groupes, butin partagé et duels (RpgWorld : _party_*, _share_pickup, _duel_*).
//! Ces ordres changent plusieurs joueurs à la fois : le monde les traite un par un, avant le tour de chacun.
use crate::{chemin::Point, joueur::{But, Joueur}, monde::{Foule, Monde, PROCHES_FULL, Sortie}, objets::Refus, sol::{Chute, OR}, vue::{Effet, Id}};
use commun::{dico, langue::m, liste, variant::V};

const GROUPE_MAX: usize = 6;
/// Pixels, pour accepter un duel.
const DUEL: f32 = 600.0;

pub struct Groupe { pub chef: Id, pub membres: Vec<Id>, pub full: bool, /** À qui le prochain objet. */ tour: usize }

/// Qui lui a proposé quoi, en dernier (0 : personne).
#[derive(Default, PartialEq, Clone, Copy)]
pub struct Demandes { pub groupe: Id, pub duel: Id, pub echange: Id, pub guilde: Id }

impl Demandes {
    /// Vrai : il y en avait une de lui.
    pub fn oublier(&mut self, id: Id) -> bool {
        let avant = *self;
        for d in [&mut self.groupe, &mut self.duel, &mut self.echange, &mut self.guilde] { if *d == id { *d = 0 } }
        *self != avant
    }
}

pub fn a_plusieurs(c: &V) -> bool {
    let k = c.get("k").texte();
    matches!(k, "revive" | "ping" | "goods_sell" | "prog_save" | "prog_load" | "prog_del") || ["party_", "duel_", "trade_", "guild_", "market_"].iter().any(|p| k.starts_with(p)) || k.starts_with("stock_") && c.get("g").vrai(false)
}

pub fn refus<T>(code: &str) -> Result<T, String> { Err(m(code, &[])) }

impl Monde {
    pub fn rang(&self, id: Id) -> Option<usize> { if id == 0 { None } else { self.joueurs.iter().position(|j| j.moi.id == id) } }
    /// Le joueur visé, qui n'est pas lui-même.
    pub fn un_autre(&self, i: usize, id: Id) -> Result<usize, String> { self.rang(id).filter(|j| *j != i).ok_or_else(|| m("jeu.il_faut_choisir_un_autre_2", &[])) }
    pub fn dire(&mut self, i: usize, code: &str, valeurs: &[&str], genre: &str) { let temps = self.temps; self.joueurs[i].dire(&m(code, valeurs), genre, temps) }

    /// Une proposition d'un joueur à un autre.
    pub fn proposer(&mut self, i: usize, j: usize, envoye: &str, recu: String, quoi: &str) {
        let (moi, lui, temps) = (self.joueurs[i].perso.nom.clone(), self.joueurs[j].perso.nom.clone(), self.temps);
        self.dire(i, envoye, &[&lui], "info");
        self.joueurs[j].dire(&recu, "ok", temps);
        self.joueurs[j].evenement(dico! { "k" => quoi, "from" => moi }, temps);
    }

    /// Un ordre qui en change plusieurs.
    pub fn a_plusieurs(&mut self, i: usize, c: &V, sortie: &mut Sortie) {
        if self.joueurs[i].moi.mort && !c.get("k").texte().starts_with("prog_") { return }
        let k = c.get("k").texte();
        let t = c.get("t").ent().and_then(|x| Id::try_from(x).ok()).unwrap_or(0);
        let fait = match k {
            "revive" => { self.relever(i, t); Ok(()) }
            "prog_save" | "prog_load" | "prog_del" => self.programmes_gardes(i, k, c.get("nom").texte()),
            "ping" => { self.montrer_un_point(i, c); Ok(()) }
            "goods_sell" => self.vendre_des_caisses(i, c.get("g").texte(), sortie),
            "party_invite" => self.inviter(i, t),
            "party_accept" => self.accepter_le_groupe(i),
            "party_refuse" => { let de = std::mem::take(&mut self.joueurs[i].demandes.groupe); self.refuser(i, de, "jeu.ne_veut_pas_rejoindre_le_groupe", "info") }
            "party_leave" => { self.quitter_le_groupe(i); Ok(()) }
            "party_mode" => self.changer_le_partage(i, c.get("mode").texte() == "full"),
            "duel_ask" => self.defier(i, t),
            "duel_accept" => self.accepter_le_duel(i),
            "duel_refuse" => { let de = std::mem::take(&mut self.joueurs[i].demandes.duel); self.refuser(i, de, "jeu.ne_veut_pas_de_duel", "info") }
            _ if k.starts_with("trade_") => self.echanger(i, k, t, c, sortie),
            _ if k.starts_with("market_") => self.ordre_du_marche(i, k, c),
            _ => self.ordre_de_guilde(i, k, t, c),
        };
        let temps = self.temps;
        self.joueurs[i].conclure(fait, temps);
        self.joueurs[i].change = true;
    }

    pub fn refuser(&mut self, i: usize, de: Id, code: &str, genre: &str) -> Refus {
        let moi = self.joueurs[i].perso.nom.clone();
        if let Some(j) = self.rang(de) { self.dire(j, code, &[&moi], genre) }
        Ok(())
    }

    /// Un point sur la carte, vu par lui et par son groupe.
    fn montrer_un_point(&mut self, i: usize, c: &V) {
        let (Some(x), Some(y)) = (c.get("x").reel(), c.get("y").reel()) else { return };
        let borne = |x: f64, cases: i32| x.clamp(0.0, cases as f64 * crate::chemin::TUILE as f64);
        let e = dico! { "k" => "ping", "x" => borne(x, self.s.carte.largeur), "y" => borne(y, self.s.carte.hauteur), "nom" => &self.joueurs[i].perso.nom };
        for j in self.membres(i) { let temps = self.temps; self.joueurs[j].evenement(e.clone(), temps) }
    }

    // -------------------------------------------------------- groupes

    /// Tous ceux de son groupe, lui compris.
    fn membres(&self, i: usize) -> Vec<usize> { match self.groupes.get(&self.joueurs[i].groupe) { Some(g) => g.membres.iter().filter_map(|id| self.rang(*id)).collect(), None => vec![i] } }

    /// Ceux de son groupe encore debout et proches, lui compris.
    pub fn proches(&self, i: usize, loin: f32) -> Vec<usize> {
        let ici = self.joueurs[i].moi.pos;
        self.membres(i).into_iter().filter(|j| *j == i || { let x = &self.joueurs[*j].moi; !x.mort && x.pos.loin(ici) <= loin }).collect()
    }

    fn inviter(&mut self, i: usize, t: Id) -> Refus {
        let j = self.un_autre(i, t)?;
        if self.joueurs[j].groupe != 0 { return Err(m("jeu.est_deja_dans_un_groupe", &[&self.joueurs[j].perso.nom])) }
        if self.membres(i).len() >= GROUPE_MAX { return Err(m("jeu.mon_groupe_est_complet", &[&GROUPE_MAX.to_string()])) }
        self.joueurs[j].demandes.groupe = self.joueurs[i].moi.id;
        self.proposer(i, j, "jeu.invitation_envoyee_a", m("jeu.t_invite_dans_son_groupe", &[&self.joueurs[i].perso.nom]), "invite");
        Ok(())
    }

    fn accepter_le_groupe(&mut self, i: usize) -> Refus {
        let de = std::mem::take(&mut self.joueurs[i].demandes.groupe);
        let Some(chef) = self.rang(de) else { return refus("jeu.cette_invitation_n_est_plus") };
        self.quitter_le_groupe(i);
        if self.joueurs[chef].groupe == 0 {
            self.dernier_groupe += 1;
            self.groupes.insert(self.dernier_groupe, Groupe { chef: de, membres: vec![de], full: false, tour: 0 });
            self.joueurs[chef].groupe = self.dernier_groupe;
        }
        let (id, moi) = (self.joueurs[chef].groupe, self.joueurs[i].moi.id);
        let g = self.groupes.get_mut(&id).expect("groupe");
        if g.membres.len() >= GROUPE_MAX { return refus("jeu.ce_groupe_est_complet") }
        g.membres.push(moi);
        (self.joueurs[i].groupe, self.joueurs[i].full) = (id, g.full);
        self.dire_au_groupe(i, "jeu.rejoint_le_groupe", &[&self.joueurs[i].perso.nom.clone()], "ok");
        Ok(())
    }

    fn dire_au_groupe(&mut self, i: usize, code: &str, valeurs: &[&str], genre: &str) { for j in self.membres(i) { self.dire(j, code, valeurs, genre) } }

    fn changer_le_partage(&mut self, i: usize, full: bool) -> Refus {
        let (id, moi) = (self.joueurs[i].groupe, self.joueurs[i].moi.id);
        let Some(g) = self.groupes.get_mut(&id).filter(|g| g.chef == moi) else { return refus("jeu.seul_le_chef_du_groupe_choisit") };
        g.full = full;
        for j in self.membres(i) { self.joueurs[j].full = full }
        self.dire_au_groupe(i, if full { "jeu.partage_du_groupe_full_share_xp" } else { "jeu.partage_du_groupe_normal_xp" }, &[], "ok");
        Ok(())
    }

    pub fn quitter_le_groupe(&mut self, i: usize) {
        let (id, moi, nom) = (std::mem::take(&mut self.joueurs[i].groupe), self.joueurs[i].moi.id, self.joueurs[i].perso.nom.clone());
        (self.joueurs[i].full, self.joueurs[i].change) = (false, true);
        let Some(mut g) = self.groupes.remove(&id) else { return };
        g.membres.retain(|x| *x != moi);
        let reste: Vec<usize> = g.membres.iter().filter_map(|x| self.rang(*x)).collect();
        for &j in &reste { self.dire(j, "jeu.a_quitte_le_groupe", &[&nom], "info"); self.joueurs[j].change = true }
        if g.membres.len() <= 1 { for j in reste { (self.joueurs[j].groupe, self.joueurs[j].full) = (0, false) } return }
        if g.chef == moi { g.chef = g.membres[0] }
        self.groupes.insert(id, g);
    }

    /// Partage complet : l'or est divisé, l'objet va au membre suivant, à tour de rôle. Vrai : tout est pris.
    pub fn partager(&mut self, i: usize, x: &mut Chute, sortie: &mut Sortie) -> bool {
        let l = self.proches(i, PROCHES_FULL);
        if !self.joueurs[i].full || l.len() < 2 || !x.permis(&self.joueurs[i].perso.id, self.temps) { return false }
        let (s, temps) = (self.s.clone(), self.temps);
        let r = &s.regles;
        if x.objet.id == OR {
            let (q, nb) = (x.objet.q, l.len() as i64);
            for j in l {
                let part = q / nb + if j == i { q % nb } else { 0 };
                if part > 0 { self.joueurs[j].payer(part, "partage"); self.joueurs[j].montrer(24.0, m("jeu.or", &[&part.to_string()]), "gold", sortie) }
            }
            return true;
        }
        let id = self.joueurs[i].groupe;
        let debut = self.groupes[&id].tour;
        for k in 0..l.len() {
            let j = l[(debut + k) % l.len()];
            let avant = x.objet.q;
            let mis = self.joueurs[j].recevoir_un_objet(r, &mut x.objet);
            if mis <= 0 { continue }   // sac plein : au suivant
            self.joueurs[j].noter_un_objet(&x.objet, mis);
            if r.pile(&x.objet.id) <= 1 { self.joueurs[j].urgent = true }
            let (nom, lui) = (x.objet.nom(r), self.joueurs[j].perso.nom.clone());
            let quoi = if avant > 1 { format!("{nom} ×{mis}") } else { nom.clone() };
            for &q in &l { self.joueurs[q].ecrire(&if q == j { m("jeu.je_recois_partage", &[&quoi]) } else { m("jeu.recoit_partage", &[&lui, &quoi]) }, "info", temps) }
            self.joueurs[j].montrer(24.0, nom, "item", sortie);
            if x.objet.q <= 0 { self.groupes.get_mut(&id).expect("groupe").tour = debut + k + 1; return true }
        }
        false   // tous les sacs sont pleins : ramassage normal
    }

    // -------------------------------------------------------- duels

    fn defier(&mut self, i: usize, t: Id) -> Refus {
        let j = self.un_autre(i, t)?;
        if self.joueurs[i].duel != 0 || self.joueurs[j].duel != 0 { return refus("jeu.un_duel_est_deja_en_cours") }
        if [i, j].iter().any(|k| self.joueurs[*k].en_ville(&self.s.carte)) { return refus("jeu.pas_de_duel_en_ville_sortez_des") }
        self.joueurs[j].demandes.duel = self.joueurs[i].moi.id;
        self.proposer(i, j, "jeu.defi_envoye_a", m("jeu.te_propose_un_duel_amical", &[&self.joueurs[i].perso.nom]), "duel");
        Ok(())
    }

    fn accepter_le_duel(&mut self, i: usize) -> Refus {
        let de = std::mem::take(&mut self.joueurs[i].demandes.duel);
        let Some(j) = self.rang(de).filter(|j| !self.joueurs[*j].moi.mort && self.joueurs[*j].duel == 0 && self.joueurs[i].duel == 0) else { return refus("jeu.ce_defi_n_est_plus_valable") };
        if self.joueurs[j].moi.pos.loin(self.joueurs[i].moi.pos) > DUEL { return Err(m("jeu.est_trop_loin_pour_un_duel", &[&self.joueurs[j].perso.nom])) }
        let noms = [i, j].map(|k| self.joueurs[k].perso.nom.clone());
        for (a, b) in [(i, j), (j, i)] {
            let lui = self.joueurs[b].moi.id;
            (self.joueurs[a].duel, self.joueurs[a].cible, self.joueurs[a].change) = (lui, lui, true);
            self.dire(a, "jeu.duel_contre_le_premier_a_1", &[&noms[0], &noms[1]], "ok");
        }
        Ok(())
    }

    /// Fin d'un duel. Sans gagnant : il est interrompu.
    pub fn finir_le_duel(&mut self, i: usize, gagnant: Option<Id>, sortie: &mut Sortie) {
        let Some(j) = self.rang(self.joueurs[i].duel) else { return };
        let nom = gagnant.and_then(|g| self.rang(g)).map(|g| self.joueurs[g].perso.nom.clone());
        for k in [i, j] {
            let x = &mut self.joueurs[k];
            if matches!(x.but, But::Attaquer(_) | But::Lancer { .. }) { x.vouloir(But::Rien) }
            (x.duel, x.cible, x.change) = (0, 0, true);
            match &nom { Some(nom) => self.dire(k, "jeu.duel_termine_a_gagne", &[nom], "ok"), None => self.dire(k, "jeu.duel_interrompu", &[], "info") }
            let x = &self.joueurs[k];
            if gagnant == Some(x.moi.id) { sortie.effets.push(Effet::new(x.moi.pos.plus(Point::new(0.0, -46.0), 1.0), m("jeu.victoire", &[]), "level")) }
        }
    }

    // -------------------------------------------------------- ce que chacun voit

    /// Ce que sa fiche dit des autres : son groupe, ce qu'on lui propose, son duel, son échange, sa guilde. Vide : rien n'a changé.
    pub fn liens(&self, i: usize, foule: &Foule) -> Vec<(&'static str, V)> {
        let j = &self.joueurs[i];
        let mut l = vec![];
        if j.change || j.lie() {
            let nom = |id: Id| V::from(foule.rang(id).map_or("", |k| &self.joueurs[k].perso.nom));
            let g = self.groupes.get(&j.groupe);
            let autres = g.into_iter().flat_map(|g| &g.membres).filter(|id| **id != j.moi.id).filter_map(|id| foule.rang(*id)).map(|k| {
                let (x, p) = (&self.joueurs[k].moi, &self.joueurs[k].perso);
                liste![x.id, &p.nom, x.vie.round(), x.vie_max, p.niveau_vu(), x.mort, x.pos.x.round() as f64, x.pos.y.round() as f64]
            }).collect::<Vec<_>>();
            let guilde = foule.rang(j.demandes.guilde).map_or("", |k| &self.joueurs[k].guilde);
            l.extend([("groupe", autres.into()), ("chef", g.is_some_and(|g| g.chef == j.moi.id).into()), ("partage", if j.full { "full" } else { "normal" }.into()), ("invite", nom(j.demandes.groupe)),
                ("duel_demande", nom(j.demandes.duel)), ("duel", j.duel.into()), ("echange", self.vue_de_l_echange(j)), ("echange_demande", nom(j.demandes.echange)),
                ("guilde_demande", liste![nom(j.demandes.guilde), guilde]), ("guilde_attente", self.attente_de_guilde(j).into())]);
        }
        if j.change || j.guilde_a_montrer { l.push(("guilde", self.vue_de_la_guilde(j))) }
        if j.marche_a_montrer { l.push(("marche", self.vue_du_marche(j))) }
        l
    }
}

impl Joueur {
    /// Quelque chose le lie à d'autres : cette partie de sa fiche change sans lui.
    fn lie(&self) -> bool { self.groupe != 0 || self.duel != 0 || self.en_echange || self.demandes != Demandes::default() || self.attend_une_guilde }
}
