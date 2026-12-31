//! Le ticket d'entrée : le serveur général dit à un serveur de jeu « c'est bien ce joueur », pour une minute et une seule fois.
//! Chaque serveur de jeu a sa propre clé, connue de lui et du serveur général seulement.
//! Forme : T1.<données en base64>.<signature HMAC-SHA256 en hexadécimal>. Le serveur actuel la relit aussi (scripts/net/ticket.gd).
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::Sha256;
use std::{collections::HashMap, time::{SystemTime, UNIX_EPOCH}};

const DUREE: u64 = 60;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ticket {
    pub serveur: String,
    pub compte: String,
    pub nom: String,
    pub identifiant: String,
    pub admin: bool,
    pub langue: String,
    pub jeu: String,
    /// Pour l'ancien serveur seulement : le professeur voit l'e-mail de ses élèves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    pub fin: u64,
    pub numero: String,
}

/// L'autre sens : le serveur des groupes dit « ce professeur peut créer un élève » (élève vide), ou « celui-là est bien son élève ».
/// Forme : P1.<données>.<signature>, avec la clé de ce serveur (Robot Combat, scripts/net/ticket.gd).
#[derive(Serialize, Deserialize)]
pub struct Permis {
    pub professeur: String,
    pub eleve: String,
    pub fin: u64,
}

pub fn maintenant() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Des caractères au hasard, impossibles à deviner.
pub fn hasard(octets: usize) -> String {
    (0..octets).map(|_| format!("{:02x}", rand::random::<u8>())).collect()
}

fn signature(cle: &str, texte: &str) -> Hmac<Sha256> {
    let mut h = Hmac::<Sha256>::new_from_slice(cle.as_bytes()).expect("clé");
    h.update(texte.as_bytes());
    h
}

/// « sorte.données.signature » : personne ne peut le changer sans la clé, ni le faire passer pour une autre sorte de billet.
pub fn sceller(sorte: &str, v: &impl Serialize, cle: &str) -> String {
    let texte = format!("{sorte}.{}", STANDARD.encode(serde_json::to_vec(v).expect("billet")));
    let s: String = signature(cle, &texte).finalize().into_bytes().iter().map(|o| format!("{o:02x}")).collect();
    format!("{texte}.{s}")
}
pub fn ouvrir<T: DeserializeOwned>(sorte: &str, billet: &str, cle: &str) -> Result<T> {
    let (texte, sig) = billet.rsplit_once('.').context("billet mal formé")?;
    let sig: Vec<u8> = (0..sig.len() / 2).map(|i| sig.get(i * 2..i * 2 + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect::<Option<_>>().context("signature illisible")?;
    signature(cle, texte).verify_slice(&sig).ok().context("signature fausse")?;
    let donnees = texte.strip_prefix(sorte).and_then(|t| t.strip_prefix('.')).context("autre sorte de billet")?;
    Ok(serde_json::from_slice(&STANDARD.decode(donnees)?)?)
}

impl Permis {
    pub fn lire(billet: &str, cle: &str) -> Result<Permis> {
        ensure!(billet.len() < 2000, "permis trop long");
        let p: Permis = ouvrir("P1", billet, cle)?;
        ensure!(p.fin >= maintenant(), "permis trop vieux");
        Ok(p)
    }
}

impl Ticket {
    pub fn signer(mut self, cle: &str) -> String {
        self.fin = maintenant() + DUREE;
        self.numero = hasard(12);
        sceller("T1", &self, cle)
    }
}

/// Vérifie les tickets présentés à un serveur et retient ceux qui ont déjà servi.
pub struct Guichet { serveur: String, cle: String, servis: HashMap<String, u64> }

impl Guichet {
    pub fn new(serveur: &str, cle: &str) -> Result<Self> {
        ensure!(cle.len() >= 32, "La clé du serveur {serveur} est trop courte");
        Ok(Self { serveur: serveur.into(), cle: cle.into(), servis: HashMap::new() })
    }

    pub fn accepter(&mut self, billet: &str) -> Result<Ticket> {
        ensure!(billet.len() < 2000, "ticket trop long");
        let t: Ticket = ouvrir("T1", billet, &self.cle)?;
        let ici = maintenant();
        ensure!(t.serveur == self.serveur, "ticket d'un autre serveur");
        ensure!(t.fin >= ici, "ticket trop vieux");
        self.servis.retain(|_, fin| *fin >= ici);
        ensure!(self.servis.insert(t.numero.clone(), t.fin).is_none(), "ticket déjà utilisé");
        Ok(t)
    }
}

#[cfg(test)]
mod essais {
    use super::*;
    const CLE: &str = "0123456789abcdef0123456789abcdef";

    fn ticket() -> Ticket {
        Ticket { serveur: "jeu1".into(), compte: "u12".into(), nom: "Léa".into(), identifiant: "lea".into(), admin: false,
            langue: "fr".into(), jeu: "rero".into(), email: None, fin: 0, numero: String::new() }
    }

    #[test]
    fn un_permis_ne_vaut_que_pour_sa_cle_et_une_minute() {
        let p = |fin| sceller("P1", &Permis { professeur: "u3".into(), eleve: "u12".into(), fin }, CLE);
        let bon = Permis::lire(&p(maintenant() + 60), CLE).unwrap();
        assert_eq!((bon.professeur.as_str(), bon.eleve.as_str()), ("u3", "u12"));
        assert!(Permis::lire(&p(maintenant() - 1), CLE).is_err(), "trop vieux");
        assert!(Permis::lire(&p(maintenant() + 60), "fedcba9876543210fedcba9876543210").is_err(), "autre clé");
        assert!(Permis::lire(&ticket().signer(CLE), CLE).is_err(), "un ticket n'est pas un permis");
    }

    #[test]
    fn un_ticket_sert_une_fois_au_bon_endroit() {
        let mut g = Guichet::new("jeu1", CLE).unwrap();
        let b = ticket().signer(CLE);
        assert_eq!(g.accepter(&b).unwrap().nom, "Léa");
        assert!(g.accepter(&b).is_err(), "déjà utilisé");
        assert!(Guichet::new("jeu2", CLE).unwrap().accepter(&ticket().signer(CLE)).is_err(), "autre serveur");
        assert!(g.accepter(&ticket().signer("fedcba9876543210fedcba9876543210")).is_err(), "autre clé");
        for faux in ["", ".", "T1..", "T1.abc.zz", "T1.é.éé"] { assert!(g.accepter(faux).is_err()) }
        let b = ticket().signer(CLE);
        let mut autre = b.clone().into_bytes();
        autre[10] ^= 1;
        assert!(g.accepter(&String::from_utf8_lossy(&autre)).is_err(), "données changées");
        assert!(Guichet::new("jeu1", "court").is_err());
    }
}
