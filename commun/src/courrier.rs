//! Ce qu'un serveur de jeu demande au serveur général : les programmes gardés d'un compte.
//! La demande est signée avec la clé du serveur de jeu, comme un ticket ; elle ne sert qu'une minute.
use crate::{service, ticket::{maintenant, ouvrir, sceller}};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const DUREE: u64 = 60;
const SORTE: &str = "P1";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Quoi { Lire, Garder { nom: String, briques: Value }, Effacer { nom: String } }

#[derive(Serialize, Deserialize)]
pub struct Demande { pub serveur: String, pub compte: String, pub quoi: Quoi, fin: u64 }

impl Demande {
    /// Le nom du serveur qui dit l'envoyer : il faut ensuite la relire avec sa clé.
    pub fn lire(billet: &str, cle_de: impl Fn(&str) -> Option<String>) -> Result<Self> {
        let (serveur, billet) = billet.split_once(' ').context("demande mal formée")?;
        let d: Self = ouvrir(SORTE, billet, &cle_de(serveur).context("serveur inconnu")?)?;
        ensure!(d.serveur == serveur && d.fin >= maintenant(), "demande trop vieille");
        Ok(d)
    }
}

/// Pose la question au serveur général. Il répond par la liste des programmes ; vide s'il a seulement gardé ou effacé.
pub async fn demander(adresse: &str, serveur: &str, cle: &str, compte: &str, quoi: &Quoi) -> Result<Vec<(String, Value)>> {
    let d = Demande { serveur: serveur.into(), compte: compte.into(), quoi: quoi.clone(), fin: maintenant() + DUREE };
    let r = service::poser(adresse, "/programmes", &format!("{serveur} {}", sceller(SORTE, &d, cle))).await?;
    serde_json::from_str(&r).context("réponse illisible")
}

#[cfg(test)]
mod essais {
    use super::*;
    const CLE: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn seul_le_bon_serveur_peut_demander() {
        let faire = |serveur: &str, cle: &str, fin: u64| format!("{serveur} {}", sceller(SORTE, &Demande { serveur: serveur.into(), compte: "u1".into(), quoi: Quoi::Effacer { nom: "été".into() }, fin }, cle));
        let cle_de = |s: &str| (s == "jeu1").then(|| CLE.to_owned());
        assert_eq!(Demande::lire(&faire("jeu1", CLE, maintenant() + 9), cle_de).unwrap().quoi, Quoi::Effacer { nom: "été".into() });
        assert!(Demande::lire(&faire("jeu1", CLE, maintenant() - 9), cle_de).is_err(), "trop vieille");
        assert!(Demande::lire(&faire("jeu1", &CLE.replace('0', "1"), maintenant() + 9), cle_de).is_err(), "autre clé");
        assert!(Demande::lire(&faire("jeu2", CLE, maintenant() + 9), cle_de).is_err(), "autre serveur");
        assert!(Demande::lire(&faire("jeu1", CLE, maintenant() + 9).replace("jeu1 P1", "jeu1 T1"), cle_de).is_err(), "autre sorte de billet");
        assert!(Demande::lire("", cle_de).is_err());
    }
}
