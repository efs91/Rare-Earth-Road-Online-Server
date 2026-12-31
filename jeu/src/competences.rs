//! Les compétences : les apprendre, les demander, les lancer (RpgWorld : _skill, _cast, _cast_geste, _learn, _mastery_up).
use crate::{catalogue::{Catalogue, Competence, Genre}, chemin::{Point, TUILE, case_de}, combat::{Action, Depart, Element, Etat, Prevu, Quoi, Suite},
    joueur::{But, Joueur}, monde::{Contexte, Scene, Sortie, VersJoueur, avant}, monstres::VersMonstre, quetes::Sorte, regles::Regles, vue::{Effet, Id}};
use commun::{langue::m, liste};

/// En mètres par seconde ; une case fait 2 m.
const VOL_FLECHE: f64 = 45.0;
const VOL_BOULE: f64 = 22.0;
/// En secondes.
const VOL_SORT: f64 = 0.22;
const VOL_PLUIE: f64 = 0.65;

impl Competence {
    /// Il lui faut un monstre pour cible.
    pub fn vise(&self) -> bool { match self.genre { Genre::Buff | Genre::Passif | Genre::Soin => false, Genre::Zone => self.portee > 0.0, _ => true } }
    pub fn prix(&self, rang: i64) -> i64 { (self.sp * (1.0 + 0.5 * (rang - 1) as f64)).round() as i64 }
    fn cout(&self, rang: i64) -> f64 { self.mana * (1.0 + 0.12 * (rang - 1).max(0) as f64) }
    /// Sa propre liste (vitesse), sinon un peu plus à chaque rang.
    fn bonus(&self, c: &Catalogue, rang: i64) -> f64 {
        if self.bonus_rangs.is_empty() { self.bonus * c.progression.effet_du_rang(rang) } else { self.bonus_rangs[(rang.max(1) as usize).min(self.bonus_rangs.len()) - 1] }
    }
}

impl Joueur {
    fn rang(&self, c: &Catalogue, s: usize) -> i64 { c.competences.get_index(s).and_then(|(sid, _)| self.perso.competences.get(sid)).copied().unwrap_or(0) }

    pub fn monter_la_maitrise(&mut self, r: &Regles, arbre: &str, temps: f64) -> Result<(), String> {
        let (c, p) = (&r.c, &mut self.perso);
        let Some(a) = c.arbres.get(arbre) else { return Err(m("jeu.je_ne_connais_pas_cette", &[])) };
        let n = p.maitrises.get(arbre).copied().unwrap_or(0);
        if n >= p.niveau { return Err(m("jeu.une_maitrise_ne_peut_pas", &[&p.niveau.to_string()])) }
        if p.maitrises.values().sum::<i64>() >= c.progression.maitrise_totale { return Err(m("jeu.j_ai_atteint_le_total_maximum", &[])) }
        let prix = c.progression.sp_maitrise_base * (n + 1);
        if p.sp < prix { return Err(m("jeu.il_me_faut_sp_pour_monter_cette", &[&prix.to_string()])) }
        p.sp -= prix;
        p.maitrises.insert(arbre.into(), n + 1);
        self.recalculer(r);
        self.dire(&m("jeu.maitrise_niveau", &[&a.label, &(n + 1).to_string()]), "ok", temps);
        Ok(())
    }

    /// Apprendre une compétence, ou monter son rang si elle est déjà connue.
    pub fn apprendre(&mut self, cx: &Contexte, sid: &str, sortie: &mut Sortie) -> Result<(), String> {
        let (r, temps) = (&cx.s.regles, cx.temps);
        let (c, p) = (&r.c, &mut self.perso);
        let Some(d) = c.competences.get(sid) else { return Err(m("jeu.je_ne_connais_pas_cette_2", &[])) };
        let rang = p.competences.get(sid).copied().unwrap_or(0) + 1;
        if rang > d.rangs { return Err(m("jeu.est_deja_au_rang_maximum", &[&d.label])) }
        let faut = d.maitrise + c.progression.palier_rang * (rang - 1);
        if p.maitrises.get(&d.arbre).copied().unwrap_or(0) < faut { return Err(m("jeu.il_faut_la_maitrise_au_niveau", &[&c.arbres[&d.arbre].label, &faut.to_string()])) }
        let prix = d.prix(rang);
        if p.sp < prix { return Err(m("jeu.il_me_faut_sp", &[&prix.to_string()])) }
        p.sp -= prix;
        p.competences.insert(sid.into(), rang);
        self.recalculer(r);
        self.dire(&if rang == 1 { m("jeu.nouvelle_competence", &[&d.label]) } else { m("jeu.passe_au_rang", &[&d.label, &rang.to_string()]) }, "ok", temps);
        if rang == 1 { self.progresser(cx, Sorte::Apprendre, sortie) }
        if d.genre == Genre::Passif { sortie.effets.push(Effet::sort(d.fx.as_deref().unwrap_or(sid), String::new(), self.moi.pos, self.moi.pos, self.moi.id)) }
        Ok(())
    }

