//! Les transports des marchands et des voleurs : ils suivent leur maître, le portent, et attirent les bandits quand ils sont chargés
//! (RpgWorld : _cart_*, _spawn_cart, _tick_cart, _spawn_bandits, _load_crate, _pickup_goods).
use crate::{catalogue::Variante, chemin::{Point, case_de, centre, case_libre}, combat::{Attaque, Combattant, Etat, Hasard, Issue, Quoi, Valeurs, effet_du_coup, toucher}, familiers::ligne_d_animal, joueur::{But, Coups, Joueur}, marche::{Marche, Marcheur},
    monde::{Contexte, Numeros, PROCHES, Scene, Sortie, VersJoueur}, monstres::Monstre, objets::{Des, Refus, VraisDes, sac_plein}, perso::{Convoi, Objet}, regles::{Regles, n, t}, sol::{Chute, Tombe, a_cote}, vue::{Effet, Id, Ligne}};
use commun::{dico, langue::m, variant::V};
use std::f32::consts::TAU;

/// Au-delà, le transport s'arrête et attend son maître (pixels, environ 14 cases).
const TROP_LOIN: f32 = 450.0;
/// Vide, il rejoint son maître en ville.
const PERDU: f32 = 900.0;
const DEVANT: Point = Point { x: -34.0, y: 12.0 };

pub struct Transport {
    pub moi: Combattant,
    marche: Marche,
    /// Son maître est assis dessus.
    pub assis: bool,
    /// Le chemin qui reste avant les prochains bandits ; 0 : à tirer.
    route: f64,
    /// Il attend son maître, trop loin.
    arrete: bool,
    alerte_a: f64,
    pub coups_de: Coups,
}
impl Transport { pub fn arriver(&mut self, p: Point) { self.moi.pos = p; self.marche.oublier() } }

impl Joueur {
    pub fn assis(&self) -> bool { self.transport.as_ref().is_some_and(|t| t.assis) }
    pub fn caisses(&self) -> i64 { self.perso.transport.as_ref().map_or(0, |t| t.cargo.values().sum()) }
    pub fn places(&self, r: &Regles) -> i64 { self.perso.transport.as_ref().and_then(|t| r.c.transports.get(&t.genre)).map_or(0, |d| d.caisses) }
    pub fn vitesse_du_transport(&self, r: &Regles) -> f64 { self.perso.transport.as_ref().and_then(|t| r.c.transports.get(&t.genre)).map_or(85.0, |d| d.vitesse) }
    pub fn nom_du_transport(&self, r: &Regles) -> String { m("jeu.de", &[self.perso.transport.as_ref().and_then(|t| r.c.transports.get(&t.genre)).map_or("", |d| &d.label), &self.perso.nom]) }

    pub fn transport_proche(&self) -> Result<(), String> {
        match &self.transport {
            None => Err(m("jeu.il_me_faut_un_transport_dehors", &[])),
            Some(t) if t.moi.pos.loin(self.moi.pos) > TROP_LOIN => Err(m("jeu.mon_transport_est_trop_loin", &[])),
            _ => Ok(()),
        }
    }

    // ------------------------------------------------------------ l'acheter, le sortir, le ranger

    fn peut_conduire(&self, r: &Regles, genre: &str) -> Refus {
        let Some(d) = r.c.transports.get(genre) else { return Err(m("jeu.ce_transport_n_existe_pas", &[])) };
        let Some(metier) = self.metier().filter(|x| x.transporte()) else { return Err(m("jeu.il_faut_etre_marchand_ou_voleur", &[])) };
        if self.niveau_de_metier(r) < d.niveau_metier { return Err(m("jeu.il_faut_etre_de_niveau", &[&m("-", &[&r.c.commerce.metiers[&metier].label]), &d.niveau_metier.to_string()])) }
        Ok(())
    }

    /// Il reçoit une carte dans son sac.
    pub fn acheter_un_transport(&mut self, cx: &Scene, genre: &str) -> Refus {
        self.a_cote_d_un(cx, |p| p.transports, "jeu.il_faut_etre_a_cote_du_vendeur")?;
        let r = &cx.s.regles;
        self.peut_conduire(r, genre)?;
        let d = &r.c.transports[genre];
        if self.perso.or < d.prix { return Err(m("jeu.il_me_manque_pieces_d_or", &[&(d.prix - self.perso.or).to_string()])) }
        if self.recevoir_un_objet(r, &mut Objet::simple(&format!("carte_{genre}"), 1)) < 1 { return Err(sac_plein()) }
        self.payer(-d.prix, "transport");
        self.dire(&m("jeu.j_ai_la_carte_dans_mon_sac", &[&d.label]), "ok", cx.temps);
        Ok(())
    }

