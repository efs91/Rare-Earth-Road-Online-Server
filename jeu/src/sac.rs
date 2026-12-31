//! Ce qu'un joueur fait de ses objets : ramasser, s'équiper, acheter, vendre, réparer, améliorer, ranger (RpgWorld : _pickup, _buy, _sell, _repair, _enhance, _imbue, _break, _throw).
use crate::{quetes::{Sorte, est_objet_de_quete}, chemin::Point, joueur::Joueur, monde::{Contexte, Scene, Sortie}, objets::{Des, Refus, a_charges, est_une_piece, options_pour, tirer_qualite}, perso::{Objet, Perso}, pnj::Pnj, regles::{Regles, n, t},
    sol::{Chute, OR, Tombe, a_cote}, vue::Effet};
use commun::{langue::m, variant::V};
use indexmap::IndexMap;
use serde_json::{Value, json};

const POUDRE: &str = "poudre_chance";
const PLUS_MAX: i64 = 10;

fn refus<T>(code: &str) -> Result<T, String> { Err(m(code, &[])) }

/// Les mouvements d'or et d'objets d'un personnage, écrits avec lui à chaque sauvegarde : de quoi retrouver un objet, ou une copie.
#[derive(Default)]
pub struct Journal { totaux: IndexMap<String, i64>, faits: Vec<Value> }
impl Journal {
    pub fn or(&mut self, pourquoi: &str, combien: i64) { *self.totaux.entry(format!("or {pourquoi}")).or_default() += combien }
    pub fn objet(&mut self, r: &Regles, quoi: &str, o: &Objet, q: i64) {
        // Une pièce unique est notée en entier ; le reste est compté.
        if r.pile(&o.id) <= 1 { self.faits.push(json!([quoi, o])) } else { *self.totaux.entry(format!("{quoi} {}", o.id)).or_default() += q }
    }
    pub fn fait(&mut self, v: Value) { self.faits.push(v) }
    /// Ce qui s'est passé depuis la dernière fois ; None : rien.
    pub fn vider(&mut self) -> Option<String> {
        if self.totaux.is_empty() && self.faits.is_empty() { return None }
        let j = std::mem::take(self);
        let mut v = json!(j.totaux);
        if !j.faits.is_empty() { v["faits"] = j.faits.into() }
        Some(v.to_string())
    }
}

impl Joueur {
    /// Les ordres qui touchent aux objets. None : c'est un autre ordre.
    pub fn manier(&mut self, cx: &Scene, c: &V, des: &mut dyn Des, sortie: &mut Sortie) -> Option<Refus> {
        let r = &cx.s.regles;
        let k = c.get("k").texte();
        let e = |k: &str, defaut: i64| c.get(k).ent().unwrap_or(defaut);
        let (i, page) = (e("i", -1), e("p", self.page_du_coffre));
        if k.starts_with("stock_") && k != "stock_page" && let Err(e) = self.a_cote_d_un(cx, |p| p.coffre, "jeu.il_faut_etre_a_cote_du_gardien") { return Some(Err(e)) }
        let fait = match k {
            "equip" => self.perso.equiper(r, i, c.get("slot").texte()).map(|()| self.recalculer(r)),
            "unequip" => self.perso.desequiper(r, c.get("slot").texte(), e("to", -1)).map(|()| self.recalculer(r)),
            "inv_move" => self.perso.deplacer(r, e("a", -1), e("b", -1)),
            "inv_split" if self.en_echange => refus("jeu.pas_pendant_un_echange"),
            "inv_split" => self.perso.separer(r, i, e("n", 0)),
            "throw" => self.jeter(cx, i, des, sortie),
            "buy" => self.acheter(cx, c.get("it").texte(), e("n", 1).clamp(1, 999)),
            "sell" => self.vendre(cx, i, e("n", 0), sortie),
            "repair" => self.reparer(cx),
            "enhance" => self.ameliorer(cx, i, e("x", -1), des, sortie),
            "imbue" => self.ajouter_une_option(cx, i, e("x", -1), des, sortie),
            "break" => self.casser(cx, i, des, sortie),
            "stock_put" => self.perso.ranger(r, i, page),
            "stock_take" => self.perso.reprendre(r, i, page),
            "stock_move" => { self.perso.deplacer_au_coffre(r, e("a", -1), e("b", -1), page); Ok(()) }
            "stock_vers" => self.perso.changer_de_page(r, e("a", -1), page, e("vers", -1)),
            "stock_page" => { self.page_du_coffre = e("p", 0).clamp(0, Perso::pages(r) - 1); Ok(()) }
            _ => return None,
        };
        (self.change, self.a_sauver) = (true, true);
        Some(fait)
    }

