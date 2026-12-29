//! Le lien avec un joueur : une WebSocket. Chaque message est une liste [ordre, valeurs...], au format de Godot.
//! Premier octet : 0 = tel quel ; 1 = compressé (zstd), avec la taille d'origine sur 4 octets.
use crate::variant::V;
use anyhow::{Result, bail, ensure};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::{http::{HeaderMap, StatusCode}, response::{IntoResponse, Response}};
use bytes::Bytes;
use std::{collections::HashMap, env, sync::{Arc, Mutex}, time::{Duration, Instant}};
use tokio::time::timeout;
use tracing::warn;

/// Le plus gros message accepté d'un joueur : un grand programme de briques. Pour son compte, bien moins.
pub const MESSAGE_JEU: usize = 1 << 20;
pub const MESSAGE_COMPTE: usize = 16 << 10;
const COMPRESSER_DES: usize = 200;

fn reglage(ws: WebSocketUpgrade, max: usize) -> WebSocketUpgrade {
    ws.max_message_size(max).max_frame_size(max).max_write_buffer_size(16 << 20)
}

/// Qui peut se connecter, et combien à la fois. Réglages : CONNEXIONS_MAX, CONNEXIONS_PAR_ADRESSE et ORIGINES.
pub struct Entrees { max: usize, par_adresse: usize, sites: Vec<String>, ouvertes: Mutex<HashMap<String, usize>> }

/// Une connexion ouverte : sa place se libère quand elle finit.
pub struct Place { e: Arc<Entrees>, ip: String }

impl Entrees {
    pub fn ouvrir() -> Result<Arc<Self>> {
        let nombre = |nom: &str, defaut: usize| match env::var(nom) { Ok(v) if !v.trim().is_empty() => v.trim().parse().map_err(|_| anyhow::anyhow!("Réglage {nom} : un nombre")), _ => Ok(defaut) };
        let sites = env::var("ORIGINES").unwrap_or_default().split([',', ' ']).filter(|s| !s.is_empty()).map(|s| s.trim_end_matches('/').to_lowercase()).collect();
        Ok(Arc::new(Self { max: nombre("CONNEXIONS_MAX", 3000)?, par_adresse: nombre("CONNEXIONS_PAR_ADRESSE", 120)?, sites, ouvertes: Default::default() }))
    }

    /// Une page d'un autre site ne peut pas se servir du navigateur d'un joueur. Les jeux installés ne disent pas d'où ils viennent.
    fn site_permis(&self, h: &HeaderMap) -> bool {
        self.sites.is_empty() || h.get("origin").is_none_or(|o| o.to_str().is_ok_and(|o| self.sites.contains(&o.to_lowercase())))
    }

    /// Sans Apache devant, on ne sait pas qui est qui : seul le total compte. Une classe entière peut partager la même adresse.
    fn prendre(self: &Arc<Self>, ip: &str) -> Option<Place> {
        let mut o = self.ouvertes.lock().unwrap();
        let libre = o.values().sum::<usize>() < self.max && (ip == INCONNUE || o.get(ip).is_none_or(|n| *n < self.par_adresse));
        if !libre { return None }
        *o.entry(ip.into()).or_default() += 1;
        Some(Place { e: self.clone(), ip: ip.into() })
    }

    /// Ouvre la conversation, ou répond non tout de suite.
    pub fn accueillir<F: Future<Output = ()> + Send + 'static>(self: &Arc<Self>, h: &HeaderMap, ws: WebSocketUpgrade, max: usize, suite: impl FnOnce(WebSocket, String) -> F + Send + 'static) -> Response {
        if !self.site_permis(h) { return StatusCode::FORBIDDEN.into_response() }
        let ip = origine(h);
        let Some(place) = self.prendre(&ip) else {
            warn!("Trop de connexions : une de plus est refusée");
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        reglage(ws, max).on_upgrade(move |ws| async move { let _place = place; suite(ws, ip).await })
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut o = self.e.ouvertes.lock().unwrap();
        if let Some(n) = o.get_mut(&self.ip) { *n -= 1; if *n == 0 { o.remove(&self.ip); } }
    }
}

pub fn emballer(v: &V) -> Bytes {
    let brut = v.octets();
    if brut.len() >= COMPRESSER_DES
        && let Ok(petit) = zstd::bulk::compress(&brut, 1)
        && petit.len() + 5 < brut.len()
    {
        let mut m = Vec::with_capacity(petit.len() + 5);
        m.push(1);
        m.extend((brut.len() as u32).to_le_bytes());
        m.extend(petit);
        return m.into();
    }
    let mut m = Vec::with_capacity(brut.len() + 1);
    m.push(0);
    m.extend(brut);
    m.into()
}