    /// La carte de la case i devient un transport ; il garde ses blessures.
    pub fn sortir_un_transport(&mut self, cx: &Contexte, i: usize) -> Refus {
        let (r, o) = (&cx.s.regles, self.perso.inv[i].as_ref().expect("case pleine"));
        let (genre, vie) = (t(&r.objet(&o.id)["transport"]).to_string(), o.autres.get("vie").map_or(-1.0, |v| n(v, -1.0)));
        if self.perso.transport.is_some() { return Err(m("jeu.j_ai_deja_un_transport_dehors", &[])) }
        self.peut_conduire(r, &genre)?;
        self.prendre(r, i, 1);
        self.urgent = true;
        self.dire(&m("jeu.voici_mon_transport", &[&r.c.transports[&genre].label]), "ok", cx.temps);
        self.perso.transport = Some(Convoi { genre, vie, cargo: Default::default() });
        self.atteler(r, cx.numeros);
        Ok(())
    }

    /// Le transport noté dans sa fiche arrive près de lui.
    pub fn atteler(&mut self, r: &Regles, numeros: &Numeros) {
        let Some((d, vie)) = self.perso.transport.as_ref().and_then(|t| Some((r.c.transports.get(&t.genre)?, t.vie))) else { self.perso.transport = None; return };
        let mut moi = Combattant::new(numeros.suivant(), self.moi.niveau, self.moi.pos.plus(DEVANT, 1.0));
        moi.vie_max = (self.moi.vie_max * d.vie).max(50.0);
        moi.vie = if vie <= 0.0 { moi.vie_max } else { vie.min(moi.vie_max) };
        self.transport = Some(Box::new(Transport { moi, marche: Marche::default(), assis: false, route: 0.0, arrete: false, coups_de: Coups::default(), alerte_a: -99.0 }));
    }
    fn noter_sa_vie(&mut self) { if let (Some(t), Some(c)) = (&self.transport, &mut self.perso.transport) { c.vie = (t.moi.vie * 10.0).round() / 10.0 } }
    pub fn deteler(&mut self, numeros: &Numeros) { self.noter_sa_vie(); if let Some(t) = self.transport.take() { numeros.rendre(t.moi.id) } }

    /// Vide, il redevient une carte dans le sac.
    pub fn ranger_le_transport(&mut self, cx: &Contexte) -> Refus {
        let Some(c) = &self.perso.transport else { return Err(m("jeu.je_n_ai_pas_de_transport_dehors", &[])) };
        if self.caisses() > 0 { return Err(m("jeu.mon_transport_est_charge_je", &[])) }
        self.transport_proche()?;
        let x = self.transport.as_ref().expect("transport dehors");
        if cx.temps - x.moi.combat_a < 5.0 { return Err(m("jeu.pas_pendant_un_combat", &[])) }
        let mut o = Objet::simple(&format!("carte_{}", c.genre), 1);
        o.autres.insert("vie".into(), ((x.moi.vie * 10.0).round() / 10.0).into());
        if self.recevoir_un_objet(&cx.s.regles, &mut o) < 1 { return Err(sac_plein()) }
        self.deteler(cx.numeros);
        (self.perso.transport, self.urgent) = (None, true);
        self.dire(&m("jeu.mon_transport_est_range_dans", &[]), "info", cx.temps);
        Ok(())
    }

    /// Monter dessus, en allant jusqu'à lui, ou en descendre.
    pub fn s_asseoir(&mut self, monte: bool) -> Refus {
        let Some(t) = &mut self.transport else { return if monte { Err(m("jeu.je_n_ai_pas_de_transport", &[])) } else { Ok(()) } };
        if !monte { t.assis = false } else if !t.assis { self.vouloir(But::Monter) }
        Ok(())
    }
    pub fn descendre(&mut self) { if let Some(t) = &mut self.transport { t.assis = false } }

    // ------------------------------------------------------------ un pas

