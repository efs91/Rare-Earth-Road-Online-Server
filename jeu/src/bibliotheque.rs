//! Les programmes gardés sous un nom : vingt par compte, communs à tous ses personnages et à tous les serveurs de jeu. C'est le serveur général qui les garde.
//! Un seul messager lui parle, une demande après l'autre : ce qu'on relit tient toujours compte de ce qu'on vient de garder.
use crate::{groupes::refus, monde::{Monde, Ordre}, objets::Refus};
use anyhow::Result;
use commun::{courrier::{Quoi, demander}, dico, langue::m, variant::V};
use indexmap::IndexMap;
use serde_json::{Value, json};
use std::{collections::HashMap, sync::mpsc as fil, time::Duration};
use tokio::{sync::mpsc, time::sleep};
use tracing::warn;

const PROGRAMMES_MAX: usize = 20;

/// Une demande pour ce compte ; « perso » : à qui répondre.
pub struct Lettre { pub compte: String, pub perso: String, pub quoi: Quoi }
/// Ce que le serveur général a répondu. None : il ne répond pas.
pub struct Reponse { pub lettre: Lettre, pub liste: Option<Vec<(String, Value)>> }

#[derive(Default)]
pub struct Bibliotheque { comptes: HashMap<String, IndexMap<String, Value>>, messager: Option<mpsc::UnboundedSender<Lettre>> }

/// Où est le serveur général, et comment lui prouver qui l'on est.
pub struct General { pub adresse: String, pub serveur: String, pub cle: String }

pub fn ouvrir(g: General, monde: fil::Sender<Ordre>) -> mpsc::UnboundedSender<Lettre> {
    let (envoi, mut recus) = mpsc::unbounded_channel::<Lettre>();
    tokio::spawn(async move {
        while let Some(lettre) = recus.recv().await {
            let mut liste = None;
            for essai in 0..3 {
                if essai > 0 { sleep(Duration::from_secs(1)).await }
                let r: Result<Vec<(String, Value)>> = demander(&g.adresse, &g.serveur, &g.cle, &lettre.compte, &lettre.quoi).await;
                match r { Ok(l) => { liste = Some(l); break } Err(e) => warn!("Programmes de {} : {e:#}", lettre.compte) }
            }
            if monde.send(Ordre::Programmes(Reponse { lettre, liste })).is_err() { break }
        }
    });
    envoi
}

impl Bibliotheque { pub fn nouvelle(messager: Option<mpsc::UnboundedSender<Lettre>>) -> Self { Self { comptes: HashMap::new(), messager } } }

impl Monde {
    /// Il entre : on demande ses programmes.
    pub(crate) fn demander_ses_programmes(&mut self, i: usize) {
        let (compte, perso) = (self.joueurs[i].perso.compte.clone(), self.joueurs[i].perso.id.clone());
        self.montrer_ses_programmes(&compte);
        self.ecrire_au_general(Lettre { compte, perso, quoi: Quoi::Lire });
    }
    /// Le dernier personnage de ce compte est parti.
    pub(crate) fn oublier_ses_programmes(&mut self, compte: &str) { if !self.joueurs.iter().any(|j| j.perso.compte == compte) { self.bibliotheque.comptes.remove(compte); } }

    fn ecrire_au_general(&mut self, lettre: Lettre) {
        match &self.bibliotheque.messager {
            Some(x) => if let Err(e) = x.send(lettre) { self.programmes_recus(Reponse { lettre: e.0, liste: None }) },
            None => self.programmes_recus(Reponse { lettre, liste: Some(vec![]) }),   // les essais, sans serveur général
        }
    }

    fn montrer_ses_programmes(&mut self, compte: &str) {
        let noms: Vec<String> = self.bibliotheque.comptes.get(compte).into_iter().flat_map(|l| l.keys().cloned()).collect();
        for j in self.joueurs.iter_mut().filter(|j| j.perso.compte == compte && j.programmes_gardes != noms) { (j.programmes_gardes, j.change) = (noms.clone(), true) }
    }

    pub(crate) fn programmes_recus(&mut self, r: Reponse) {
        let (Lettre { compte, perso, quoi }, temps) = (r.lettre, self.temps);
        let i = self.joueurs.iter().position(|j| j.perso.id == perso);
        if !self.joueurs.iter().any(|j| j.perso.compte == compte) { return }
        match (quoi, r.liste) {
            (Quoi::Lire, None) => {}
            (_, None) => if let Some(i) = i { self.joueurs[i].conclure(refus("jeu.sauvegarde_impossible_ici"), temps); },
            (Quoi::Lire, Some(l)) => { let t = self.bibliotheque.comptes.entry(compte.clone()).or_default(); if !l.is_empty() || self.bibliotheque.messager.is_some() { *t = l.into_iter().collect() } }
            (Quoi::Garder { nom, briques }, _) => {
                self.bibliotheque.comptes.entry(compte.clone()).or_default().insert(nom.clone(), briques);
                if let Some(i) = i { self.joueurs[i].dire(&m("jeu.programme_sauvegarde", &[&nom]), "ok", temps) }
            }
            (Quoi::Effacer { nom }, _) => {
                self.bibliotheque.comptes.entry(compte.clone()).or_default().shift_remove(&nom);
                if let Some(i) = i { self.joueurs[i].dire(&m("jeu.programme_supprime", &[&nom]), "info", temps) }
            }
        }
        self.montrer_ses_programmes(&compte);
    }

    /// Garder son programme, en reprendre un ou l'effacer.
    pub(crate) fn programmes_gardes(&mut self, i: usize, k: &str, nom: &str) -> Refus {
        let (s, temps) = (self.s.clone(), self.temps);
        let j = &mut self.joueurs[i];
        let (compte, perso, actif) = (j.perso.compte.clone(), j.perso.id.clone(), j.programme_actif().to_owned());
        let nom: String = nom.trim().chars().take(30).collect();
        // Le serveur général n'a pas encore répondu : on ne sait pas ce qu'il a.
        let Some(l) = self.bibliotheque.comptes.get(&compte) else {
            self.ecrire_au_general(Lettre { compte, perso, quoi: Quoi::Lire });
            return refus("jeu.sauvegarde_impossible_ici");
        };
        if nom.is_empty() { return refus("jeu.il_faut_donner_un_nom_au") }
        match k {
            "prog_save" => {
                if !l.contains_key(&nom) && l.len() >= PROGRAMMES_MAX { return Err(m("jeu.pas_plus_de_programmes", &[&PROGRAMMES_MAX.to_string()])) }
                let briques = j.perso.autres.get("programmes").and_then(|p| p.get(&actif)).cloned().unwrap_or(json!([]));
                self.ecrire_au_general(Lettre { compte, perso, quoi: Quoi::Garder { nom, briques } });
            }
            "prog_load" => {
                let Some(prog) = l.get(&nom).map(|p| s.regles.briques.nettoyer(p, &s.regles.textes)) else { return Err(m("jeu.je_n_ai_pas_de_programme", &[&nom])) };
                j.garder_ce_programme(prog.clone());
                j.nouveau_venu = j.atelier.ctx.is_some();   // il tournait : il repart avec celui-ci
                j.evenement(dico! { "k" => "prog_loaded", "prog" => V::from(&prog) }, temps);
                j.dire(&m("jeu.programme_charge", &[&nom]), "ok", temps);
            }
            _ => self.ecrire_au_general(Lettre { compte, perso, quoi: Quoi::Effacer { nom } }),
        }
        Ok(())
    }
}