    pub fn a_cote_d_un<'a>(&self, cx: &Scene<'a>, sorte: impl Fn(&Pnj) -> bool, sinon: &str) -> Result<&'a Pnj, String> {
        cx.pnjs.a_cote(&cx.s.carte, self.moi.pos, sorte).ok_or_else(|| m(sinon, &[]))
    }

    /// Un effet au-dessus de lui.
    pub fn montrer(&self, haut: f32, texte: String, genre: &'static str, sortie: &mut Sortie) { sortie.effets.push(Effet::new(self.moi.pos.plus(Point::new(0.0, -haut), 1.0), texte, genre)) }

    pub fn payer(&mut self, combien: i64, pourquoi: &str) {
        self.perso.or += combien;
        self.journal.or(pourquoi, combien);
        if matches!(pourquoi, "ramasse" | "partage" | "vente" | "quete" | "commerce" | "escorte" | "marche vente") { self.noter("or", combien) }
        if !pourquoi.starts_with("guilde ") { self.noter("depense", -combien) }   // l'or mis dans le coffre de la guilde n'est pas une dépense
        (self.change, self.a_sauver) = (true, true);
    }

    /// Retire n objets de la case i.
    pub fn prendre(&mut self, r: &Regles, i: usize, combien: i64) {
        let case = &mut self.perso.inv[i];
        if let Some(o) = case {
            self.journal.objet(r, "-", o, combien);
            o.q -= combien;
            if o.q <= 0 { *case = None }
        }
        (self.change, self.a_sauver) = (true, true);
    }
    /// Utilise un objet du sac, s'il en a un.
    pub fn depenser(&mut self, r: &Regles, id: &str) -> bool { self.perso.trouver(id).map(|i| self.prendre(r, i, 1)).is_some() }

    /// Met dans son sac tout ce qui tient ; le reste est toujours dans « o ».
    pub fn recevoir_un_objet(&mut self, r: &Regles, o: &mut Objet) -> i64 {
        let avant = o.q;
        self.perso.ajouter(r, o, &mut self.journal);
        (self.change, self.a_sauver) = (true, true);
        if o.q > 0 { self.signaler("ev_full", None) }
        avant - o.q
    }

    // ------------------------------------------------------------ par terre

    /// Le monde lui donne cet objet, qu'il a pris lui-même ou avec son familier. Il rend ce qu'il ne peut pas prendre, et dit pourquoi : ça reste par terre.
    pub fn ramasser(&mut self, r: &Regles, mut x: Chute, familier: bool, temps: f64, sortie: &mut Sortie) -> Option<(Chute, String)> {
        if !x.permis(&self.perso.id, temps) { return Some((x, m("jeu.cet_objet_est_reserve_a_un", &[]))) }
        if x.objet.id == OR {
            self.payer(x.objet.q, "ramasse");
            self.montrer(24.0, m("jeu.or", &[&x.objet.q.to_string()]), "gold", sortie);
            return None;
        }
        let mut mis = if familier { self.confier_au_familier(r, &mut x.objet) } else { 0 };
        if x.objet.q > 0 { mis += self.recevoir_un_objet(r, &mut x.objet) }
        self.noter_un_objet(&x.objet, mis);
        // Une pièce peut venir d'un autre joueur : on la sauvegarde tout de suite.
        if mis > 0 && r.pile(&x.objet.id) <= 1 { self.urgent = true }
        if x.objet.q > 0 { return Some((x, crate::objets::sac_plein())) }
        self.montrer(24.0, x.objet.nom(r), "item", sortie);
        None
    }

    /// Jeter : l'objet tombe à ses pieds, et tout le monde peut le prendre.
    fn jeter(&mut self, cx: &Contexte, i: i64, des: &mut dyn Des, sortie: &mut Sortie) -> Refus {
        let (r, i) = (&cx.s.regles, self.perso.case_ou_refus(i)?);
        let Some(o) = self.perso.inv[i].take_if(|o| !est_objet_de_quete(r, &o.id)) else { return refus("jeu.objet_de_quete") };
        self.journal.objet(r, "jeté", &o, o.q);
        self.urgent = true;   // il n'est plus à lui avant qu'un autre puisse le prendre
        sortie.chutes.push(Tombe { pos: a_cote(&cx.s.carte, self.moi.pos, des), objet: o, pour: String::new() });
        Ok(())
    }

    // ------------------------------------------------------------ les marchands

    fn acheter(&mut self, cx: &Scene, id: &str, combien: i64) -> Refus {
        let marchand = self.a_cote_d_un(cx, |p| p.vend.iter().any(|x| x == id), "").or_else(|_| self.a_cote_d_un(cx, |p| !p.vend.is_empty(), "jeu.il_faut_etre_a_cote_d_un_2"))?;
        if !marchand.vend.iter().any(|x| x == id) { return Err(m("jeu.ne_vend_pas_ca", &[&marchand.nom])) }
        let (r, d) = (&cx.s.regles, cx.s.regles.objet(id));
        let prix = n(&d["prix"], 1.0) as i64;
        if self.perso.or < prix * combien { return Err(m("jeu.il_me_manque_pieces_d_or", &[&(prix * combien - self.perso.or).to_string()])) }
        let pile = r.pile(id).max(1);
        if (self.perso.places_libres(r) as i64) < (combien + pile - 1) / pile && self.perso.trouver(id).is_none() { return refus("jeu.mon_inventaire_est_plein") }
        let mut o = Objet::simple(id, combien);
        o.dur = d["durabilite"].as_f64();
        let mis = self.recevoir_un_objet(r, &mut o);
        self.payer(-prix * mis, "achat");
        if mis < combien { self.dire(&m("jeu.mon_inventaire_est_plein_j_en", &[&mis.to_string()]), "warn", cx.temps) }
        Ok(())
    }

    fn vendre(&mut self, cx: &Scene, i: i64, combien: i64, sortie: &mut Sortie) -> Refus {
        self.a_cote_d_un(cx, |p| !p.vend.is_empty(), "jeu.il_faut_etre_a_cote_d_un_2")?;
        let (r, i) = (&cx.s.regles, self.perso.case_ou_refus(i)?);
        let o = self.perso.inv[i].as_ref().expect("case pleine");
        if est_objet_de_quete(r, &o.id) { return refus("jeu.objet_de_quete") }
        let q = if combien <= 0 { o.q } else { combien.min(o.q) };
        let or = o.prix_de_vente(r) * q;
        self.prendre(r, i, q);
        self.payer(or, "vente");
        self.montrer(24.0, m("jeu.or", &[&or.to_string()]), "gold", sortie);
        Ok(())
    }

    fn reparer(&mut self, cx: &Scene) -> Refus {
        self.a_cote_d_un(cx, |p| p.repare, "jeu.il_faut_etre_a_cote_du_forgeron")?;
        let r = &cx.s.regles;
        let prix = self.perso.prix_reparation(r);
        if prix <= 0 { return refus("jeu.mon_equipement_n_a_pas_besoin") }
        if self.perso.or < prix { return Err(m("jeu.la_reparation_coute_pieces_d_or", &[&prix.to_string()])) }
        self.payer(-prix, "reparation");
        for o in self.perso.eq.values_mut().filter(|o| r.objet(&o.id).get("durabilite").is_some()) { o.dur = Some(o.solidite_max(r)) }
        self.recalculer(r);
        self.dire(&m("jeu.equipement_repare_or", &[&prix.to_string()]), "ok", cx.temps);
        Ok(())
    }

    // ------------------------------------------------------------ l'usure

    /// Une pièce qui sert s'use un peu ; à zéro, elle est cassée et ne vaut presque plus rien.
    pub fn user(&mut self, r: &Regles, piece: usize, combien: f64, temps: f64) {
        let Some((_, o)) = self.perso.eq.get_index_mut(piece).filter(|(_, o)| r.objet(&o.id).get("durabilite").is_some()) else { return };
        let avant = o.dur.unwrap_or(0.0);
        let reste = (avant - combien).max(0.0);
        o.dur = Some(reste);
        (self.usure, self.a_sauver) = (true, true);
        if avant > 0.0 && reste <= 0.0 {
            let nom = o.nom(r);
            self.recalculer(r);
            self.dire(&m("jeu.mon_equipement_est_casse_il", &[&nom]), "warn", temps);
        } else if avant >= 10.0 && reste < 10.0 {
            self.change = true;
            self.dire(&m("jeu.mon_equipement_doit_etre_repare", &[]), "warn", temps);
            self.signaler("ev_worn", None);
        }
    }

    /// Arme cassée : plus de coups ni de compétences d'arme jusqu'à la réparation.
    pub fn arme_cassee(&self, r: &Regles) -> Refus {
        match self.perso.eq.get("arme") { Some(o) if o.casse(r) < 1.0 => Err(m("jeu.mon_equipement_est_casse_il", &[&o.nom(r)])), _ => Ok(()) }
    }

    // ------------------------------------------------------------ l'alchimie

    /// Les deux cases à marier : une pièce, et ce qu'on lui applique.
    fn deux_cases(&self, i: i64, x: i64, sinon: &str) -> Result<(usize, usize), String> { self.perso.case(i).zip(self.perso.case(x)).ok_or_else(|| m(sinon, &[])) }
    fn piece(&mut self, i: usize) -> &mut Objet { self.perso.inv[i].as_mut().expect("case pleine") }

    /// Un élixir : l'objet monte d'un cran, ou non.
    fn ameliorer(&mut self, cx: &Contexte, i: i64, x: i64, des: &mut dyn Des, sortie: &mut Sortie) -> Refus {
        let (r, temps) = (&cx.s.regles, cx.temps);
        let (i, x) = self.deux_cases(i, x, "jeu.il_faut_un_equipement_et_un")?;
        let (d, elixir) = (r.objet(&self.piece(i).id), r.objet(&self.piece(x).id));
        if elixir["type"] != "elixir" { return refus("jeu.ce_n_est_pas_un_elixir") }
        if elixir["pour"] != d["type"] { return Err(m("jeu.cet_elixir_sert_pour", &[&m(&format!("jeu.pour_{}", t(&elixir["pour"])), &[])])) }
        let degre = n(&d["degre"], 1.0) as i64;
        if (n(&elixir["degre"], 1.0) as i64) < degre { return Err(m("jeu.il_faut_un_elixir_de_degre_ou", &[&degre.to_string()])) }
        let plus = self.piece(i).plus;
        if plus >= PLUS_MAX { return refus("jeu.cet_objet_est_deja_au_maximum") }
        self.prendre(r, x, 1);
        self.urgent = true;
        let regles = |k: &str, defaut: f64| r.nombre("alchimie", k, defaut);
        let reussite = r.section("alchimie")["reussite"].as_array().map_or(&[][..], Vec::as_slice);
        let base = reussite.get((plus.max(0) as usize).min(reussite.len().saturating_sub(1))).map_or(1.0, |c| n(c, 1.0));
        let mut chance = if self.piece(i).charges("chance") > 0 { (base + regles("chance_bonus", 0.05)).min(1.0) } else { base };
        if chance > base { self.piece(i).depenser_charge("chance"); }
        let tirage = des.part();
        if chance < 1.0 && self.depenser(r, POUDRE) {
            let bonus = regles("poudre_bonus", 0.15);
            self.dire(&m("jeu.poudre_de_chance_utilisee", &[&((bonus * 100.0) as i64).to_string()]), "info", temps);
            chance += bonus;
        }
        let reussi = tirage < chance;
        if reussi {
            self.piece(i).plus = plus + 1;
            self.montrer(30.0, format!("+{} !", plus + 1), "level", sortie);
            let nom = self.piece(i).nom(r);
            self.dire(&m("jeu.reussi", &[&nom]), "ok", temps);
            self.progresser(cx, Sorte::Alchimie, sortie);
        } else {
            if plus >= regles("recul_a_partir_de", 4.0) as i64 {
                self.piece(i).plus = plus - 1;
                self.dire(&m("jeu.rate_l_objet_redescend_a", &[&(plus - 1).to_string()]), "bad", temps);
            } else { self.dire(&m("jeu.rate_l_elixir_est_perdu_l_objet", &[]), "warn", temps) }
            self.abimer(r, i, plus, des, temps);
        }
        let (id, uid) = { let o = self.piece(i); (o.id.clone(), o.uid) };
        self.journal.fait(json!(["alchimie", id, uid, plus + 1, reussi]));
        if !reussi { self.signaler("ev_failed", None) }
        Ok(())
    }

    /// Élixir raté sur un objet déjà bien monté : sa solidité maximum peut baisser pour de bon, sauf avec une charge de Stabilité.
    fn abimer(&mut self, r: &Regles, i: usize, plus: i64, des: &mut dyn Des, temps: f64) {
        let regles = |k: &str, defaut: f64| r.nombre("alchimie", k, defaut);
        if plus < regles("abime_a_partir_de", 5.0) as i64 || r.objet(&self.piece(i).id).get("durabilite").is_none() || des.part() >= regles("abime_chance", 0.5) { return }
        let o = self.piece(i);
        if o.depenser_charge("stable") { return self.dire(&m("jeu.stabilite_la_solidite_de_l", &[]), "info", temps) }
        let abime = (o.autres.get("abime").map_or(0, |a| n(a, 0.0) as i64) + regles("abime_perte", 10.0) as i64).min(regles("abime_max", 70.0) as i64);
        o.autres.insert("abime".into(), abime.into());
        let max = o.solidite_max(r);
        o.dur = Some(o.dur.unwrap_or(0.0).min(max));
        self.dire(&m("jeu.l_objet_est_abime_solidite", &[&(max as i64).to_string()]), "bad", temps);
    }

    /// Une tablette et des éléments : une option en plus, ou un nouveau tirage de celle qu'il a.
    fn ajouter_une_option(&mut self, cx: &Contexte, i: i64, x: i64, des: &mut dyn Des, sortie: &mut Sortie) -> Refus {
        let (r, temps) = (&cx.s.regles, cx.temps);
        let (i, x) = self.deux_cases(i, x, "jeu.il_faut_un_equipement_et_une")?;
        let (d, tablette) = (r.objet(&self.piece(i).id), r.objet(&self.piece(x).id));
        if tablette["type"] != "tablette" { return refus("jeu.ce_n_est_pas_une_tablette") }
        let k = t(&tablette["option"]);
        let (option, charge) = (&r.section("options")[k], a_charges(r, k));
        let label = t(&option["label"]);
        if !options_pour(r, d).contains(&k) { return Err(m("jeu.ne_va_pas_sur_cet_objet", &[label])) }
        let avait = self.piece(i).charges(k);
        if charge && avait >= r.nombre("alchimie", "charges_max", 6.0) as i64 { return Err(m("jeu.a_deja_toutes_ses_charges_sur", &[label])) }
        let element = format!("elem_{}", option["element"].as_str().unwrap_or("feu"));
        let (prix, ai) = (r.nombre("alchimie", "elements_par_tablette", 5.0) as i64, self.perso.combien(&element));
        if ai < prix { return Err(m("jeu.il_me_faut_j_en_ai", &[&prix.to_string(), &m("-", &[t(&r.objet(&element)["label"])]), &ai.to_string()])) }
        self.prendre(r, x, 1);
        self.urgent = true;
        let mut reste = prix;
        while reste > 0 && let Some(e) = self.perso.trouver(&element) {
            let q = reste.min(self.piece(e).q);
            self.prendre(r, e, q);
            reste -= q;
        }
        let poudre = !charge && self.depenser(r, POUDRE);
        if poudre { self.dire(&m("jeu.poudre_de_chance_utilisee_deux", &[]), "info", temps) }
        let reussi = des.part() < if charge { 1.0 } else { r.nombre("alchimie", "tablette_reussite", 0.5) };
        let (id, uid) = { let o = self.piece(i); (o.id.clone(), o.uid) };
        self.journal.fait(json!(["option", id, uid, k, avait, reussi]));
        if !reussi { self.dire(&m("jeu.rate_la_tablette_et_les", &[]), "warn", temps); self.signaler("ev_failed", None); return Ok(()) }
        let qualite = if charge { 0 } else { tirer_qualite(r, if poudre { 2 } else { 1 }, des) };
        let o = self.piece(i);
        o.poser_option(r, k, qualite);
        let (nom, valeur, unite) = (o.nom(r), o.charges(k), if option["pct"] == true { " %" } else { "" });
        let texte = if charge { m("jeu.charge_s", &[label, &valeur.to_string()]) } else { format!("{label} +{valeur}{unite} (+{qualite} %)") };
        self.montrer(30.0, texte.clone(), "level", sortie);
        let avant = if avait > 0 && !charge { m("jeu.avant", &[&avait.to_string(), unite]) } else { String::new() };
        self.dire(&m("jeu.reussi_2", &[&nom, &texte, &avant]), "ok", temps);
        Ok(())
    }

    /// Casser : un butin de monstre donne un peu de chaque élément ; une pièce, des éléments, parfois ses tablettes et de la poudre.
    fn casser(&mut self, cx: &Contexte, i: i64, des: &mut dyn Des, sortie: &mut Sortie) -> Refus {
        let (r, temps, i) = (&cx.s.regles, cx.temps, self.perso.case_ou_refus(i)?);
        let o = self.perso.inv[i].as_ref().expect("case pleine");
        let d = r.objet(&o.id);
        let elements: Vec<&String> = r.section("elements").as_object().expect("éléments").keys().collect();
        let mut gains: IndexMap<String, i64> = IndexMap::new();
        let mut un_element = |des: &mut dyn Des| *gains.entry(format!("elem_{}", elements[des.entre(0, elements.len() as i64 - 1) as usize])).or_default() += 1;
        if d["type"] == "butin" && d["tresor"] != true {
            for _ in 0..o.q * (1 + n(&d["prix"], 0.0) as i64 / 6) { un_element(des) }
        } else if est_une_piece(d) {
            let degre = (n(&d["degre"], 1.0) as i64).max(1);
            for _ in 0..des.entre(3 * degre, 6 * degre) + 2 * o.plus { un_element(des) }
            for (k, _) in o.opt.iter().flatten() { if des.part() < 0.5 + 0.005 * o.qualite(r, k) as f64 { *gains.entry(format!("tablette_{k}")).or_default() += 1 } }
            let poudre = des.entre(0, 1 + o.rar);
            if poudre > 0 { gains.insert(POUDRE.into(), poudre); }
        } else { return refus(if d["tresor"] == true { "jeu.un_tresor_ca_ne_se_casse_pas" } else { "jeu.ca_ne_se_casse_pas" }) }
        let nouveaux = gains.keys().filter(|id| self.perso.trouver(id).is_none() && !crate::perso::SACOCHE.contains(&id.as_str())).count();
        if self.perso.places_libres(r) + 1 < nouveaux { return refus("jeu.fais_un_peu_de_place_dans_ton") }
        let o = self.perso.inv[i].take().expect("case pleine");
        let nom = if o.q > 1 { format!("{} ×{}", o.nom(r), o.q) } else { o.nom(r) };
        self.journal.objet(r, "cassé", &o, o.q);
        self.urgent = true;
        let liste: Vec<String> = gains.iter().map(|(id, q)| format!("{q} {}", m("-", &[t(&r.objet(id)["label"])]))).collect();
        for (id, q) in gains {
            let mut gain = Objet::simple(&id, q);
            self.recevoir_un_objet(r, &mut gain);
            // Une pile pleine et plus de place : le reste tombe à ses pieds.
            if gain.q > 0 { sortie.chutes.push(Tombe { pos: a_cote(&cx.s.carte, self.moi.pos, des), objet: gain, pour: self.perso.id.clone() }) }
        }
        self.dire(&m("jeu.casse", &[&nom, &liste.join(", ")]), "ok", temps);
        self.montrer(30.0, m("jeu.casse_2", &[]), "item", sortie);
        Ok(())
    }
}