    pub fn conduire(&mut self, cx: &Scene, sortie: &mut Sortie) {
        let Some(mut x) = self.transport.take() else { return };
        let (r, c, temps, moi, mort) = (&cx.s.regles, &cx.s.carte, cx.temps, self.moi.pos, self.moi.mort);
        // Un poison ou un ralentissement qu'on lui a lancé.
        x.moi.finis(temps);
        let mut tueur = None;
        for (quoi, perte, de) in x.moi.pertes(cx.pas, |_| 1.0) {
            (tueur, x.moi.vie) = (Some(de), x.moi.vie - perte);
            sortie.effets.push(Effet::new(x.moi.pos, (perte as i64).to_string(), if quoi == Quoi::Brulure { "burn" } else { "hit" }));
        }
        if x.moi.vie <= 0.0 { self.transport = Some(x); return self.perdre_le_transport(cx, tueur, sortie) }
        if cx.pas.is_multiple_of(10) && let Some(c) = &mut self.perso.transport { let vie = (x.moi.vie * 10.0).round() / 10.0; if c.vie != vie { (c.vie, self.a_sauver) = (vie, true) } }
        if temps - x.moi.combat_a > 10.0 { x.moi.vie = x.moi.vie_max.min(x.moi.vie + x.moi.vie_max * 0.001) }
        let (charge, avant) = (self.caisses() > 0, x.moi.pos);
        x.assis &= !mort;
        let mut loin = avant.loin(moi);
        if x.assis {
            // Il avance avec son maître, juste derrière pour être dessiné sous lui.
            x.arriver(moi.plus(Point::new(0.0, -1.0), 1.0));
            (x.moi.bouge_a, x.moi.direction, x.moi.face, loin) = (self.moi.bouge_a, self.moi.direction, self.moi.face, 0.0);
        }
        if loin > PERDU && !charge && self.en_ville(c) { x.arriver(moi.plus(DEVANT, 1.0)) }
        else if loin > TROP_LOIN || mort {
            x.marche.pause();
            if !std::mem::replace(&mut x.arrete, true) && !mort { self.dire(&m("jeu.mon_transport_s_est_arrete_je", &[]), "warn", temps) }
        }
        else if loin > 80.0 { let v = self.vitesse_du_transport(r) * (1.0 + x.moi.etats.ralenti()).max(0.2); x.marche.avancer(cx, &mut x.moi, v, moi, 70.0, Marcheur::Joueur); }
        else { x.marche.pause() }
        if loin <= TROP_LOIN && !mort { x.arrete = false }
        // Il regarde vers son maître, donc vers là où ils vont.
        let ecart = moi.x - x.moi.pos.x;
        if ecart.abs() > 12.0 { x.moi.face = ecart.signum() as f64 }
        // Ses caisses attirent les bandits sur la route.
        let (px, py) = case_de(c, x.moi.pos);
        let mut attaque = false;
        if !charge { x.route = 0.0 } else if !c.en_ville(px, py) {
            if x.route <= 0.0 { x.route = self.route_tranquille(r) }
            x.route -= avant.loin(x.moi.pos) as f64;
            attaque = x.route <= 0.0;
        }
        self.transport = Some(x);
        if attaque { self.attirer_des_bandits(cx, sortie) }
    }

    /// Le danger de ses caisses, de 0 (presque rien) à 1 (80 caisses très chères).
    pub fn danger(&self, r: &Regles) -> f64 {
        let k = &r.c.commerce;
        let valeur: f64 = self.perso.transport.iter().flat_map(|t| &t.cargo).map(|(g, q)| n(&r.objet(g)["prix"], 0.0) * *q as f64).sum();
        let [bas, haut] = k.danger_valeur;
        (((valeur.max(1.0) / bas).ln() / (haut / bas).ln()).clamp(0.0, 1.0) + (self.caisses() as f64 / k.danger_caisses).clamp(0.0, 1.0)) * 0.5
    }
    fn route_tranquille(&self, r: &Regles) -> f64 { let [a, b] = r.c.commerce.bandits_route; (a + (b - a) * self.danger(r)) * VraisDes.reel(0.6, 1.0) }