    /// Sa portée propre, sinon celle de l'arme (pixels).
    pub fn portee(&self, d: &Competence) -> f32 { if d.portee > 0.0 || d.genre == Genre::Elan { d.portee as f32 } else { self.valeurs.portee as f32 + 14.0 } }

    fn se_recharge(&self, s: usize, temps: f64) -> bool { self.recharges.iter().any(|(k, fin)| *k == s && avant(temps, *fin)) }

    /// Peut-il la lancer maintenant ? Sinon, pourquoi.
    pub fn prete(&self, r: &Regles, s: usize, temps: f64) -> Result<(), String> {
        let c = &r.c;
        let (d, rang) = (&c.competences[s], self.rang(c, s));
        if rang == 0 { return Err(m("jeu.je_n_ai_pas_appris", &[&d.label])) }
        if self.moi.etats.fige() { return Err(m(if self.moi.etats.a(Quoi::Gel) { "jeu.je_suis_gele" } else { "jeu.je_suis_etourdi" }, &[])) }
        if d.genre == Genre::Passif { return Err(m("jeu.est_toujours_active", &[&d.label])) }
        let a = &c.arbres[&d.arbre];
        if !a.armes.is_empty() && !a.armes.iter().any(|x| x == self.arme()) { return Err(m("jeu.il_faut_une_arme_du_type", &[&m("-", &[&a.label])])) }
        if !a.armes.is_empty() { self.arme_cassee(r)? }
        if self.se_recharge(s, temps) { return Err(m("jeu.se_recharge", &[&d.label])) }
        if self.mana < d.cout(rang) { return Err(m("jeu.pas_assez_de_mana", &[])) }
        Ok(())
    }

    /// L'ordre « compétence » : une attaque attend d'être à portée, un soin ou un bonus part tout de suite.
    pub fn demander(&mut self, cx: &Scene, sid: &str, cible: Id, sortie: &mut Sortie) -> Result<(), String> {
        let (c, temps) = (&cx.s.regles.c, cx.temps);
        let Some(s) = c.competences.get_index_of(sid) else { return Err(m("jeu.je_ne_connais_pas_cette_2", &[])) };
        let d = &c.competences[s];
        // En recharge : pas de phrase, ça encombre le combat.
        if let Err(pourquoi) = self.prete(&cx.s.regles, s, temps) { return Err(if self.se_recharge(s, temps) { String::new() } else { pourquoi }) }
        if d.vise() {
            let Some((cible, p)) = [cible, self.cible].into_iter().find_map(|id| Some((id, self.ennemi(cx, id)?))) else { return Err(m("jeu.il_me_faut_une_cible_pour", &[&d.label])) };
            if self.tous_deux_en_ville(cx, p) { return Err(m("jeu.on_ne_se_bat_pas_en_ville", &[])) }
            self.cible = cible;
            self.descendre();
            self.vouloir(But::Lancer { s, cible, lance: false });
            return Ok(());
        }
        // Une attaque autour de lui ; les soins et les bonus se lancent depuis le transport.
        if !matches!(d.genre, Genre::Buff | Genre::Soin) { self.descendre() }
        // Sans portée (soin de zone, bonus d'arme) : pour lui, même si un autre joueur est choisi. Jamais pour un ennemi.
        let ami = cx.foule.get(cible).filter(|j| d.portee > 0.0 && !j.mort && j.id != self.moi.id && !self.en_guerre_avec(j));
        if let Some(j) = ami {
            if j.pos.loin(self.moi.pos) > d.portee.max(60.0) as f32 + 20.0 { return Err(m("jeu.mon_allie_est_trop_loin", &[])) }
            if d.genre == Genre::Buff && d.stat.and_then(|q| j.etats.get(q)).is_some_and(|e| e.valeur > d.bonus(c, self.rang(c, s)) + 0.001) { return Err(m("jeu.buff_plus_fort", &[&j.nom])) }
        }
        let cible = ami.map_or(self.moi.id, |j| j.id);
        if temps < self.moi.occupe {   // version 3D : après le geste en cours
            if self.attend.len() < 3 && !self.attend.iter().any(|(k, ..)| *k == s) { self.attend.push((s, cible, self.source_programme)) }
            return Ok(());
        }
        self.lancer_sur(cx, s, cible, sortie)
    }

