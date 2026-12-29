//! Les briques du jeu : ce qu'elles font faire au personnage, et ce qu'elles lui apprennent (RpgVM : _game_exec, _game_rep, _memory).
//! Une action passe par le même ordre que la souris : elle a les mêmes règles.
use crate::{briques::{Bloc, debut}, catalogue::Metier, chemin::{Point, TUILE, case_de, centre}, combat::{Etats, MAUVAIS, Quoi}, joueur::{But, Joueur}, monde::{PROCHES, Scene, Sortie, Vu, avant}, monstres::Monstre, objets::est_une_piece,
    pnj::PRES_D_UN_PNJ, programme::{Attente, CIBLE, Fil, Suite, Val}, quetes::est_objet_de_quete, regles::{Regles, n, t}, sol::est_une_marchandise, vue::Id};
use commun::{dico, langue::m, variant::V};
use serde_json::{Value, json};

const VUE: f32 = 1200.0;
const CHERCHE: f32 = 900.0;
const MEMOIRE_VARIABLES: usize = 20;
const MEMOIRE_LISTES: usize = 5;
const MEMOIRE_ELEMENTS: usize = 100;
const MEMOIRE_LETTRES: usize = 60;

/// Quelqu'un ou quelque chose du monde, vu par un programme.
struct Etre<'a> { id: Id, joueur: Option<&'a Vu>, monstre: Option<&'a Monstre>, maitre: Id, pos: Point, vie: f64, vie_max: f64, niveau: i64, mort: bool, nom: String, etats: Option<&'a Etats> }

fn pour_cent(a: f64, b: f64) -> f64 { (a / b.max(1.0) * 100.0).round() }
fn rond(x: f64) -> f64 { (x + 0.5).floor() }
fn numero(x: Option<Id>) -> Option<Val> { Some(x.unwrap_or(0).into()) }

impl Joueur {
    /// Un ordre, et la suite : la brique attend la fin de l'action, ou non.
    fn faire(&mut self, cx: &Scene, f: &mut Fil, c: V, attend: bool, sortie: &mut Sortie) -> Suite {
        if !self.commander(cx, c, sortie) { return Suite::Ceder }
        if attend { f.attend = Some(Attente::Tache) }
        Suite::Continuer
    }
    fn prevenir(&mut self, cx: &Scene, code: &str, valeurs: &[&str]) { self.dire(&m(code, valeurs), "warn", cx.temps) }
    fn viser(&mut self, id: Id) { if let Some(c) = &mut self.atelier.ctx { c.mettre(CIBLE, id.into()) } }
    fn cible_du_programme(&self) -> Id { self.atelier.ctx.as_ref().and_then(|c| c.vars.get(CIBLE)).map_or(0, |v| v.nombre() as Id) }