    pub fn attirer_des_bandits(&mut self, cx: &Scene, sortie: &mut Sortie) {
        let Some(x) = &self.transport else { return };
        let (r, c, k, ici, transport, moi) = (&cx.s.regles, &cx.s.carte, &cx.s.regles.c.commerce, x.moi.pos, x.moi.id, self.moi.id);
        let debout = cx.monstres.autour(c, ici).filter(|x| !x.moi.mort && x.chasse(transport)).count() as i64;
        let (danger, max) = (self.danger(r), k.bandits_max as i64);
        let nombre = ((danger * max as f64) as i64).clamp(1, max).min(max - debout);
        if nombre <= 0 { return }
        // Leur niveau suit celui du plus fort du convoi, en tenue.
        let niveau = cx.foule.proches(moi, PROCHES).filter(|j| j.metier.is_some()).map(|j| j.niveau).fold(self.perso.niveau, i64::max);
        let rang = (niveau as f64 * (k.bandits_niveau_min + (1.0 - k.bandits_niveau_min) * danger) / 5.0).round().clamp(1.0, 20.0) as i64;
        let Some(espece) = r.c.especes.get_index_of(&format!("bandit_{rang}")) else { return };
        for _ in 0..nombre {
            let a = VraisDes.part() as f32 * TAU;
            let mut p = ici.plus(Point::new(a.cos(), a.sin()), VraisDes.reel(220.0, 300.0) as f32);
            let q = case_de(c, p);
            if !c.passable(q.0, q.1, true) { let Some(q) = case_libre(c, q, true) else { continue }; p = centre(q) }
            sortie.naissances.push(Monstre::bandit(&r.c, espece, Variante::Normal, cx.numeros.suivant(), p, transport, cx.temps));
        }
        let texte = if nombre > 1 { m("jeu.bandits_attaquent_le_convoi_de", &[&nombre.to_string(), &self.perso.nom]) } else { m("jeu.un_bandit_attaque_le_convoi_de", &[&self.perso.nom]) };
        for j in cx.foule.proches(moi, PROCHES).filter(|j| j.id != moi) { sortie.vers_joueurs.push((j.id, VersJoueur::Dire { texte: texte.clone(), genre: "bad" })) }
        self.dire(&texte, "bad", cx.temps);
        self.signaler("ev_cart_hit", None);
        self.signaler("ev_bandits", None);   // anciens programmes
    }

    // ------------------------------------------------------------ on l'attaque

    pub fn on_frappe_mon_transport(&mut self, cx: &Contexte, a: &Attaque, nom: &str, sortie: &mut Sortie, h: Hasard) {
        let (r, temps) = (&cx.s.regles, cx.temps);
        let d = Valeurs { def_phys: self.valeurs.def_phys * 0.7, def_mag: self.valeurs.def_mag * 0.7, ..Default::default() };
        let Some(x) = &mut self.transport else { return };
        x.moi.combat_a = temps;
        x.coups_de.noter(a.de, temps);
        let issue = toucher(&r.c, a, &d, 0.0, None, h);
        sortie.effets.push(effet_du_coup(a, x.moi.id, x.moi.pos, &issue, false));
        let mut alerte = false;
        if let Issue::Touche { degats, oeil, .. } = issue {
            if a.joueur { sortie.vers_joueurs.push((a.de, VersJoueur::Touche { arme: true })) }
            if oeil { sortie.effets.push(Effet::sort("oeil_aigle", String::new(), a.pos, a.pos, a.de)) }
            (x.moi.touche_a, x.moi.vie) = (temps, x.moi.vie - degats);
            if temps - x.alerte_a > 10.0 { (x.alerte_a, alerte) = (temps, true) }
        }
        let vivant = x.moi.vie > 0.0;
        if vivant { x.moi.ralentir(a, &d, temps) }
        if alerte { self.dire(&m("jeu.mon_transport_est_attaque_par", &[nom]), "bad", temps); self.signaler("ev_cart_hit", Some(a.de)) }
        if !vivant { self.perdre_le_transport(cx, a.joueur.then_some(a.de), sortie) }
    }
    pub fn affaiblir_mon_transport(&mut self, e: Etat) { if let Some(x) = &mut self.transport { x.moi.etats.poser(e) } }

