//! Les familiers : ils suivent leur maître, ramassent ou soignent, et portent un sac de 30 places (RpgWorld : _spawn_pet, _tick_pet, _pet_*, _transfer).
//! Le sac appartient au personnage : c'est le même pour tous ses familiers.
use crate::{chemin::Point, combat::{Action, Combattant}, joueur::Joueur, marche::{Marche, Marcheur}, monde::{Contexte, Numeros, PROCHES_FULL, Scene, Sortie}, monstres::fins, objets::{Refus, accepte, occupee, rien_ici, sac_plein},
    perso::{Cases, Objet, Perso, SACOCHE}, quetes::est_objet_de_quete, regles::{Regles, t}, sol::{Chute, OR, est_une_marchandise}, vue::{Id, Ligne, dixieme}};
use commun::{dico, langue::m, variant::V};

/// Trop loin de son maître (il s'est téléporté) : il le rejoint d'un coup (pixels).
const PERDU: f32 = 600.0;
const RAMASSE: f32 = 22.0;

pub struct Familier {
    pub moi: Combattant,
    marche: Marche,
    /// Son numéro dans regles.json.
    genre: usize,
    /// Ce qu'il va ramasser.
    vise: Id,
    pause: f64,
    /// Quand il a dit que les sacs sont pleins.
    plein_a: f64,
}

/// La ligne d'un familier ou d'un transport, pour les jeux.
pub fn ligne_d_animal(c: &Combattant, genre: &str, nom: &str, couleur: &str, temps: f64) -> Ligne {
    let v = vec![c.id.into(), "pet".into(), genre.into(), dixieme(c.pos.x as f64), dixieme(c.pos.y as f64), dixieme(c.vie), dixieme(c.vie_max), c.niveau.into(), c.drapeaux(temps).into(), c.face.into(),
        "".into(), nom.into(), couleur.into(), "normal".into(), 0.into(), dixieme(c.action_a), (c.action as i32).into(), V::Vec2(c.direction.x, c.direction.y), dixieme(c.touche_a), dixieme(c.chute_a), fins(&c.etats)];
    Ligne { id: c.id, v, corps: None }
}

/// Le sifflet d'un familier ne va jamais dans son sac : le familier parti, on ne pourrait plus le reprendre.
fn est_un_sifflet(r: &Regles, id: &str) -> bool { r.objet(id)["type"] == "familier" }
fn a_de_la_place(r: &Regles, p: &Option<Objet>, o: &Objet) -> bool { p.as_ref().is_none_or(|p| p.id == o.id && p.plus == o.plus && p.q < r.pile(&o.id)) }

/// Pose n objets d'une case dans les cases « ou » : sur les piles du même objet, puis dans les cases libres. Rend ce qui n'est pas entré.
fn transferer(r: &Regles, uid: &mut i64, de: &mut Option<Objet>, vers: &mut Cases, ou: &[usize], n: i64) -> i64 {
    let Some(mut o) = de.take() else { return 0 };
    let (max, mut reste) = (r.pile(&o.id), n);
    if max > 1 {
        for p in ou.iter().filter_map(|k| vers[*k].as_ref().filter(|p| p.id == o.id && p.plus == o.plus).map(|_| *k)).collect::<Vec<_>>() {
            let p = vers[p].as_mut().expect("pile");
            let x = reste.min(max - p.q).max(0);
            (p.q, o.q, reste) = (p.q + x, o.q - x, reste - x);
        }
    }
    for &k in ou {
        if reste <= 0 { break }
        if vers[k].is_some() { continue }
        if reste == o.q { vers[k] = Some(o); return 0 }   // l'objet lui-même change de sac
        vers[k] = Some(Objet { q: reste, uid: *uid, ..o.clone() });
        *uid += 1;
        (o.q, reste) = (o.q - reste, 0);
    }
    if o.q > 0 { *de = Some(o) }
    reste
}

impl Familier { pub fn arriver(&mut self, p: Point) { self.moi.pos = p; self.marche.oublier() } }

impl Perso {
    fn places_du_familier(r: &Regles) -> usize { r.nombre("inventaire", "familier", 30.0) as usize }
    /// Le sac existe et a toutes ses places ; un sifflet rangé là avant cette règle revient dans le sac du personnage.
    pub fn ouvrir_le_sac_du_familier(&mut self, r: &Regles) {
        let sac = self.fam_sac.get_or_insert_default();
        if sac.len() < Self::places_du_familier(r) { sac.resize(Self::places_du_familier(r), None) }
        let ou: Vec<usize> = (0..r.places_du_sac().min(self.inv.len())).collect();
        for case in sac { if let Some(q) = case.as_ref().filter(|o| est_un_sifflet(r, &o.id)).map(|o| o.q) { transferer(r, &mut self.uid, case, &mut self.inv, &ou, q); } }
    }
    pub fn garde(&self) -> bool { self.autres.get("fam_garde").is_some_and(|x| x == true) }

