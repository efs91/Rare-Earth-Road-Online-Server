//! Mots de passe et jetons : rien de ce qui est gardé ne permet de se connecter.
use anyhow::{Result, anyhow};
use argon2::{Argon2, password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash}};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

/// Un calcul prend 19 Mo et une fraction de seconde de processeur : pas plus de quelques-uns à la fois.
static CALCULS: Semaphore = Semaphore::const_new(4);
const TOURS_ANCIEN: usize = 5000;

pub fn empreinte(jeton: &str) -> Vec<u8> { Sha256::digest(jeton.as_bytes()).to_vec() }

pub async fn chiffrer(mdp: &str) -> Result<String> {
    let mdp = mdp.to_owned();
    calculer(move || Ok(Argon2::default().hash_password(mdp.as_bytes()).map_err(|e| anyhow!("mot de passe : {e}"))?.to_string())).await
}

pub async fn verifier(mdp: &str, garde: &str) -> Result<bool> {
    let (mdp, garde) = (mdp.to_owned(), garde.to_owned());
    calculer(move || Ok(match garde.strip_prefix("ancien$").and_then(|r| r.split_once('$')) {
        Some((sel, attendu)) => ancien(&mdp, sel) == attendu,
        None => PasswordHash::new(&garde).is_ok_and(|g| Argon2::default().verify_password(mdp.as_bytes(), &g).is_ok()),
    })).await
}

/// Le calcul de l'ancien serveur (accounts.gd, hash_password), pour les comptes importés.
fn ancien(mdp: &str, sel: &str) -> String {
    let mut h = [sel, mdp].concat().into_bytes();
    for _ in 0..TOURS_ANCIEN {
        h = Sha256::new().chain_update(&h).chain_update(sel).finalize().to_vec();
    }
    h.iter().map(|o| format!("{o:02x}")).collect()
}

async fn calculer<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    let _place = CALCULS.acquire().await?;
    tokio::task::spawn_blocking(f).await?
}

#[cfg(test)]
mod essais {
    use super::*;

    #[tokio::test]
    async fn mots_de_passe() {
        let g = chiffrer("secret é").await.unwrap();
        assert!(g.starts_with("$argon2id$"));
        assert!(verifier("secret é", &g).await.unwrap() && !verifier("secret e", &g).await.unwrap());
        assert!(!verifier("x", "n'importe quoi").await.unwrap());
        // Le même calcul, refait à part en Python.
        let a = "ancien$0a1b2c$1f8d6ad68368178098da9a92fc84ec610838ced2cae61682ee0687d2347e6ffa";
        assert!(verifier("Motdepasse é", a).await.unwrap() && !verifier("autre", a).await.unwrap());
    }
}
