//! Marcher jusqu'à un point (RpgWorld._walk), pour un joueur comme pour un monstre.
use crate::{chemin::{PRES, Point, TUILE, Trouve, precis, suivre}, combat::Combattant, monde::{Contexte, DT}};
use std::sync::{Arc, OnceLock};

/// Un grand détour, calculé à côté du monde.
type Calcul = Arc<OnceLock<Vec<Point>>>;

/// L'état d'une marche en cours.
#[derive(Default)]
pub struct Marche { chemin: Vec<Point>, detour: Vec<Point>, calcul: Option<Calcul>, dest: Option<Point>, recalcul: f64, rates: u8, meilleur: f32, meilleur_a: f64, vue_a: f64 }

pub enum Avance { Arrive, EnRoute, Abandon(&'static str) }

#[derive(Clone, Copy, PartialEq)]
pub enum Marcheur { Monstre, /** Ne se lasse jamais. */ Joueur, /** Abandonne après 4 s sans se rapprocher. */ JoueurPresse }

impl Marche {
    /// Nouvelle destination : tout oublier, sauf l'attente avant de chercher un autre chemin.
    pub fn oublier(&mut self) { *self = Marche { recalcul: self.recalcul, ..Default::default() } }
    /// S'arrêter ici, sans changer de but.
    pub fn pause(&mut self) { self.chemin.clear() }

    /// Un pas vers p.
    pub fn avancer(&mut self, cx: &Contexte, moi: &mut Combattant, vitesse: f64, p: Point, arrive: f32, qui: Marcheur) -> Avance {
        let (loin, monstre) = (moi.pos.loin(p), qui == Marcheur::Monstre);
        if loin <= arrive { self.chemin.clear(); return Avance::Arrive }
        if qui == Marcheur::JoueurPresse {
            if cx.temps - self.vue_a > 0.5 || self.vue_a == 0.0 { (self.meilleur, self.meilleur_a) = (f32::INFINITY, cx.temps) }
            self.vue_a = cx.temps;
            // Un détour peut l'éloigner longtemps : tant qu'il suit son chemin, il avance.
            if (!self.chemin.is_empty() || self.calcul.is_some()) && self.dest == Some(p) { self.meilleur_a = cx.temps }
            if loin < self.meilleur - TUILE * 0.5 { (self.meilleur, self.meilleur_a) = (loin, cx.temps) }
            else if cx.temps - self.meilleur_a > 4.0 { return Avance::Abandon("jeu.je_ne_peux_pas_aller_la_bas") }
        }
        let pret = cx.temps >= self.recalcul;
        // Au clavier, un joueur change de direction sans arrêt : tout près, il repart aussitôt. Seul un long calcul attend son tour.
        if !monstre && !pret && self.dest.is_none() && loin < PRES {
            let l = precis(&cx.s.carte, moi.pos, p, 600, false);
            if !l.is_empty() { (self.dest, self.chemin) = (Some(p), l); self.chemin.reverse() }
        }
        // Celui qu'on suit bouge tout le temps : un grand détour reste bon tant qu'il n'est pas allé trop loin.
        let ecart = if self.detour.is_empty() && self.calcul.is_none() { 0.0 } else { 10.0 * TUILE };
        let autre = self.dest.is_none_or(|d| d.loin(p) > ecart);
        if autre && pret { (self.dest, self.detour, self.calcul) = (Some(p), vec![], None); self.chemin.clear() }
        if self.chemin.is_empty() {
            if autre && !pret { return Avance::EnRoute }
            let c = &cx.s.carte;
            if let Some(calcul) = &self.calcul {
                let Some(d) = calcul.get() else { return Avance::EnRoute };
                (self.detour, self.calcul) = (d.clone(), None);
                self.chemin = suivre(c, moi.pos, &mut self.detour);
            }
            else if !self.detour.is_empty() { self.chemin = suivre(c, moi.pos, &mut self.detour) }
            else {
                if !pret { return Avance::EnRoute }
                self.recalcul = cx.temps + 0.5;
                self.chemin = match cx.s.chemins.trouver(c, moi.pos, p, monstre) {
                    Trouve::Morceau(l) => l,
                    Trouve::Contourner(a) => {
                        let (s, de, calcul) = (cx.s.clone(), moi.pos, Calcul::default());
                        self.calcul = Some(calcul.clone());
                        cx.detours.spawn(move || { let _ = calcul.set(s.chemins.contourner(&s.carte, de, a)); });
                        return Avance::EnRoute;
                    }
                };
            }
            self.chemin.reverse();   // le prochain point est à la fin
            if self.chemin.is_empty() {
                if loin < TUILE * 1.5 { return Avance::Arrive }
                self.rates = self.rates.saturating_add(1);
                return if self.rates > 4 && !monstre { Avance::Abandon("jeu.je_ne_peux_pas_aller_la_bas_2") } else { Avance::EnRoute };
            }
        }
        let Some(&but) = self.chemin.last() else { return Avance::EnRoute };
        let (delta, pas) = (moi.pos.vers(but), (vitesse * DT) as f32);
        let d = delta.long();
        moi.regarder(but);
        if d <= pas { moi.pos = but; self.chemin.pop(); } else { moi.pos = moi.pos.plus(delta, pas / d) }
        if d > 0.001 { moi.bouge_a = cx.temps }
        if moi.pos.loin(p) <= arrive { Avance::Arrive } else { Avance::EnRoute }
    }
}