    /// Donner (« donne ») un objet au familier, ou le lui reprendre. « vers » : la case d'arrivée, ou -1. « n » : combien (0 : tout). Sur une case occupée par autre chose, on échange.
    pub fn echanger_avec_le_familier(&mut self, r: &Regles, donne: bool, i: i64, vers: i64, n: i64) -> Refus {
        let mut sac = self.fam_sac.take().unwrap_or_default();
        let fait = self.echanger_avec(r, &mut sac, donne, i, vers, n);
        self.fam_sac = Some(sac);
        fait
    }
    fn echanger_avec(&mut self, r: &Regles, sac: &mut Cases, donne: bool, i: i64, a: i64, n: i64) -> Refus {
        let places = r.places_du_sac();
        let (de, vers) = if donne { (&mut self.inv, sac) } else { (sac, &mut self.inv) };
        let i = occupee(de, i).ok_or_else(rien_ici)?;
        let o = de[i].as_ref().expect("case pleine");
        if est_objet_de_quete(r, &o.id) { return Err(m("jeu.objet_de_quete", &[])) }
        if donne && est_un_sifflet(r, &o.id) { return Err(m("jeu.pas_de_familier_dans_son_sac", &[])) }
        let q = if n <= 0 { o.q } else { n.min(o.q) };
        let mut ou: Vec<usize> = (0..if donne { vers.len() } else { places.min(vers.len()) }).collect();
        if !donne && let Some(k) = SACOCHE.iter().position(|x| *x == o.id).map(|k| places + k).filter(|k| *k < vers.len()) { ou.insert(0, k) }
        let Some(a) = usize::try_from(a).ok().filter(|a| *a < vers.len()) else {
            if transferer(r, &mut self.uid, &mut de[i], vers, &ou, q) == 0 { return Ok(()) }
            return Err(if donne { m("jeu.le_sac_de_mon_familier_est_plein", &[]) } else { sac_plein() });
        };
        if !donne && !accepte(r, a, &o.id) { return Err(m("jeu.cette_case_de_la_sacoche_est", &[t(&r.objet(SACOCHE[a - places])["label"])])) }
        if !a_de_la_place(r, &vers[a], o) {
            let y = vers[a].as_ref().expect("case pleine");
            if q < o.q || est_objet_de_quete(r, &y.id) || donne && !accepte(r, i, &y.id) { return Err(m("jeu.cette_case_est_prise", &[])) }
            if !donne && est_un_sifflet(r, &y.id) { return Err(m("jeu.pas_de_familier_dans_son_sac", &[])) }
            std::mem::swap(&mut de[i], &mut vers[a]);
            return Ok(());
        }
        transferer(r, &mut self.uid, &mut de[i], vers, &[a], q);
        Ok(())
    }

    fn deplacer_chez_le_familier(&mut self, r: &Regles, a: i64, b: i64) {
        let Some(sac) = &mut self.fam_sac else { return };
        let (Some(a), Some(b)) = (occupee(sac, a), usize::try_from(b).ok().filter(|b| *b < sac.len())) else { return };
        if a == b { return }
        let mut x = sac[a].take();
        match &sac[b] {
            Some(y) if x.as_ref().is_some_and(|x| x.id == y.id && x.plus == y.plus && y.q < r.pile(&y.id)) => { let q = x.as_ref().map_or(0, |x| x.q); transferer(r, &mut self.uid, &mut x, sac, &[b], q); sac[a] = x }
            _ => { let y = std::mem::replace(&mut sac[b], x); sac[a] = y }
        }
    }

    fn separer_chez_le_familier(&mut self, r: &Regles, i: i64, n: i64) -> Refus {
        let Some(sac) = &mut self.fam_sac else { return Ok(()) };
        let Some(i) = occupee(sac, i) else { return Ok(()) };
        let q = sac[i].as_ref().map_or(0, |o| o.q);
        if n < 1 || n >= q { return Err(m("jeu.choisis_un_nombre_entre_1_et", &[&(q - 1).to_string()])) }
        let Some(k) = sac.iter().take(Self::places_du_familier(r)).position(Option::is_none) else { return Err(m("jeu.il_faut_une_case_libre_dans_mon", &[])) };
        let o = sac[i].as_mut().expect("case pleine");
        o.q -= n;
        let neuf = Objet { q: n, uid: self.uid, ..o.clone() };
        (sac[k], self.uid) = (Some(neuf), self.uid + 1);
        Ok(())
    }
}