    /// Un soin ou un bonus, pour lui ou pour un autre joueur.
    pub fn lancer_sur(&mut self, cx: &Scene, s: usize, cible: Id, sortie: &mut Sortie) -> Result<(), String> {
        let (cible, vers) = cx.foule.get(cible).filter(|j| !j.mort && j.id != self.moi.id).map_or((self.moi.id, self.moi.pos), |j| (j.id, j.pos));
        self.lancer(cx, s, cible, vers, sortie)
    }

    pub fn lancer(&mut self, cx: &Scene, s: usize, cible: Id, vers: Point, sortie: &mut Sortie) -> Result<(), String> {
        let (c, temps) = (&cx.s.regles.c, cx.temps);
        self.prete(&cx.s.regles, s, temps)?;
        let ((sid, d), p, rang) = (c.competences.get_index(s).expect("compétence"), &c.progression, self.rang(c, s));
        self.mana -= d.cout(rang);
        self.recharges.push((s, temps + d.recharge));
        self.moi.attente = self.moi.attente.max(0.6);
        let origine = self.moi.pos;
        if self.moi.prog { self.progresser(cx, Sorte::CompetenceProgramme, sortie) }
        let action = match d.genre { Genre::Soin => Action::Soin, Genre::Buff | Genre::Passif => Action::Sort, _ if d.magique => Action::Sort, _ => Action::Attaque };
        // Sur le transport, il ne se tourne pas : la bête tournerait avec lui.
        self.moi.agir(action, if self.assis() { origine } else { vers }, temps);
        (self.dessin, self.geste) = (d.fx.as_ref().unwrap_or(sid).clone(), liste![]);
        let savoir = 1.0 + p.maitrise_competence * self.perso.maitrises.get(&d.arbre).copied().unwrap_or(0) as f64;
        let (mult, v) = (d.mult * savoir * p.puissance_du_rang(rang), self.valeurs);
        let (phys, mag) = if d.magique { (0.0, (v.mag + v.int * 0.8 + self.moi.niveau as f64 * 3.0) * mult) } else { (v.phys * mult, 0.0) };
        let element = Element::lire(&d.arbre);
        let mut x = Depart { s, rang, cible, phys, mag, lent: d.ralenti, element: element.filter(|_| d.magique), origine, vers, vol: 0.0, liens: vec![] };
        if self.en_3d {
            let (nom, quand) = self.choisir_geste(c, Some(s));
            self.geste = liste![nom.as_str()];
            if !matches!(d.genre, Genre::Buff | Genre::Soin) { self.suivre_le_geste(cx, d, x, &nom, &quand); return Ok(()) }
            // Un soin ou un bonus agit tout de suite ; le coup suivant laisse finir le geste.
            self.moi.attente = self.moi.attente.max(quand[quand.len() - 1] + 0.3);
        }
        let mut suit = 0;
        match d.genre {
            Genre::Attaque => self.frapper(cx, cible, phys, mag, x.lent, x.element, sortie),
            Genre::Elan => { self.bondir(cx, vers); x.vers = self.moi.pos; self.frapper(cx, cible, phys, mag, x.lent, x.element, sortie) }
            Genre::Multi => {
                let vises = self.vises(cx, cible, vers, d);
                x.liens = liens(d, &vises);
                for (id, _) in vises { self.frapper(cx, id, phys, mag, x.lent, x.element, sortie) }
            }
            Genre::Zone => { if !d.vise() { x.vers = self.moi.pos } self.zone(cx, &x, sortie) }
            Genre::Debuff => { suit = cible; self.frapper(cx, cible, phys, mag, 0.0, x.element, sortie); self.affaiblir(cx, &x, sortie) }
            Genre::Soin => {
                let soin = d.valeur.unwrap_or(50.0) * (1.0 + v.int / 50.0) * savoir * p.puissance_du_rang(rang);
                match d.rayon {
                    Some(r) => {
                        x.vers = self.moi.pos;
                        for j in cx.foule.autour(&cx.s.carte, self.moi.pos).filter(|j| j.id != self.moi.id && !j.mort && j.pos.loin(self.moi.pos) <= r) { sortie.vers_joueurs.push((j.id, VersJoueur::Soin(soin))) }
                        self.soigner(soin, sortie);
                    }
                    None if cible == self.moi.id => { suit = cible; self.soigner(soin, sortie) }
                    None => { suit = cible; sortie.vers_joueurs.push((cible, VersJoueur::Soin(soin))) }
                }
            }
            Genre::Buff => {
                suit = cible;
                let (quoi, duree) = (d.stat.unwrap_or(Quoi::Phys), (d.duree as i64).to_string());
                let mut e = Etat::new(quoi, d.bonus(c, rang), temps + d.duree);
                e.don = Some((s, String::new()));
                // Une arme imprégnée : puissance selon la maîtrise et le rang, comme les sorts.
                if quoi == Quoi::Impregnation { (e.valeur, e.de, e.element) = (d.bonus * savoir * p.puissance_du_rang(rang), self.moi.id, element) }
                if cible == self.moi.id {
                    self.moi.etats.poser(e);
                    self.dire(&m("jeu.pendant_s", &[&d.label, &d.desc, &duree]), "ok", temps);
                } else {
                    let nom = cx.foule.get(cible).map_or("", |j| &j.nom);
                    e.don = Some((s, self.perso.nom.clone()));
                    sortie.vers_joueurs.push((cible, VersJoueur::Bonus { etat: e, de: self.perso.nom.clone() }));
                    self.dire(&m("jeu.buff_donne", &[&d.label, nom, &d.desc, &duree]), "ok", temps);
                }
            }
            Genre::Passif => {}
        }
        sortie.effets.push(dessiner(c, &x, suit, false));
        Ok(())
    }