    /// Une brique du jeu (RpgVM._game_exec).
    pub fn agir_par_programme(&mut self, cx: &Scene, f: &mut Fil, b: &Bloc, sortie: &mut Sortie) -> Suite {
        let r = &cx.s.regles;
        let quoi = b.t.as_str();
        macro_rules! ceder {
            ($code:expr) => {{ self.prevenir(cx, $code, &[]); return Suite::Ceder }};
            ($code:expr, $k:literal) => {{ let x = self.texte(cx, f, b.get($k)); self.prevenir(cx, $code, &[&x]); return Suite::Ceder }};
        }
        macro_rules! ordre { ($($k:literal => $v:expr),*) => { { let c = dico! { $($k => $v),* }; self.commander(cx, c, sortie) } } }
        match quoi {
            "say" | "say_for" => {
                let x = self.texte(cx, f, b.get("s"));
                let duree = if quoi == "say" { 3.0 } else { self.nombre(cx, f, b.get("n")) };
                self.bulle = (x, cx.temps + duree - crate::monde::DT);
                if quoi == "say_for" { f.attend = Some(Attente::Temps(duree)) }
            }
            "g_go_xy" => { let (x, y) = (self.nombre(cx, f, b.get("x")), repere(cx) - self.nombre(cx, f, b.get("y"))); return self.faire(cx, f, dico! { "k" => "move", "x" => x, "y" => y }, true, sortie) }
            "g_go_ent" => {
                let id = self.nombre(cx, f, b.get("id")) as Id;
                let Some(p) = self.etre(cx, id).map(|e| e.pos).filter(|p| p.loin(self.moi.pos) <= VUE) else { ceder!("prog.je_ne_vois_pas_le_n", "id") };
                return self.faire(cx, f, dico! { "k" => "move", "x" => p.x as f64, "y" => p.y as f64 }, true, sortie);
            }
            "g_go_npc" => return self.faire(cx, f, dico! { "k" => "talk", "npc" => b.mot("pn") }, true, sortie),
            "g_travel" => {
                let vers = b.mot("vi");
                let Some(ici) = cx.villes.iter().find(|v| v.contient(self.moi.pos)) else { ceder!("prog.il_faut_d_abord_etre_dans_une") };
                if ici.id == vers { return Suite::Continuer }
                if let Some(p) = cx.pnjs.teleporteur(&ici.id).map(|p| p.pos).filter(|p| p.loin(self.moi.pos) > PRES_D_UN_PNJ - 20.0) { return self.faire(cx, f, dico! { "k" => "move", "x" => p.x as f64, "y" => p.y as f64 + 30.0 }, true, sortie) }
                ordre! { "k" => "travel", "ville" => vers };
            }
            "g_go_town" => {
                // Le serveur d'avant prend ici les villes de l'ancienne petite carte, et part au mauvais endroit.
                let v = &r.de_la_carte("villes")[self.perso.ville_retour.as_str()];
                let p = centre((n(&v["x"], 0.0) as i32, n(&v["y"], 0.0) as i32 + 2));
                return self.faire(cx, f, dico! { "k" => "move", "x" => p.x as f64, "y" => p.y as f64 }, true, sortie);
            }
            "g_stop" => return self.faire(cx, f, dico! { "k" => "stop" }, false, sortie),
            "g_target_near" | "g_target_type" | "g_target_lvl" => {
                let qui = if quoi == "g_target_near" { b.mot("cq") } else { "monstre" };
                let trouve = match (quoi, qui) {
                    ("g_target_type", _) => { let e = b.mot("mo"); self.monstre_proche(cx, |x| r.c.especes.get_index(x.espece).is_some_and(|(k, _)| k == e)) }
                    ("g_target_lvl", _) => { let (a, z) = (self.nombre(cx, f, b.get("a")), self.nombre(cx, f, b.get("b"))); self.monstre_proche(cx, |x| x.moi.niveau as f64 >= a && x.moi.niveau as f64 <= z) }
                    (_, "monstre") => self.monstre_proche(cx, |_| true),
                    _ => self.chercher(cx, qui),
                };
                self.viser(trouve.unwrap_or(0));
                if trouve.is_none() { self.prevenir(cx, "prog.je_ne_trouve_pas_ca_pres_d", &[r.briques.nom_du_choix("cq", qui)]) }
            }
            "g_break_loot" => for i in 0..self.perso.inv.len() {
                let bon = self.perso.inv[i].as_ref().is_some_and(|o| !est_une_piece(r.objet(&o.id)) && r.se_casse(&o.id));
                if bon && !ordre! { "k" => "break", "i" => i as i64 } { break }   // sac plein : on s'arrête
            },
            "save_var" | "load_var" | "save_list" | "load_list" | "forget_all" => self.se_souvenir(cx, b),
            "g_untarget" => self.viser(0),
            "g_stop_attack" => if matches!(self.but, But::Attaquer(_) | But::Lancer { .. }) { return self.faire(cx, f, dico! { "k" => "stop" }, false, sortie) },
            "g_target_name" => {
                let q = self.texte(cx, f, b.get("s"));
                let q = crate::briques::propre(&q);
                let mut mieux: (Id, f32) = (0, 1500.0);
                if !q.is_empty() {
                    let mut voir = |id: Id, p: Point, nom: &str| { let d = p.loin(self.moi.pos); if d < mieux.1 && r.textes.contient(nom, q) { mieux = (id, d) } };
                    for x in cx.monstres.a_la_ronde(&cx.s.carte, self.moi.pos, 2).filter(|x| !x.moi.mort) { voir(x.moi.id, x.moi.pos, &x.nom) }
                    for j in cx.foule.a_la_ronde(&cx.s.carte, self.moi.pos, 2).filter(|j| j.id != self.moi.id && !j.mort) { voir(j.id, j.pos, &j.nom) }
                }
                self.viser(mieux.0);
                if mieux.0 == 0 { self.prevenir(cx, "prog.je_ne_vois_personne_dont_le_nom", &[q]) }
            }
            "g_follow" | "g_follow_leader" => {
                let id = if quoi == "g_follow" { self.cible_du_programme() } else { self.chef(cx) };
                if id == self.moi.id || cx.foule.get(id).is_none() { ceder!("prog.ma_cible_doit_etre_un_autre") }
                return self.faire(cx, f, dico! { "k" => "follow", "t" => id }, false, sortie);
            }
            "g_follow_id" => {
                let id = self.nombre(cx, f, b.get("id")) as Id;
                if self.connu(cx, id).is_none() { ceder!("prog.je_ne_vois_pas_le_n", "id") }
                return self.faire(cx, f, dico! { "k" => "follow", "t" => id }, false, sortie);
            }
            "g_group_list" => { let l = self.membres(cx).into_iter().map(|id| Val::from(self.nom_du_membre(cx, id))).collect(); if let Some(x) = self.atelier.ctx.as_mut().and_then(|c| c.liste(b.mot("l"))) { *x = l } }
            "g_attack" | "g_attack_go" => {
                let id = self.cible_du_programme();
                if self.etre(cx, id).is_none_or(|e| e.mort) { ceder!("prog.je_n_ai_pas_de_cible_utilise") }
                return self.faire(cx, f, dico! { "k" => "attack", "t" => id }, quoi == "g_attack", sortie);
            }
            "g_attack_id" => { let id = self.nombre(cx, f, b.get("id")) as i64; return self.faire(cx, f, dico! { "k" => "attack", "t" => id }, true, sortie) }
            "g_pickup" => {
                let Some(id) = self.chute_proche(cx, b) else { return Suite::Continuer };
                return self.faire(cx, f, dico! { "k" => "pickup", "t" => id }, true, sortie);
            }
            "g_use" => {
                let id = b.mot("ob");
                let (d, Some(i)) = (r.objet(id), self.perso.trouver(id)) else { self.prevenir(cx, "prog.je_n_ai_pas_de", &[r.label(id)]); self.signaler("ev_no_potion", None); return Suite::Ceder };
                // Potion en recharge : on attend, puis on la boit.
                if d["type"] == "potion" && self.boit_encore(cx.temps) { f.attend = Some(Attente::Potion(id.into())); return Suite::Continuer }
                ordre! { "k" => "use", "i" => i as i64 };
                if d["effet"] == "retour" && self.retour > 0.0 { f.attend = Some(Attente::Retour) }
            }
            "g_throw" => match self.perso.trouver(b.mot("ob")) { Some(i) => { ordre! { "k" => "throw", "i" => i as i64 }; } None => self.prevenir(cx, "prog.je_n_ai_pas_de", &[r.label(b.mot("ob"))]) },
            "g_skill" => {
                let (s, id) = (b.mot("sk"), self.cible_du_programme());
                let la = self.etre(cx, id).is_some_and(|e| !e.mort);
                if !la && matches!(t(&r.competence(s)["type"]), "attaque" | "multi" | "debuff" | "elan") { ceder!("prog.je_n_ai_pas_de_cible_utilise") }
                if !ordre! { "k" => "skill", "s" => s, "t" => if la { id } else { 0 } } { return Suite::Ceder }
                if matches!(self.but, But::Lancer { .. }) { f.attend = Some(Attente::Tache) }
            }
            "g_skill_ally" => { let id = self.ami_blesse(cx).map_or(self.moi.id, |(id, _)| id); ordre! { "k" => "skill", "s" => b.mot("sk"), "t" => id }; }
            "g_buff_ally" => {   // le premier membre du groupe, à portée, qui n'a pas encore ce bonus
                let d = r.competence(b.mot("sk"));
                let q = Quoi::lire(t(&d["stat"]));
                let sans = self.amis_proches(cx, n(&d["portee"], 0.0) as f32 + 20.0).into_iter().find(|j| j.id != self.moi.id && q.and_then(|q| j.etats.get(q)).is_none_or(|e| e.valeur <= 0.0)).map(|j| j.id);
                if let Some(id) = sans { ordre! { "k" => "skill", "s" => b.mot("sk"), "t" => id }; }
            }
            "g_skill_id" => {
                let id = self.nombre(cx, f, b.get("id")) as Id;
                let bon = self.connu(cx, id).map(|e| e.joueur.is_some());   // sinon le bonus irait sur moi, sans rien dire
                if bon != Some(true) { ceder!(if bon.is_none() { "prog.je_ne_vois_pas_le_n" } else { "prog.le_n_n_est_pas_un_joueur" }, "id") }
                return self.faire(cx, f, dico! { "k" => "skill", "s" => b.mot("sk"), "t" => id }, false, sortie);
            }
            "g_revive_ally" => {
                let ko = cx.foule.autour(&cx.s.carte, self.moi.pos).filter(|j| j.mort && j.id != self.moi.id).map(|j| (j.id, j.pos, j.pos.loin(self.moi.pos))).filter(|x| x.2 < 500.0).min_by(|a, b| a.2.total_cmp(&b.2));
                match ko {
                    Some((_, p, d)) if d > 100.0 => return self.faire(cx, f, dico! { "k" => "move", "x" => p.x as f64, "y" => p.y as f64 }, true, sortie),
                    Some((id, ..)) => { ordre! { "k" => "revive", "t" => id }; }
                    None => {}
                }
            }
            "g_button_add" => { let x = self.etiquette(cx, f, b.get("b")); self.ajouter_un_bouton(&x) }
            "g_button_del" => { let x = self.etiquette(cx, f, b.get("b")); let x = debut(&x, 16); if let Some(i) = self.atelier.boutons.iter().position(|b| b == x) { self.atelier.boutons.remove(i); } }
            "g_learn" => { ordre! { "k" => "learn", "s" => b.mot("sk") }; }
            "g_mastery_up" => { ordre! { "k" => "mastery_up", "a" => b.mot("ar") }; }
            "g_stat" => { let n = self.nombre(cx, f, b.get("n")) as i64; ordre! { "k" => "stat", "s" => b.mot("ca"), "n" => n }; }
            "g_buy" => { let n = self.nombre(cx, f, b.get("n")) as i64; ordre! { "k" => "buy", "it" => b.mot("ob"), "n" => n }; }
            "g_sell_loot" => for i in 0..self.perso.inv.len() { if self.perso.inv[i].as_ref().is_some_and(|o| r.objet(&o.id)["type"] == "butin") && !ordre! { "k" => "sell", "i" => i as i64 } { break } },
            "g_break_tri" | "g_sell_tri" => {
                let casser = quoi == "g_break_tri";
                for i in 0..self.perso.inv.len() {
                    if !self.perso.inv[i].as_ref().is_some_and(|o| self.tri(r, &o.id, Some(o), b) && (!casser || r.se_casse(&o.id))) { continue }
                    if !ordre! { "k" => if casser { "break" } else { "sell" }, "i" => i as i64 } { break }   // sac plein, ou pas de marchand
                }
            }
            "g_it_equip" | "g_it_break" | "g_it_sell" | "g_it_pet" => {
                let Some(i) = f.objet.and_then(|x| self.perso.case_du_numero(x)) else { ceder!("prog.je_n_ai_pas_cet_objet") };
                let o = self.perso.inv[i].as_ref().expect("case pleine");
                let (i, c) = (i as i64, match quoi { "g_it_equip" => dico! { "k" => "equip", "i" => i as i64, "slot" => self.place_de(r, o) }, "g_it_pet" => dico! { "k" => "pet_put", "i" => i as i64, "n" => o.q }, _ => V::Nul });
                let c = match quoi { "g_it_break" => dico! { "k" => "break", "i" => i }, "g_it_sell" => dico! { "k" => "sell", "i" => i }, _ => c };
                return self.faire(cx, f, c, false, sortie);
            }
            "g_run_log" => self.ecrire_le_bilan(cx.temps),
            "g_run_zero" => self.atelier.bilan = Some(crate::programme::Bilan { depuis: cx.temps, n: Default::default() }),
            "g_pet_tri" | "g_pet_tri_add" => {   // sans « ne ramasse que » avant, il ramasse déjà tout
                let (x, l) = (["fi", "qs", "nv"].map(|k| b.mot(k).to_owned()), &mut self.atelier.tri);
                if quoi == "g_pet_tri" { *l = vec![x] } else if !l.is_empty() && l.len() < 20 && !l.contains(&x) { l.push(x) }
            }
            "g_pet_call" | "g_pet_home" => {
                let (ici, appelle) = (self.genre_du_familier(r).unwrap_or("").to_owned(), quoi == "g_pet_call");
                let genre = if appelle { b.mot("fa").to_owned() } else { ici.clone() };
                if (!ici.is_empty() && ici == genre) == appelle { return Suite::Continuer }   // déjà là, ou déjà parti
                match self.perso.inv.iter().position(|o| o.as_ref().is_some_and(|o| r.objet(&o.id)["familier"] == genre.as_str())) { Some(i) => { ordre! { "k" => "use", "i" => i as i64 }; } None => self.prevenir(cx, "prog.il_me_faut_son_sifflet", &[]) }
            }
            "g_pet_garde" => { ordre! { "k" => "pet_garde", "on" => b.mot("ds") == "sien" }; }
            "g_pet_put" | "g_pet_take" | "g_pet_put_all" | "g_pet_take_all" => self.passer_au_familier(cx, f, b, sortie),
            "g_repair" => { ordre! { "k" => "repair" }; }
            "g_suit_on" | "g_suit_off" => { ordre! { "k" => "job_suit", "on" => quoi == "g_suit_on" }; }
            "g_cart_out" => if self.transport.is_none() {
                match self.perso.inv.iter().position(|o| o.as_ref().is_some_and(|o| r.objet(&o.id)["type"] == "transport")) { Some(i) => { ordre! { "k" => "use", "i" => i as i64 }; } None => self.prevenir(cx, "prog.je_n_ai_pas_de_carte_de", &[]) }
            },
            "g_cart_in" => if self.transport.is_some() { ordre! { "k" => "cart_dismiss" }; },
            "g_ride" | "g_unride" => return self.faire(cx, f, dico! { "k" => "cart_ride", "on" => quoi == "g_ride" }, quoi == "g_ride", sortie),
            "g_goods_buy" => { let n = self.nombre(cx, f, b.get("n")) as i64; ordre! { "k" => "goods_buy", "g" => b.mot("ma"), "n" => n }; }
            "g_goods_sell" => { ordre! { "k" => "goods_sell" }; }
            "g_attack_cart" | "g_attack_job" => {
                let (c, ici) = (&cx.s.carte, self.moi.pos);
                let l: Vec<(Id, Point)> = if quoi == "g_attack_cart" { cx.foule.convois_autour(c, ici).filter(|(j, x)| self.peut_attaquer_un_transport(cx, j, x).is_ok()).map(|(_, x)| (x.id, x.pos)).collect() }
                    else { cx.foule.autour(c, ici).filter(|j| j.id != self.moi.id && !j.mort && self.peut_attaquer(cx, j, "").is_ok()).map(|j| (j.id, j.pos)).collect() };
                let Some((id, _)) = l.into_iter().map(|(id, p)| (id, p.loin(ici))).filter(|x| x.1 < 600.0).min_by(|a, b| a.1.total_cmp(&b.1)) else { ceder!("prog.je_ne_vois_personne_a_attaquer") };
                self.viser(id);
                return self.faire(cx, f, dico! { "k" => "attack", "t" => id }, false, sortie);
            }
            "g_quest_accept" | "g_quest_done" => {
                let accepte = quoi == "g_quest_accept";
                let l: Vec<(String, String)> = if accepte { self.quetes_proposees(r).map(|(id, q)| (id.clone(), q.pnj.clone())).collect() } else { self.quetes_pretes(r).map(|(id, q)| (id.clone(), q.receveur().into())).collect() };
                for (id, pnj) in l { if self.a_cote_de(cx, &pnj).is_ok() { ordre! { "k" => quoi.strip_prefix("g_").unwrap_or(""), "q" => id }; } }
            }
            "g_revive" => { ordre! { "k" => "respawn" }; }
            _ => return Suite::Inconnue,
        }
        Suite::Continuer
    }

