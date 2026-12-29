//! Les valeurs de Godot, dans son format binaire (var_to_bytes / bytes_to_var) : les jeux les lisent sans rien convertir.
use anyhow::{Result, bail, ensure};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Nul,
    Bool(bool),
    Ent(i64),
    Reel(f64),
    Texte(String),
    Vec2(f32, f32),
    Dico(Vec<(V, V)>),
    Liste(Vec<V>),
    Octets(Vec<u8>),
    Ents(Vec<i32>),
    Points(Vec<(f32, f32)>),
}

// Numéros de Variant::Type dans Godot 4.
const NUL: u32 = 0;
const BOOL: u32 = 1;
const ENT: u32 = 2;
const REEL: u32 = 3;
const TEXTE: u32 = 4;
const VEC2: u32 = 5;
const NOM: u32 = 21;
const DICO: u32 = 27;
const LISTE: u32 = 28;
const OCTETS: u32 = 29;
const ENTS: u32 = 30;
const POINTS: u32 = 35;
const SUR_64: u32 = 1 << 16;
const PROFONDEUR: usize = 32;

impl V {
    pub fn ecrire(&self, s: &mut Vec<u8>) {
        let u = |s: &mut Vec<u8>, n: u32| s.extend(n.to_le_bytes());
        match self {
            V::Nul => u(s, NUL),
            V::Bool(b) => { u(s, BOOL); u(s, *b as u32) }
            V::Ent(n) => match i32::try_from(*n) {
                Ok(n) => { u(s, ENT); s.extend(n.to_le_bytes()) }
                Err(_) => { u(s, ENT | SUR_64); s.extend(n.to_le_bytes()) }
            },
            V::Reel(x) => {
                if (*x as f32) as f64 == *x { u(s, REEL); s.extend((*x as f32).to_le_bytes()) }
                else { u(s, REEL | SUR_64); s.extend(x.to_le_bytes()) }
            }
            V::Texte(t) => { u(s, TEXTE); avec_taille(s, t.as_bytes()) }
            V::Vec2(x, y) => { u(s, VEC2); s.extend(x.to_le_bytes()); s.extend(y.to_le_bytes()) }
            V::Dico(d) => { u(s, DICO); u(s, d.len() as u32); for (k, v) in d { k.ecrire(s); v.ecrire(s) } }
            V::Liste(l) => { u(s, LISTE); u(s, l.len() as u32); for v in l { v.ecrire(s) } }
            V::Octets(o) => { u(s, OCTETS); avec_taille(s, o) }
            V::Ents(l) => { u(s, ENTS); u(s, l.len() as u32); for n in l { s.extend(n.to_le_bytes()) } }
            V::Points(l) => { u(s, POINTS); u(s, l.len() as u32); for (x, y) in l { s.extend(x.to_le_bytes()); s.extend(y.to_le_bytes()) } }
        }
    }

    pub fn octets(&self) -> Vec<u8> {
        let mut s = Vec::with_capacity(64);
        self.ecrire(&mut s);
        s
    }

    /// Lit un message venu d'un joueur : jamais de confiance dans les tailles annoncées.
    pub fn lire(octets: &[u8]) -> Result<V> {
        let mut l = Lecteur { o: octets };
        let v = l.valeur(0)?;
        ensure!(l.o.is_empty(), "octets en trop");
        Ok(v)
    }

    pub fn get(&self, cle: &str) -> &V {
        if let V::Dico(d) = self {
            for (k, v) in d {
                if matches!(k, V::Texte(t) if t == cle) { return v }
            }
        }
        &V::Nul
    }
    pub fn texte(&self) -> &str { if let V::Texte(t) = self { t } else { "" } }
    pub fn liste(&self) -> &[V] { if let V::Liste(l) = self { l } else { &[] } }
    pub fn reel(&self) -> Option<f64> {
        match self { V::Ent(n) => Some(*n as f64), V::Reel(x) if x.is_finite() => Some(*x), _ => None }
    }
    pub fn ent(&self) -> Option<i64> { self.reel().map(|x| x as i64) }
    pub fn vrai(&self, defaut: bool) -> bool { match self { V::Bool(b) => *b, V::Ent(n) => *n != 0, _ => defaut } }