    /// Version 3D : chaque coup de la compétence porte au rythme du geste.
    fn suivre_le_geste(&mut self, cx: &Scene, d: &Competence, mut x: Depart, nom: &str, quand: &[f64]) {
        let temps = cx.temps;
        x.vol = self.vol(x.vers, Some((x.s, d)), cx);
        self.geste = liste![nom, if x.cible == self.moi.id { 0 } else { x.cible }, (x.vol * 100.0).round() / 100.0];
        let mut vises = vec![(x.cible, x.vers)];
        match d.genre { Genre::Elan => self.bondir(cx, x.vers), Genre::Multi => { vises = self.vises(cx, x.cible, x.vers, d); x.liens = liens(d, &vises) } _ => {} }
        let (debut, fin, vol) = (quand[0], quand[quand.len() - 1], x.vol);
        let coup = |cible, lent| Suite::Coup { cible, phys: x.phys, mag: x.mag, lent, element: x.element };
        self.moi.prevoir(temps, debut, 0.0, Suite::Depart(Box::new(x.clone())));
        match d.genre {
            Genre::Zone => self.moi.attente = self.moi.attente.max(debut + vol + 0.1),   // elle tombe là où était la cible au départ
            Genre::Debuff => {
                self.moi.prevoir(temps, debut, vol, coup(x.cible, 0.0));
                self.moi.prevoir(temps, debut, vol, Suite::Affaiblir(Box::new(x)));
            }
            _ => for (i, (cible, _)) in vises.into_iter().enumerate() {
                let en_plus = (i + 1).saturating_sub(quand.len());
                self.moi.prevoir(temps, quand[i.min(quand.len() - 1)] + 0.1 * en_plus as f64, vol, coup(cible, x.lent));
            },
        }
        self.moi.occupe = self.moi.occupe.max(temps + fin + 0.15);
        self.moi.attente = self.moi.attente.max(fin + 0.3);
    }

    /// Un coup de son geste arrive.
    pub fn suite(&mut self, cx: &Scene, p: Prevu, sortie: &mut Sortie) {
        self.moi.prog = p.prog || self.du_programme;
        let c = &cx.s.regles.c;
        match p.quoi {
            Suite::Coup { cible, phys, mag, lent, element } => self.frapper(cx, cible, phys, mag, lent, element, sortie),
            Suite::Depart(mut x) => {
                let genre = c.competences[x.s].genre;
                x.vers = if genre == Genre::Elan || x.cible == self.moi.id { self.moi.pos } else { cx.monstres.get(x.cible).map(|k| k.moi.pos).or_else(|| cx.foule.get(x.cible).map(|j| j.pos)).unwrap_or(x.vers) };
                sortie.effets.push(dessiner(c, &x, if genre == Genre::Debuff { x.cible } else { 0 }, true));
                if genre == Genre::Zone { self.moi.prevus.push(Prevu { part: p.part, arrive: p.part + x.vol, quoi: Suite::Zone(x), prog: p.prog }) }
            }
            Suite::Zone(x) => self.zone(cx, &x, sortie),
            Suite::Affaiblir(x) => self.affaiblir(cx, &x, sortie),
        }
    }