    // ------------------------------------------------------------ sa mémoire : gardée avec le personnage, elle survit à l'arrêt du programme

    fn se_souvenir(&mut self, cx: &Scene, b: &Bloc) {
        let Some(c) = &mut self.atelier.ctx else { return };
        let mut memoire = self.perso.autres.remove("memoire").filter(|x| x["v"].is_object() && x["l"].is_object()).unwrap_or_else(|| json!({"v": {}, "l": {}}));
        let garder = |v: &Val| match v { Val::Nombre(x) => Value::from(*x), v => debut(&cx.s.regles.textes.lire(&v.brut(), &self.langue), MEMOIRE_LETTRES).into() };
        let lire = |v: &Value| match v { Value::String(x) => Val::Texte(x.clone()), Value::Bool(x) => Val::Vrai(*x), v => Val::Nombre(n(v, 0.0)) };
        let (v, l) = (debut(b.mot("v"), 30), debut(b.mot("l"), 30));
        let combien = |m: &Value, k: &str, nom: &str| if m[k].get(nom).is_some() { 0 } else { m[k].as_object().map_or(0, |d| d.len()) };
        let mut dire = vec![];
        match b.t.as_str() {
            "save_var" if combien(&memoire, "v", v) >= MEMOIRE_VARIABLES => dire.push((m("prog.sauvegarde_pleine_variables_au", &[&MEMOIRE_VARIABLES.to_string()]), "warn")),
            "save_var" => memoire["v"][v] = garder(c.vars.get(v).unwrap_or(&0.0.into())),
            "load_var" => match memoire["v"].get(v) { Some(x) => c.mettre(v, lire(x)), None => dire.push((m("prog.rien_de_sauvegarde_pour", &[v]), "info")) },
            "save_list" if combien(&memoire, "l", l) >= MEMOIRE_LISTES => dire.push((m("prog.sauvegarde_pleine_listes_au", &[&MEMOIRE_LISTES.to_string()]), "warn")),
            "save_list" => {
                let sa_liste = c.liste(l).cloned().unwrap_or_default();
                if sa_liste.len() > MEMOIRE_ELEMENTS { dire.push((m("prog.seuls_les_premiers_elements_de", &[&MEMOIRE_ELEMENTS.to_string(), l]), "warn")) }
                memoire["l"][l] = sa_liste.iter().take(MEMOIRE_ELEMENTS).map(garder).collect();
            }
            "load_list" => match memoire["l"].get(l).and_then(Value::as_array) { Some(x) => if let Some(l) = c.liste(l) { *l = x.iter().map(lire).collect() }, None => dire.push((m("prog.rien_de_sauvegarde_pour_la", &[l]), "info")) },
            _ => memoire = json!({"v": {}, "l": {}}),
        }
        self.perso.autres.insert("memoire".into(), memoire);
        self.a_sauver = true;
        for (x, genre) in dire { self.dire(&x, genre, cx.temps) }
    }