impl Joueur {
    pub fn genre_du_familier<'a>(&self, r: &'a Regles) -> Option<&'a str> { Some(r.c.familiers.get_index(self.familier.as_ref()?.genre)?.0) }
    fn familier_regles<'a>(&self, r: &'a Regles) -> Option<(&'a String, &'a crate::catalogue::Familier)> { self.familier.as_ref().and_then(|f| r.c.familiers.get_index(f.genre)) }

    /// Son familier arrive près de lui.
    pub fn sortir_le_familier(&mut self, r: &Regles, numeros: &Numeros) {
        let Some(genre) = r.c.familiers.get_index_of(self.perso.texte("familier")) else { return };
        let mut moi = Combattant::new(numeros.suivant(), 1, self.moi.pos.plus(Point::new(-30.0, 10.0), 1.0));
        (moi.vie, moi.vie_max) = (1.0, 1.0);
        self.familier = Some(Box::new(Familier { moi, marche: Marche::default(), genre, vise: 0, pause: 0.0, plein_a: 0.0 }));
    }
    pub fn rentrer_le_familier(&mut self, numeros: &Numeros) { if let Some(f) = self.familier.take() { numeros.rendre(f.moi.id) } }

    /// Son sifflet : le familier vient, remplace l'autre, ou rentre se reposer.
    pub fn siffler(&mut self, cx: &Contexte, genre: &str) -> Refus {
        let r = &cx.s.regles;
        let Some(d) = r.c.familiers.get(genre) else { return Err(m("jeu.je_ne_peux_pas_utiliser_ca", &[])) };
        let dehors = self.familier_regles(r).is_some_and(|(k, _)| k == genre);
        self.rentrer_le_familier(cx.numeros);
        self.perso.autres.insert("familier".into(), if dehors { "" } else { genre }.into());
        (self.change, self.a_sauver) = (true, true);
        if dehors { self.dire(&m("jeu.mon_rentre_se_reposer", &[&d.label]), "info", cx.temps); return Ok(()) }
        self.sortir_le_familier(r, cx.numeros);
        self.dire(&m("jeu.mon_arrive", &[&d.label, &d.desc]), "ok", cx.temps);
        Ok(())
    }

    /// Les ordres qui touchent à son sac.
    pub fn sac_du_familier(&mut self, r: &Regles, c: &V) -> Refus {
        let e = |k: &str, defaut: i64| c.get(k).ent().unwrap_or(defaut);
        let k = c.get("k").texte();
        if k == "pet_garde" { self.perso.autres.insert("fam_garde".into(), c.get("on").vrai(false).into()); return Ok(()) }
        if self.familier.is_none() { return Err(m("jeu.mon_familier_n_est_pas_la", &[])) }
        if k != "pet_move" && self.en_echange { return Err(m("jeu.pas_pendant_un_echange", &[])) }
        match k {
            "pet_move" => { self.perso.deplacer_chez_le_familier(r, e("a", -1), e("b", -1)); Ok(()) }
            "pet_split" => self.perso.separer_chez_le_familier(r, e("i", -1), e("n", 0)),
            _ => self.perso.echanger_avec_le_familier(r, k == "pet_put", e("i", -1), e("to", -1), e("n", 0)),
        }
    }

    /// Ce qu'il ramasse va d'abord dans son sac, quand il garde le butin. Rend combien il en a pris ; le reste est toujours dans « o ».
    pub fn confier_au_familier(&mut self, r: &Regles, o: &mut Objet) -> i64 {
        if !self.perso.garde() || est_un_sifflet(r, &o.id) { return 0 }
        let p = &mut self.perso;
        let (Some(sac), avant) = (&mut p.fam_sac, o.q) else { return 0 };
        let ou: Vec<usize> = (0..sac.len()).collect();
        let mut x = Some(Objet { uid: p.uid, ..o.clone() });
        p.uid += 1;
        o.q = transferer(r, &mut p.uid, &mut x, sac, &ou, avant);
        let mis = avant - o.q;
        if mis > 0 { self.journal.objet(r, "+", &Objet { q: mis, ..o.clone() }, mis); (self.change, self.a_sauver) = (true, true) }
        mis
    }

    /// Peut-il prendre cet objet ? L'or, toujours ; le reste, s'il y a de la place chez lui, chez son maître, ou chez un ami du groupe qui partage tout.
    fn le_familier_peut_prendre(&self, cx: &Contexte, o: &Objet) -> bool {
        let r = &cx.s.regles;
        if o.id == OR || self.perso.a_une_place(r, &o.id) { return true }
        if self.full && cx.foule.proches(self.moi.id, PROCHES_FULL).any(|j| j.id != self.moi.id && j.a_une_place(&o.id)) { return true }
        self.perso.garde() && !est_un_sifflet(r, &o.id) && self.perso.fam_sac.iter().flatten().any(|p| a_de_la_place(r, p, o))
    }

    /// Un pas de son familier, juste après le sien.
    pub fn promener_le_familier(&mut self, cx: &Scene, sortie: &mut Sortie) {
        let r = &cx.s.regles;
        let (Some((_, d)), Some(mut f)) = (self.familier_regles(r), self.familier.take()) else { return };
        let (moi, temps) = (self.moi.pos, cx.temps);
        if f.moi.pos.loin(moi) > PERDU { f.moi.pos = moi.plus(Point::new(-30.0, 10.0), 1.0); f.marche.oublier() }
        let occupe = d.portee > 0.0 && !self.moi.mort && temps >= f.pause && self.envoyer_ramasser(cx, &mut f, d.portee, &d.label, d.vitesse, sortie);
        if !occupe {
            if d.soin > 0.0 && !self.moi.mort && cx.pas.is_multiple_of(10) && temps - self.moi.combat_a < 3.0 && self.moi.vie < self.moi.vie_max {
                self.moi.vie = self.moi.vie_max.min(self.moi.vie + self.moi.vie_max * d.soin);
                f.moi.agir(Action::Soin, moi, temps);
            }
            if f.moi.pos.loin(moi) > 70.0 { f.marche.avancer(cx, &mut f.moi, d.vitesse, moi.plus(Point::new(-34.0 * self.moi.face as f32, 8.0), 1.0), 20.0, Marcheur::Joueur); } else { f.marche.pause() }
        }
        self.familier = Some(f);
    }

    /// Il va chercher la chute la plus proche de son maître. Faux : il n'y en a pas.
    fn envoyer_ramasser(&mut self, cx: &Scene, f: &mut Familier, portee: f32, nom: &str, vitesse: f64, sortie: &mut Sortie) -> bool {
        let (r, moi, temps) = (&cx.s.regles, self.moi.pos, cx.temps);
        let mut chute = cx.sol.get(f.vise);
        if chute.is_none() {
            let (mut plus_pres, mut plein) = (portee, false);
            let pose = if self.en_3d { 0.6 } else { 0.0 };   // en 3D, le monstre tombe d'abord
            for x in cx.sol.autour(&cx.s.carte, moi) {
                let loin = x.pos.loin(moi);
                if temps < x.ne + pose || loin >= plus_pres || est_une_marchandise(r, &x.objet.id) || !x.permis(&self.perso.id, temps) { continue }
                if !self.le_programme_veut(r, &x.objet) { continue }
                if !self.le_familier_peut_prendre(cx, &x.objet) { plein = true; continue }
                (plus_pres, chute) = (loin, Some(x));
            }
            if plein && temps >= f.plein_a {   // une fois par minute, pas à chaque butin
                f.plein_a = temps + 60.0;
                self.dire(&m("jeu.mon", &[nom, &m(if self.perso.garde() { "jeu.familier_tout_plein" } else { "jeu.familier_mon_sac_plein" }, &[])]), "warn", temps);
            }
        }
        let Some(x) = chute else { f.vise = 0; return false };
        f.vise = x.id;
        if f.moi.pos.loin(x.pos) <= RAMASSE || matches!(f.marche.avancer(cx, &mut f.moi, vitesse, x.pos, RAMASSE, Marcheur::Joueur), crate::marche::Avance::Arrive) { f.vise = 0; sortie.ramasses.push((self.moi.id, x.id, true)) }
        true
    }

    /// Le monde lui a donné ce qu'il voulait, ou non.
    pub fn le_familier_a_ramasse(&mut self, cx: &Contexte, ou: Point, reste: Option<&Chute>, pourquoi: &str) {
        let peut = reste.is_some_and(|x| self.le_familier_peut_prendre(cx, &x.objet));
        let nom = self.familier_regles(&cx.s.regles).map_or("", |(_, d)| &d.label);
        let Some(f) = &mut self.familier else { return };
        if reste.is_none() { return f.moi.agir(Action::Ramasser, ou, cx.temps) }
        // Refusé pour une autre raison qu'un sac plein.
        if peut { f.pause = cx.temps + 10.0; self.dire(&m("jeu.mon", &[nom, pourquoi]), "warn", cx.temps) }
    }

    pub fn ligne_du_familier(&self, r: &Regles, temps: f64) -> Option<(Point, Ligne)> {
        let (f, (genre, d)) = (self.familier.as_ref()?, self.familier_regles(r)?);
        Some((f.moi.pos, ligne_d_animal(&f.moi, genre, &d.label, &d.couleur, temps)))
    }
    pub fn vue_du_familier(&self, r: &Regles) -> V {
        let (Some(f), Some((genre, _))) = (&self.familier, self.familier_regles(r)) else { return V::Dico(vec![]) };
        dico! { "id" => f.moi.id, "type" => genre, "garde" => self.perso.garde(), "sac" => serde_json::to_value(&self.perso.fam_sac).map_or(V::Nul, |v| V::from(&v)) }
    }
}