    fn zone(&mut self, cx: &Scene, x: &Depart, sortie: &mut Sortie) {
        let r = cx.s.regles.c.competences[x.s].rayon.unwrap_or(90.0);
        let touches: Vec<Id> = cx.monstres.autour(&cx.s.carte, x.vers).filter(|k| !k.moi.mort && k.moi.pos.loin(x.vers) <= r).map(|k| k.moi.id).collect();
        let adversaire = self.ennemi(cx, self.duel).filter(|p| p.loin(x.vers) <= r).map(|_| self.duel);
        for id in touches.into_iter().chain(adversaire) { self.frapper(cx, id, x.phys, x.mag, x.lent, x.element, sortie) }
    }

    fn affaiblir(&self, cx: &Scene, x: &Depart, sortie: &mut Sortie) {
        let (c, d) = (&cx.s.regles.c, &cx.s.regles.c.competences[x.s]);
        let (Some(quoi), true) = (d.stat, self.touchable(cx, x.cible)) else { return };
        let mut e = Etat::new(quoi, d.bonus * c.progression.effet_du_rang(x.rang), cx.temps + d.duree);
        e.de = self.moi.id;
        if cx.foule.get(x.cible).is_some() { sortie.vers_joueurs.push((x.cible, VersJoueur::Etat(e))) }
        else if let Some((j, _)) = cx.foule.transport(x.cible) { sortie.vers_joueurs.push((j.id, VersJoueur::EtatTransport(e))) }
        else { sortie.vers_monstres.push((x.cible, VersMonstre::Etat(e))) }
    }

    /// D'un bond, juste devant la cible.
    fn bondir(&mut self, cx: &Scene, vers: Point) {
        let (d, c) = (self.moi.pos.vers(vers), &cx.s.carte);
        let but = if d.long() > 0.0 { vers.plus(d, -28.0 / d.long()) } else { vers };
        let (x, y) = case_de(c, but);
        if c.passable(x, y, false) { self.moi.pos = but; self.a_sauver = true }
    }

    /// Qui reçoit chacun des coups : la magie passe d'un monstre à l'autre.
    fn vises(&self, cx: &Scene, cible: Id, vers: Point, d: &Competence) -> Vec<(Id, Point)> {
        let (n, mut l) = (d.coups.unwrap_or(2), vec![(cible, vers)]);
        if d.magique { l.extend(cx.monstres.autour(&cx.s.carte, vers).filter(|k| !k.moi.mort && k.moi.id != cible && k.moi.pos.loin(vers) < 160.0).take(n.saturating_sub(1)).map(|k| (k.moi.id, k.moi.pos))) }
        (0..n).map(|i| l[i % l.len()]).collect()
    }

    /// Le temps que met la flèche, la boule du bâton ou le sort pour arriver.
    pub fn vol(&self, vers: Point, s: Option<(usize, &Competence)>, cx: &Scene) -> f64 {
        let metres = (self.moi.pos.loin(vers) / (TUILE * 0.5)) as f64;
        let Some((s, d)) = s else { return match self.arme() { "arc" => metres / VOL_FLECHE, "baton" | "sceptre" => metres / VOL_BOULE, _ => 0.0 } };
        let sid = cx.s.regles.c.competences.get_index(s).map_or("", |(k, _)| k);
        if d.arbre == "archerie" { return if d.genre == Genre::Zone { VOL_PLUIE } else { metres / VOL_FLECHE } }
        if !d.magique || !matches!(d.genre, Genre::Attaque | Genre::Multi) || sid == "pic_pierre" { return 0.0 }
        if d.arbre != "foudre" || sid == "foudre_boule" { VOL_SORT } else { 0.0 }
    }
}

/// Les points qu'un sort à plusieurs coups relie.
fn liens(d: &Competence, vises: &[(Id, Point)]) -> Vec<Point> {
    let mut l: Vec<Point> = if d.magique { vises.iter().map(|(_, p)| *p).collect() } else { vec![] };
    l.dedup();
    l
}

/// L'effet visuel d'une compétence. « suit » : sur qui il reste accroché.
fn dessiner(c: &Catalogue, x: &Depart, suit: Id, cale: bool) -> Effet {
    let (sid, d) = c.competences.get_index(x.s).expect("compétence");
    let nom = if x.rang > 1 { format!("{} {}", d.label, x.rang) } else { d.label.clone() };
    let mut e = Effet::sort(d.fx.as_ref().unwrap_or(sid), nom, x.origine, x.vers, suit);
    e.cale = cale;
    if let Some(s) = &mut e.sort { (s.sid, s.liens) = (sid.clone(), x.liens.clone()) }
    e
}