    /// Donner des objets au familier ou les lui reprendre : n fois un objet, ou toute une sorte.
    fn passer_au_familier(&mut self, cx: &Scene, f: &mut Fil, b: &Bloc, sortie: &mut Sortie) {
        let (r, donne, tout, id) = (&cx.s.regles, b.t.starts_with("g_pet_put"), b.t.ends_with("_all"), b.mot("ob"));
        let mut reste = if tout { 1_000_000 } else { self.nombre(cx, f, b.get("n")) as i64 };
        if self.familier.is_none() { return self.prevenir(cx, "jeu.mon_familier_n_est_pas_la", &[]) }
        let (mut vu, combien) = (false, if donne { self.perso.inv.len() } else { self.perso.fam_sac.as_ref().map_or(0, |l| l.len()) });
        for i in 0..combien {
            if reste <= 0 { return }
            let sac = if donne { Some(&self.perso.inv) } else { self.perso.fam_sac.as_ref() };
            let Some(o) = sac.and_then(|l| l.get(i)?.as_ref()) else { continue };
            if est_objet_de_quete(r, &o.id) || !(if tout { self.tri(r, &o.id, Some(o), b) } else { o.id == id }) || donne && tout && r.objet(&o.id)["type"] == "familier" { continue }
            vu = true;
            let q = reste.min(o.q);
            if !self.commander(cx, dico! { "k" => if donne { "pet_put" } else { "pet_take" }, "i" => i as i64, "n" => q }, sortie) { return }   // plein : on s'arrête là
            reste -= q;
        }
        if !vu && !tout { self.prevenir(cx, if donne { "prog.je_n_ai_pas_de" } else { "prog.mon_familier_n_a_pas_de" }, &[r.label(id)]) }
    }