/// message("s_auth", ["error".into(), ...])
pub fn message(ordre: &str, valeurs: impl IntoIterator<Item = V>) -> Bytes {
    emballer(&V::Liste(std::iter::once(V::from(ordre)).chain(valeurs).collect()))
}

/// Un ordre reçu d'un joueur. Les jeux n'envoient jamais de message compressé.
pub struct Ordre { pub nom: String, pub v: Vec<V> }

impl Ordre {
    pub fn lire(m: &[u8]) -> Result<Ordre> {
        ensure!(m.first() == Some(&0), "message illisible");
        let V::Liste(mut v) = V::lire(&m[1..])? else { bail!("message sans ordre") };
        ensure!(!v.is_empty(), "message vide");
        let V::Texte(nom) = v.remove(0) else { bail!("ordre sans nom") };
        Ok(Ordre { nom, v })
    }
    pub fn get(&self, i: usize) -> &V { self.v.get(i).unwrap_or(&V::Nul) }
    pub fn texte(&self, i: usize) -> &str { self.get(i).texte() }
}

/// Freine un joueur (ou un robot) qui envoie trop de messages.
pub struct Debit { reste: f32, par_seconde: f32, reserve: f32, vu: Instant }

impl Debit {
    pub fn new(par_seconde: f32, reserve: f32) -> Self { Self { reste: reserve, par_seconde, reserve, vu: Instant::now() } }
    pub fn passe(&mut self) -> bool {
        let ici = Instant::now();
        self.reste = (self.reste + (ici - self.vu).as_secs_f32() * self.par_seconde).min(self.reserve);
        self.vu = ici;
        if self.reste < 1.0 { return false }
        self.reste -= 1.0;
        true
    }
}

/// Le prochain message du joueur ; None quand il est parti. Muet trop longtemps malgré nos « ping » : parti aussi.
pub async fn suivant(ws: &mut WebSocket) -> Option<Bytes> {
    let mut appels = 0;
    loop {
        match timeout(Duration::from_secs(30), ws.recv()).await {
            Err(_) => {
                appels += 1;
                if appels > 2 || ws.send(Message::Ping(Bytes::new())).await.is_err() { return None }
            }
            Ok(Some(Ok(Message::Binary(m)))) => return Some(m),
            Ok(Some(Ok(Message::Close(_)))) | Ok(Some(Err(_))) | Ok(None) => return None,
            Ok(Some(Ok(_))) => appels = 0,
        }
    }
}

/// L'adresse du joueur, donnée par Apache (le dernier élément est le seul qu'il écrit lui-même).
fn origine(h: &HeaderMap) -> String {
    h.get("x-forwarded-for").and_then(|v| v.to_str().ok()).and_then(|v| v.rsplit(',').next()).unwrap_or(INCONNUE).trim().chars().take(64).collect()
}
const INCONNUE: &str = "local";

#[cfg(test)]
mod essais {
    use super::*;
    use crate::liste;

    #[test]
    fn messages() {
        let m = message("s_auth", ["error".into(), "non".into()]);
        assert_eq!(m[0], 0);
        let o = Ordre::lire(&m).unwrap();
        assert_eq!((o.nom.as_str(), o.texte(0), o.texte(1), o.texte(2)), ("s_auth", "error", "non", ""));
        let gros = message("x", [V::from("a".repeat(5000))]);
        assert_eq!(gros[0], 1);
        let n = u32::from_le_bytes(gros[1..5].try_into().unwrap()) as usize;
        assert_eq!(V::lire(&zstd::bulk::decompress(&gros[5..], n).unwrap()).unwrap(), liste!["x", "a".repeat(5000)]);
        for faux in [&b""[..], b"\x01", b"\x00", b"\x02abc"] { assert!(Ordre::lire(faux).is_err()) }
        assert!(Ordre::lire(&emballer(&liste![])).is_err());
    }

    #[test]
    fn places() {
        let e = Arc::new(Entrees { max: 3, par_adresse: 2, sites: vec!["https://rero.fr".into()], ouvertes: Default::default() });
        let (a, _b) = (e.prendre("1").unwrap(), e.prendre("1").unwrap());
        assert!(e.prendre("1").is_none(), "trop pour cette adresse");
        let _c = e.prendre("2").unwrap();
        assert!(e.prendre("3").is_none(), "trop en tout");
        drop(a);
        assert!(e.prendre("1").is_some(), "la place est rendue");
        let de = |site: &str| { let mut h = HeaderMap::new(); h.insert("origin", site.parse().unwrap()); h };
        assert!(e.site_permis(&HeaderMap::new()) && e.site_permis(&de("https://RERO.fr")) && !e.site_permis(&de("https://autre.fr")));
    }

    #[test]
    fn debit() {
        let mut d = Debit::new(0.001, 3.0);
        assert!(d.passe() && d.passe() && d.passe() && !d.passe());
    }
}