    /// Pour ranger dans la base ce qu'un joueur a envoyé.
    pub fn json(&self) -> Value {
        match self {
            V::Nul => Value::Null,
            V::Bool(b) => (*b).into(),
            V::Ent(n) => (*n).into(),
            V::Reel(x) => (*x).into(),
            V::Texte(t) => t.clone().into(),
            V::Vec2(x, y) => vec![*x as f64, *y as f64].into(),
            V::Dico(d) => Value::Object(d.iter().map(|(k, v)| (if let V::Texte(t) = k { t.clone() } else { k.json().to_string() }, v.json())).collect()),
            V::Liste(l) => Value::Array(l.iter().map(V::json).collect()),
            V::Octets(o) => o.clone().into(),
            V::Ents(l) => l.clone().into(),
            V::Points(l) => l.iter().map(|(x, y)| Value::from(vec![*x as f64, *y as f64])).collect(),
        }
    }
}

fn avec_taille(s: &mut Vec<u8>, o: &[u8]) {
    s.extend((o.len() as u32).to_le_bytes());
    s.extend(o);
    s.resize(s.len() + o.len().next_multiple_of(4) - o.len(), 0);
}

struct Lecteur<'a> { o: &'a [u8] }

impl<'a> Lecteur<'a> {
    fn prendre(&mut self, n: usize) -> Result<&'a [u8]> {
        ensure!(n <= self.o.len(), "message coupé");
        let (a, b) = self.o.split_at(n);
        self.o = b;
        Ok(a)
    }
    fn u32(&mut self) -> Result<u32> { Ok(u32::from_le_bytes(self.prendre(4)?.try_into()?)) }
    fn i64(&mut self) -> Result<i64> { Ok(i64::from_le_bytes(self.prendre(8)?.try_into()?)) }
    fn bloc(&mut self) -> Result<&'a [u8]> {
        let n = self.u32()? as usize;
        let o = self.prendre(n)?;
        self.prendre(n.next_multiple_of(4) - n)?;
        Ok(o)
    }
    /// Un nombre d'éléments : chacun prend au moins « taille » octets, sinon l'annonce est fausse.
    fn nombre(&mut self, taille: usize) -> Result<usize> {
        let n = (self.u32()? & 0x7FFF_FFFF) as usize;
        ensure!(n.saturating_mul(taille) <= self.o.len(), "taille annoncée fausse");
        Ok(n)
    }
    fn valeur(&mut self, prof: usize) -> Result<V> {
        ensure!(prof < PROFONDEUR, "trop profond");
        let tete = self.u32()?;
        Ok(match (tete & 0xFF, tete >> 16) {
            (NUL, 0) => V::Nul,
            (BOOL, 0) => V::Bool(self.u32()? != 0),
            (ENT, 0) => V::Ent(self.u32()? as i32 as i64),
            (ENT, 1) => V::Ent(self.i64()?),
            (REEL, 0) => V::Reel(f32::from_bits(self.u32()?) as f64),
            (REEL, 1) => V::Reel(f64::from_bits(self.i64()? as u64)),
            (TEXTE | NOM, 0) => V::Texte(std::str::from_utf8(self.bloc()?)?.to_owned()),
            (VEC2, 0) => V::Vec2(f32::from_bits(self.u32()?), f32::from_bits(self.u32()?)),
            (DICO, 0) => {
                let n = self.nombre(8)?;
                V::Dico((0..n).map(|_| Ok((self.valeur(prof + 1)?, self.valeur(prof + 1)?))).collect::<Result<_>>()?)
            }
            (LISTE, 0) => {
                let n = self.nombre(4)?;
                V::Liste((0..n).map(|_| self.valeur(prof + 1)).collect::<Result<_>>()?)
            }
            (OCTETS, 0) => V::Octets(self.bloc()?.to_vec()),
            (ENTS, 0) => {
                let n = self.nombre(4)?;
                V::Ents(self.prendre(n * 4)?.as_chunks::<4>().0.iter().map(|c| i32::from_le_bytes(*c)).collect())
            }
            (POINTS, 0) => {
                let n = self.nombre(8)?;
                V::Points((0..n).map(|_| Ok((f32::from_bits(self.u32()?), f32::from_bits(self.u32()?)))).collect::<Result<_>>()?)
            }
            (t, d) => bail!("type {t} (détail {d}) refusé"),
        })
    }
}