    // ------------------------------------------------------------ chercher

    /// L'objet correspond-il aux menus de cette brique (sorte, sceau, niveau) ? Sans exemplaire : une chose de quête.
    fn tri(&self, r: &Regles, id: &str, o: Option<&crate::perso::Objet>, b: &Bloc) -> bool {
        let sorte = if b.p.iter().any(|(k, _)| k == "fi") { b.mot("fi") } else { b.mot("fs") };
        match o { Some(o) => r.tri(o, sorte, b.mot("qs"), b.mot("nv"), self.perso.niveau), None => r.tri(&crate::perso::Objet::simple(id, 1), sorte, b.mot("qs"), b.mot("nv"), self.perso.niveau) }
    }
    pub fn numeros_du_tri(&self, r: &Regles, b: &Bloc) -> Vec<i64> { self.perso.inv.iter().flatten().filter(|o| self.tri(r, &o.id, Some(o), b)).map(|o| o.uid).collect() }

    fn etre<'a>(&self, cx: &Scene<'a>, id: Id) -> Option<Etre<'a>> {
        let vide = Etre { id, joueur: None, monstre: None, maitre: 0, pos: Point::default(), vie: 1.0, vie_max: 1.0, niveau: 1, mort: false, nom: String::new(), etats: None };
        if let Some(j) = cx.foule.get(id) { return Some(Etre { joueur: Some(j), pos: j.pos, vie: j.vie, vie_max: j.vie_max, niveau: j.niveau, mort: j.mort, nom: j.nom.clone(), etats: Some(&j.etats), ..vide }) }
        if let Some(x) = cx.monstres.get(id) { let c = &x.moi; return Some(Etre { monstre: Some(x), pos: c.pos, vie: c.vie, vie_max: c.vie_max, niveau: c.niveau, mort: c.mort, nom: x.nom.clone(), etats: Some(&c.etats), ..vide }) }
        if let Some((j, x)) = cx.foule.transport(id) { return Some(Etre { maitre: j.id, pos: x.pos, vie: x.vie, vie_max: x.vie_max, nom: x.nom.clone(), etats: Some(&x.etats), ..vide }) }
        if let Some(p) = cx.pnjs.get(id) { return Some(Etre { pos: p.pos, nom: p.nom.clone(), ..vide }) }
        cx.sol.get(id).map(|x| Etre { pos: x.pos, nom: x.objet.nom(&cx.s.regles), ..vide })
    }
    /// Quelqu'un que je vois, ou un membre de mon groupe (ou son transport), même de loin.
    fn connu<'a>(&self, cx: &Scene<'a>, id: Id) -> Option<Etre<'a>> {
        let e = self.etre(cx, id)?;
        let qui = if e.maitre != 0 { e.maitre } else { id };
        (qui == self.moi.id || self.groupe != 0 && cx.foule.get(qui).is_some_and(|j| j.groupe == self.groupe) || e.pos.loin(self.moi.pos) <= VUE).then_some(e)
    }

    fn injoignable(&self, id: Id, temps: f64) -> bool { self.injoignables.iter().any(|(x, fin)| *x == id && avant(temps, *fin)) }

    fn monstre_proche(&self, cx: &Scene, bon: impl Fn(&Monstre) -> bool) -> Option<Id> {
        let c = &cx.s.carte;
        let en_ville = |p: Point| { let (x, y) = case_de(c, p); c.en_ville(x, y) };
        cx.monstres.autour(c, self.moi.pos).filter(|x| !x.moi.mort && bon(x)).map(|x| (x, x.moi.pos.loin(self.moi.pos))).filter(|(x, d)| *d < CHERCHE && !en_ville(x.moi.pos) && !self.injoignable(x.moi.id, cx.temps))
            .min_by(|a, b| a.1.total_cmp(&b.1)).map(|(x, _)| x.moi.id)
    }

    fn peut_frapper(&self, cx: &Scene, id: Id) -> bool {
        if let Some(j) = cx.foule.get(id) { return self.duel == id || id != self.moi.id && self.peut_attaquer(cx, j, "").is_ok() }
        if let Some((j, x)) = cx.foule.transport(id) { return self.peut_attaquer_un_transport(cx, j, x).is_ok() }
        cx.monstres.get(id).is_some()
    }
    /// Correspond-il au choix du menu (monstre, bandit d'un convoi, joueur d'un métier, ennemi, transport...) ?
    fn est_un(&self, cx: &Scene, e: &Etre, quoi: &str) -> bool {
        if e.id == self.moi.id { return false }
        match quoi {
            "monstre" => e.monstre.is_some(),
            "bandit" => e.monstre.is_some_and(|x| x.est_un_bandit()),
            "voleur" | "marchand" | "chasseur" => e.joueur.is_some_and(|j| j.metier.is_some() && j.metier == Metier::lire(quoi)),
            "pvp" => e.joueur.is_some() && self.peut_frapper(cx, e.id),
            "transport" => e.maitre != 0 && self.peut_frapper(cx, e.id),
            "ennemi" => self.peut_frapper(cx, e.id),
            _ => false,
        }
    }
    /// Le plus proche qui correspond au choix. Ceux que je peux attaquer passent avant les autres (un marchand peut choisir un chasseur ami, pour le suivre).
    fn chercher(&self, cx: &Scene, quoi: &str) -> Option<Id> {
        let (c, ici) = (&cx.s.carte, self.moi.pos);
        let monstres = cx.monstres.autour(c, ici).filter(|x| !x.moi.mort && { let (x, y) = case_de(c, x.moi.pos); !c.en_ville(x, y) }).map(|x| (x.moi.id, x.moi.pos));
        let joueurs = cx.foule.autour(c, ici).filter(|j| !j.mort).map(|j| (j.id, j.pos));
        let convois = cx.foule.convois_autour(c, ici).map(|(_, x)| (x.id, x.pos));
        monstres.chain(joueurs).chain(convois).map(|(id, p)| (id, p.loin(ici))).filter(|(id, d)| *d <= CHERCHE && !self.injoignable(*id, cx.temps) && self.etre(cx, *id).is_some_and(|e| self.est_un(cx, &e, quoi)))
            .map(|(id, d)| (id, if self.peut_frapper(cx, id) { d } else { d + 10000.0 })).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    }

    fn chute_proche(&self, cx: &Scene, b: &Bloc) -> Option<Id> {
        let (r, ici) = (&cx.s.regles, self.moi.pos);
        let charge = self.depart <= 0.0 && self.metier().is_some_and(Metier::transporte) && self.place_pour_des_caisses(r).is_ok();   // sinon on ne s'acharne pas sur des caisses impossibles à prendre
        let sol = cx.sol.autour(&cx.s.carte, ici).filter(|x| self.tri(r, &x.objet.id, Some(&x.objet), b) && (charge || !est_une_marchandise(r, &x.objet.id)) && x.permis(&self.perso.id, cx.temps)).map(|x| (x.id, x.pos));
        let choses = self.choses_au_sol().filter(|(_, qui, _)| self.tri(r, qui, None, b)).map(|(id, _, p)| (id, p));
        sol.chain(choses).map(|(id, p)| (id, p.loin(ici))).filter(|(id, d)| *d < 320.0 && !self.injoignable(*id, cx.temps)).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    }

    // ------------------------------------------------------------ son groupe

    fn membres(&self, cx: &Scene) -> Vec<Id> { cx.groupes.get(&self.groupe).map_or_else(|| vec![self.moi.id], |g| g.membres.clone()) }
    fn chef(&self, cx: &Scene) -> Id { cx.groupes.get(&self.groupe).map_or(self.moi.id, |g| g.chef) }
    fn nom_du_membre(&self, cx: &Scene, id: Id) -> String { cx.foule.get(id).map_or(String::new(), |j| j.nom.clone()) }
    /// (RpgWorld.party_near)
    fn amis_proches<'a>(&self, cx: &Scene<'a>, loin: f32) -> Vec<&'a Vu> {
        let l = self.membres(cx).into_iter().filter_map(|id| cx.foule.get(id));
        let mut l: Vec<&Vu> = if self.groupe == 0 { l.collect() } else { l.filter(|j| !j.mort && j.pos.loin(self.moi.pos) <= loin).collect() };
        if !l.iter().any(|j| j.id == self.moi.id) && let Some(moi) = cx.foule.get(self.moi.id) { l.push(moi) }
        l
    }
    /// Le plus blessé de ceux qui sont près de moi, moi compris, et sa vie en % ; None : tout le monde est en pleine forme.
    fn ami_blesse(&self, cx: &Scene) -> Option<(Id, f64)> {
        let mut mieux: Option<(Id, f64)> = None;
        for j in self.amis_proches(cx, PROCHES) {
            let (vie, max) = if j.id == self.moi.id { (self.moi.vie, self.moi.vie_max) } else { (j.vie, j.vie_max) };
            if vie < max && mieux.is_none_or(|(_, x)| vie / max < x) { mieux = Some((j.id, vie / max)) }
        }
        mieux
    }
    /// Le joueur qui porte ce nom : dans mon groupe, ou près de moi.
    fn joueur_nomme(&self, cx: &Scene, nom: &str) -> Option<Id> {
        let q = crate::briques::propre(nom).to_lowercase();
        if q.is_empty() { return None }
        let pareil = |j: &&Vu| j.nom.to_lowercase() == q;
        self.membres(cx).into_iter().filter_map(|id| cx.foule.get(id)).find(pareil).or_else(|| cx.foule.a_la_ronde(&cx.s.carte, self.moi.pos, 2).filter(pareil).find(|j| j.pos.loin(self.moi.pos) <= VUE)).map(|j| j.id)
    }
    /// Le membre de mon groupe qui fait ce métier : debout, puis en tenue, puis le plus proche de moi.
    fn membre_du_metier(&self, cx: &Scene, metier: &str) -> Option<Id> {
        let metier = Metier::lire(metier)?;
        let l = self.membres(cx).into_iter().filter_map(|id| cx.foule.get(id)).filter(|j| j.id != self.moi.id && j.fait == Some(metier));
        l.map(|j| (j.id, j.pos.loin(self.moi.pos) + if j.metier.is_some() { 0.0 } else { 1e6 } + if j.mort { 1e7 } else { 0.0 })).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    }

    /// Ceux qui viennent de frapper un joueur, ou son transport (RpgWorld.attackers_of).
    fn attaquants(&self, cx: &Scene, id: Id) -> Vec<Id> {
        let l: Vec<Id> = match (cx.foule.get(id), cx.foule.transport(id)) {
            (Some(j), _) => j.attaquants.iter().chain(j.attelage.iter().flat_map(|x| &x.attaquants)).copied().collect(),
            (_, Some((_, x))) => x.attaquants.clone(),
            _ => vec![],
        };
        let mut s = vec![];
        for a in l { if !s.contains(&a) && self.etre(cx, a).is_some_and(|e| !e.mort) { s.push(a) } }
        s
    }
    /// Celui qui l'attaque. Si j'en combats déjà un, c'est lui ; sinon le plus proche que je peux frapper.
    fn attaquant_de(&self, cx: &Scene, id: Id) -> Option<Id> {
        let l = self.attaquants(cx, id);
        if let But::Attaquer(x) | But::Lancer { cible: x, .. } = self.but && l.contains(&x) { return Some(x) }
        l.into_iter().filter_map(|a| Some((a, self.etre(cx, a)?.pos.loin(self.moi.pos) + if self.peut_frapper(cx, a) { 0.0 } else { 1e6 }))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    }

    // ------------------------------------------------------------ ce qu'une brique ronde ou pointue lui apprend (RpgVM._game_rep)

    pub fn capter(&mut self, cx: &Scene, f: &mut Fil, b: &Bloc) -> Option<Val> {
        let (r, temps, moi) = (&cx.s.regles, cx.temps, self.moi.id);
        let quoi = b.t.as_str();
        // Celui dont la brique donne le numéro.
        macro_rules! connu { () => { { let id = self.nombre(cx, f, b.get("a")) as Id; self.connu(cx, id) } } }
        macro_rules! cible { () => { self.etre(cx, self.cible_du_programme()) } }
        let p = &self.perso;
        Some(match quoi {
            "g_level" => p.niveau.into(),
            "g_hp" => rond(self.moi.vie).into(),
            "g_hp_pct" => pour_cent(self.moi.vie, self.moi.vie_max).into(),
            "g_mp" => rond(self.mana).into(),
            "g_mp_pct" => pour_cent(self.mana, self.mana_max()).into(),
            "g_gold" => p.or.into(),
            "g_points" => p.points.into(),
            "g_sp" => p.sp.into(),
            "g_xp_pct" => pour_cent(p.xp as f64, crate::perso::xp_du_niveau(r, p.niveau_vu()) as f64).into(),
            "g_count" => p.combien(b.mot("ob")).into(),
            "g_free" => (p.places_libres(r) as i64).into(),
            "g_target" => self.cible_du_programme().into(),
            "g_target_label" => cible!().map_or(String::new(), |e| e.nom).into(),
            "g_group_count" => (self.membres(cx).len() as i64).into(),
            "g_group_name" | "g_member_id" => {
                let i = self.nombre(cx, f, b.get("a")) as i64 - 1;
                let id = usize::try_from(i).ok().and_then(|i| self.membres(cx).get(i).copied());
                if quoi == "g_group_name" { id.map_or(String::new(), |id| self.nom_du_membre(cx, id)).into() } else { id.unwrap_or(0).into() }
            }
            "g_leader_name" => self.nom_du_membre(cx, self.chef(cx)).into(),
            "g_my_name" => p.nom.as_str().into(),
            "g_leader_id" => self.chef(cx).into(),
            "g_player_id" => { let nom = self.texte(cx, f, b.get("a")); return numero(self.joueur_nomme(cx, &nom)) }
            "g_job_id" => return numero(self.membre_du_metier(cx, b.mot("jb"))),
            "g_is_job" => connu!().and_then(|e| e.joueur).is_some_and(|j| j.fait.is_some() && j.fait == Metier::lire(b.mot("jb"))).into(),
            "g_cart_of" => connu!().and_then(|e| e.joueur?.attelage.as_ref()).map_or(0, |x| x.id).into(),
            "g_attacked_id" => connu!().is_some_and(|e| !self.attaquants(cx, e.id).is_empty()).into(),
            "g_attacker_of" => { let e = connu!(); return numero(e.and_then(|e| self.attaquant_de(cx, e.id))) }
            "g_has_target" => cible!().is_some_and(|e| !e.mort).into(),
            "g_target_is" => cible!().is_some_and(|e| self.est_un(cx, &e, b.mot("cq"))).into(),
            "g_target_dead" => cible!().is_none_or(|e| e.mort).into(),
            "g_near_mob" => return numero(self.monstre_proche(cx, |_| true)),
            "g_dist" => connu!().map_or(-1.0, |e| e.pos.loin(self.moi.pos).round() as f64).into(),
            "g_hp_of" => connu!().map_or(0.0, |e| rond(e.vie)).into(),
            "g_hp_pct_of" => connu!().map_or(0.0, |e| pour_cent(e.vie, e.vie_max)).into(),
            "g_lvl_of" => connu!().map_or(0, |e| e.niveau).into(),
            "g_in_town" => self.en_ville(&cx.s.carte).into(),
            "g_fighting" => avant(temps, self.moi.combat_a + 3.0).into(),
            "g_following" => matches!(self.but, But::Suivre(_)).into(),
            "g_attacking" => matches!(self.but, But::Attaquer(_) | But::Lancer { .. }).into(),   // aussi pendant que je m'approche de ma cible
            "g_attacked" => avant(temps, self.attaque_a + 3.0).into(),
            "g_drops" => { let pres = |p: Point| p.loin(self.moi.pos) < 320.0; ((cx.sol.autour(&cx.s.carte, self.moi.pos).filter(|x| pres(x.pos)).count() + self.choses_au_sol().filter(|x| pres(x.2)).count()) as i64).into() }
            "g_worn" => (p.prix_reparation(r) > 0).into(),
            "g_cargo" => self.caisses().into(),
            "g_cargo_free" => (self.places(r) - self.caisses()).max(0).into(),
            "g_cart_hp" => self.transport.as_ref().map_or(0.0, |x| pour_cent(x.moi.vie, x.moi.vie_max)).into(),
            "g_cart_dist" => self.transport.as_ref().map_or(-1.0, |x| if x.assis { 0.0 } else { x.moi.pos.loin(self.moi.pos).round() as f64 }).into(),
            "g_job_lvl" => self.niveau_de_metier(r).into(),
            "g_has_cart" => self.transport.is_some().into(),
            "g_riding" => self.assis().into(),
            "g_suited" => self.en_tenue().is_some().into(),
            "g_x" => (self.moi.pos.x.round() as f64).into(),
            "g_y" => ((repere(cx) - self.moi.pos.y as f64).round()).into(),
            "g_quest_ready" => self.quetes_pretes(r).next().is_some().into(),
            "g_dead" => self.moi.mort.into(),
            "g_ally_low" => self.ami_blesse(cx).map_or(100.0, |(_, x)| (x * 100.0).round()).into(),
            "g_allies" => (self.amis_proches(cx, PROCHES).len() as i64 - 1).into(),
            "g_skill_ready" => r.c.competences.get_index_of(b.mot("sk")).is_some_and(|s| self.prete(r, s, temps).is_ok()).into(),
            "g_knows" => p.competences.contains_key(b.mot("sk")).into(),
            "g_mastery" => p.maitrises.get(b.mot("ar")).copied().unwrap_or(0).into(),
            "g_bad_state" => { let e = &self.moi.etats; let mauvais = |q: Quoi| e.get(q).is_some_and(|e| q != Quoi::Vitesse || e.valeur < 0.0); if b.mot("ms") == "tous" { MAUVAIS.into_iter().any(mauvais) } else { Quoi::lire(b.mot("ms")).is_some_and(mauvais) }.into() }
            "g_count_tri" => p.inv.iter().flatten().filter(|o| self.tri(r, &o.id, Some(o), b)).map(|o| o.q).sum::<i64>().into(),
            "g_has_tri" => { let x = p.inv.iter().flatten().find(|o| self.tri(r, &o.id, Some(o), b)).map(|o| o.uid); if x.is_some() { f.objet = x } x.is_some().into() }
            "g_wear_tri" => p.eq.values().any(|o| self.tri(r, &o.id, Some(o), b)).into(),
            "g_it_is" | "g_it_ob" | "g_it_better" | "g_it_lvl" | "g_it_plus" | "g_it_opt" | "g_it_price" | "g_it_name" => {
                let o = f.objet.and_then(|x| p.case_du_numero(x)).and_then(|i| p.inv[i].as_ref());
                match (quoi, o) {
                    ("g_it_is", o) => o.is_some_and(|o| self.tri(r, &o.id, Some(o), b)).into(),
                    ("g_it_ob", o) => o.is_some_and(|o| o.id == b.mot("ob")).into(),
                    ("g_it_better", o) => o.is_some_and(|o| self.mieux(r, o)).into(),
                    ("g_it_name", o) => o.map_or(String::new(), |o| o.nom(r)).into(),
                    (_, None) => 0.0.into(),
                    ("g_it_lvl", Some(o)) => r.niveau_de(&o.id).into(),
                    ("g_it_plus", Some(o)) => o.plus.into(),
                    ("g_it_opt", Some(o)) => o.charges(b.mot("oi")).into(),
                    (_, Some(o)) => o.prix_de_vente(r).into(),
                }
            }
            "g_run" => self.bilan(b.mot("bi"), temps).into(),
            "g_run_h" => self.bilan_par_heure(b.mot("bi"), temps).into(),
            "g_run_mob" => self.bilan(&format!("mo:{}", b.mot("mo")), temps).into(),
            "g_run_ob" => self.bilan(&format!("ob:{}", b.mot("ob")), temps).into(),
            "g_pet_count" => p.fam_sac.iter().flatten().flatten().filter(|o| o.id == b.mot("ob")).map(|o| o.q).sum::<i64>().into(),
            "g_pet_free" => p.fam_sac.as_ref().map_or(r.nombre("inventaire", "familier", 30.0) as i64, |l| l.iter().filter(|o| o.is_none()).count() as i64).into(),
            "g_has_pet" => self.familier.is_some().into(),
            "g_pet_keeps" => p.garde().into(),
            "g_has_buff" => Quoi::lire(b.mot("bf")).is_some_and(|q| self.moi.etats.a(q)).into(),
            "g_has_buff_id" => {   // ralenti : pas l'effet vitesse
                let q = Quoi::lire(b.mot("bf"));
                let id = self.nombre(cx, f, b.get("a")) as Id;
                let bon = |e: &Etats| q.and_then(|q| e.get(q)).is_some_and(|e| e.quoi != Quoi::Vitesse || e.valeur >= 0.0);
                if id == moi { bon(&self.moi.etats).into() } else { self.connu(cx, id).and_then(|e| e.etats).is_some_and(bon).into() }
            }
            _ => return None,
        })
    }
}

/// Dans les briques, y va vers le haut (RpgWorld.block_y).
fn repere(cx: &Scene) -> f64 { n(&cx.s.regles.de_la_carte("monde")["repere_y"], cx.s.carte.hauteur as f64) * TUILE as f64 }