    /// Il est détruit : la moitié des caisses reste par terre, d'abord pour celui qui l'a détruit.
    fn perdre_le_transport(&mut self, cx: &Contexte, tueur: Option<Id>, sortie: &mut Sortie) {
        let (Some(x), Some(convoi)) = (self.transport.take(), self.perso.transport.take()) else { return };
        let (r, k) = (&cx.s.regles, &cx.s.regles.c.commerce);
        cx.numeros.rendre(x.moi.id);
        let (pour, paye) = (tueur.and_then(|id| cx.foule.get(id)), self.perso.achats.take().unwrap_or_default());
        for (g, q) in convoi.cargo.iter().filter(|(_, q)| **q > 0) {
            let mut o = Objet::simple(g, (*q as f64 * k.perte_caisses).ceil() as i64);
            // Ce qu'il a payé, pour que son bénéfice reste juste s'il les reprend.
            o.autres.insert("de".into(), self.perso.id.as_str().into());
            o.autres.insert("paye".into(), (paye.get(g).copied().unwrap_or(0) / q).into());
            self.journal.objet(r, "perdu", &o, *q);
            sortie.chutes.push(Tombe { pos: a_cote(&cx.s.carte, x.moi.pos, &mut VraisDes), objet: o, pour: pour.map_or(String::new(), |j| j.perso.clone()) });
        }
        (self.change, self.a_sauver, self.urgent) = (true, true, true);
        self.dire(&m("jeu.mon_transport_est_detruit_la", &[&((k.duree_caisses / 60.0) as i64).to_string()]), "bad", cx.temps);
        self.signaler("ev_cart_lost", None);
        if let Some(j) = pour { sortie.vers_joueurs.push((j.id, VersJoueur::Dire { texte: m("jeu.j_ai_detruit_le_transport_de", &[&self.perso.nom]), genre: "ok" })) }
        sortie.effets.push(Effet::new(x.moi.pos, m("jeu.crac", &[]), "hurt"));
    }

    // ------------------------------------------------------------ ses caisses

    /// Combien il peut encore en charger, ou pourquoi il ne peut pas.
    pub fn place_pour_des_caisses(&self, r: &Regles) -> Result<i64, String> {
        self.transport_proche()?;
        match self.places(r) - self.caisses() { x if x > 0 => Ok(x), _ => Err(m("jeu.mon_transport_est_plein", &[])) }
    }
    pub fn charger(&mut self, r: &Regles, g: &str, q: i64, paye: i64, temps: f64) {
        let Some(convoi) = &mut self.perso.transport else { return };
        *convoi.cargo.entry(g.into()).or_default() += q;
        if paye > 0 { *self.perso.achats.get_or_insert_default().entry(g.into()).or_default() += paye }
        (self.change, self.a_sauver) = (true, true);
        self.enfiler_la_tenue(r, temps);
    }

    /// Il charge des caisses trouvées par terre. Rend ce qui ne tient pas, et pourquoi.
    pub fn ramasser_des_caisses(&mut self, r: &Regles, mut x: Chute, temps: f64, sortie: &mut Sortie) -> Option<(Chute, String)> {
        let refus = |code: &str| m(code, &[]);
        if self.depart > 0.0 { return Some((x, refus("jeu.le_parchemin_de_repaire_est"))) }
        if self.metier().is_none_or(|m| !m.transporte()) { return Some((x, refus("jeu.seuls_les_marchands_et_les"))) }
        let place = match self.place_pour_des_caisses(r) { Ok(n) => n, Err(pourquoi) => return Some((x, pourquoi)) };
        let q = place.min(x.objet.q);
        let siennes = x.objet.autres.get("de").is_some_and(|d| *d == *self.perso.id);
        let paye = if siennes { q * x.objet.autres.get("paye").map_or(0, |p| n(p, 0.0) as i64) } else { 0 };
        self.charger(r, &x.objet.id, q, paye, temps);
        self.journal.objet(r, "chargé", &x.objet, q);
        self.urgent = true;   // elles étaient peut-être à un autre
        self.montrer(24.0, format!("+{q} {}", r.label(&x.objet.id)), "item", sortie);
        x.objet.q -= q;
        (x.objet.q > 0).then(|| (x, refus("jeu.mon_transport_est_plein")))
    }

    // ------------------------------------------------------------ ce que les jeux reçoivent

    pub fn ligne_du_transport(&self, r: &Regles, temps: f64) -> Option<(Point, Ligne)> {
        let (x, c) = (self.transport.as_ref()?, self.perso.transport.as_ref()?);
        Some((x.moi.pos, ligne_d_animal(&x.moi, &c.genre, &self.nom_du_transport(r), r.c.transports.get(&c.genre).map_or("", |d| &d.couleur), temps)))
    }
    pub fn vue_du_transport(&self, r: &Regles) -> V {
        let (Some(x), Some(c)) = (&self.transport, &self.perso.transport) else { return V::Dico(vec![]) };
        let cargo = c.cargo.iter().map(|(g, q)| (V::from(g), V::from(*q))).collect();
        dico! { "type" => &c.genre, "vie" => x.moi.vie.round(), "vie_max" => x.moi.vie_max, "cargo" => V::Dico(cargo), "caisses" => self.places(r), "monte" => x.assis, "loin" => x.moi.pos.loin(self.moi.pos) > TROP_LOIN, "id" => x.moi.id }
    }
}