impl From<bool> for V { fn from(x: bool) -> V { V::Bool(x) } }
impl From<i32> for V { fn from(x: i32) -> V { V::Ent(x as i64) } }
impl From<i64> for V { fn from(x: i64) -> V { V::Ent(x) } }
impl From<u32> for V { fn from(x: u32) -> V { V::Ent(x as i64) } }
impl From<usize> for V { fn from(x: usize) -> V { V::Ent(x as i64) } }
impl From<f64> for V { fn from(x: f64) -> V { V::Reel(x) } }
impl From<&str> for V { fn from(x: &str) -> V { V::Texte(x.to_owned()) } }
impl From<String> for V { fn from(x: String) -> V { V::Texte(x) } }
impl From<&String> for V { fn from(x: &String) -> V { V::Texte(x.clone()) } }
impl From<Vec<V>> for V { fn from(x: Vec<V>) -> V { V::Liste(x) } }
impl From<&Value> for V {
    fn from(j: &Value) -> V {
        match j {
            Value::Null => V::Nul,
            Value::Bool(b) => V::Bool(*b),
            Value::Number(n) => n.as_i64().map(V::Ent).unwrap_or_else(|| V::Reel(n.as_f64().unwrap_or(0.0))),
            Value::String(t) => V::Texte(t.clone()),
            Value::Array(l) => V::Liste(l.iter().map(V::from).collect()),
            Value::Object(d) => V::Dico(d.iter().map(|(k, v)| (V::from(k), V::from(v))).collect()),
        }
    }
}

/// dico! { "cle" => valeur, ... }
#[macro_export]
macro_rules! dico { ($($k:expr => $v:expr),* $(,)?) => { $crate::variant::V::Dico(vec![$(($crate::variant::V::from($k), $crate::variant::V::from($v))),*]) } }
/// liste![a, b, c] : une liste de valeurs de types différents
#[macro_export]
macro_rules! liste { ($($v:expr),* $(,)?) => { $crate::variant::V::Liste(vec![$($crate::variant::V::from($v)),*]) } }

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn aller_retour() {
        let v = dico! { "é" => 5, "x" => 0.1, "r" => 0.5, "g" => 1i64 << 40, "l" => liste![true, V::Nul, "abc", V::Vec2(1.5, -2.0)],
            "o" => V::Octets(vec![1, 2, 3]), "e" => V::Ents(vec![-1, 7]), "p" => V::Points(vec![(1.0, 2.5)]), "v" => V::Dico(vec![]) };
        assert_eq!(V::lire(&v.octets()).unwrap(), v);
    }

    /// N'importe quels octets : une erreur, jamais une panne ni une mémoire énorme.
    #[test]
    fn messages_trafiques() {
        let bon = dico! { "k" => "move", "x" => 1.5, "l" => liste![1, 2, liste![3]] }.octets();
        for i in 0..bon.len() {
            assert!(V::lire(&bon[..i]).is_err());
            for m in [0x00, 0x7F, 0xFF, 28, 27] {
                let mut faux = bon.clone();
                faux[i] = m;
                let _ = V::lire(&faux);
            }
        }
        let mut geant = LISTE.to_le_bytes().to_vec();
        geant.extend(0x7FFF_FFFFu32.to_le_bytes());
        assert!(V::lire(&geant).is_err());
        let profond: Vec<u8> = (0..1000).flat_map(|_| [LISTE.to_le_bytes(), 1u32.to_le_bytes()].concat()).collect();
        assert!(V::lire(&profond).is_err());
    }
}
