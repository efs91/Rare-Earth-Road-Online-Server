//! Les textes : le serveur envoie un code et ses valeurs (« ⟦jeu.niveau_atteint⟊12⟧ »), le jeu écrit la phrase (langue.gd).
//! Le serveur n'écrit une phrase lui-même que dans les e-mails.
use anyhow::{Context, Result};
use std::{borrow::Cow, collections::BTreeMap, fs, iter::Peekable, path::Path, str::Chars};

pub const LANGUES: [&str; 2] = ["fr", "en"];

pub fn m(code: &str, valeurs: &[&str]) -> String {
    let mut s = format!("⟦{code}");
    for v in valeurs { s.push('⟊'); s.push_str(v) }
    s.push('⟧');
    s
}

const O: char = '⟦';
const S: char = '⟊';
const F: char = '⟧';

/// Un nombre écrit par un joueur, comme Godot le lit (is_valid_float) : « 12 », « -3.5 », « .5 », « 1e3 ».
pub fn nombre(t: &str) -> Option<f64> {
    let corps = t.strip_prefix(['+', '-']).unwrap_or(t);
    let (m, e) = corps.split_once(['e', 'E']).unwrap_or((corps, ""));
    let e = e.strip_prefix(['+', '-']).unwrap_or(e);
    let chiffres = |t: &str| t.bytes().all(|c| c.is_ascii_digit());
    if !m.bytes().any(|c| c.is_ascii_digit()) || m.matches('.').count() > 1 || !chiffres(&m.replacen('.', "", 1)) || !chiffres(e) { return None }
    t.trim_end_matches(['+', '-']).trim_end_matches(['e', 'E']).parse().ok()
}

/// {0} : la valeur telle quelle ; {0:d}, {0:.1f}, {0:02d} : un nombre mis en forme ; {0:v} : une virgule ; {0:p} : en minuscules ; {n} : la valeur « n=... ».
fn remplir(phrase: &str, valeurs: &[String]) -> String {
    let (mut s, mut reste) = (String::new(), phrase);
    while let Some(i) = reste.find('{') {
        s += &reste[..i];
        reste = &reste[i..];
        let trouve = reste.find('}').map(|j| (&reste[1..j], j + 1));
        let Some((nom, forme, fin)) = trouve.map(|(d, fin)| { let (n, f) = d.split_once(':').unwrap_or((d, "")); (n, f, fin) }).filter(|(n, ..)| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_')) else { s.push('{'); reste = &reste[1..]; continue };
        let v = match nom.parse::<usize>() {
            Ok(i) => valeurs.get(i).map_or("", String::as_str),
            Err(_) => valeurs.iter().rev().find_map(|v| v.strip_prefix(nom)?.strip_prefix('=')).unwrap_or(&reste[..fin]),
        };
        match (forme, nombre(v)) {
            ("v", _) => s += &v.replace('.', ","),
            ("p", _) => s += &v.to_lowercase(),
            ("d", Some(x)) => s += &(x as i64).to_string(),
            ("02d", Some(x)) => s += &format!("{:02}", x as i64),
            (".1f", Some(x)) => s += &format!("{x:.1}"),
            (".2f", Some(x)) => s += &format!("{x:.2}"),
            _ => s += v,
        }
        reste = &reste[fin..];
    }
    s + reste
}

/// Ce qu'un joueur a écrit ne peut pas contenir de code.
pub fn brut(t: &str) -> String { t.replace(['⟦', '⟊', '⟧'], "") }

#[derive(Clone)]
pub struct Textes(BTreeMap<String, BTreeMap<String, String>>);

impl Textes {
    pub fn charger(dossier: &Path) -> Result<Self> {
        let mut d = BTreeMap::new();
        for lg in LANGUES {
            let t = fs::read(dossier.join(format!("{lg}.json"))).with_context(|| format!("{lg}.json introuvable"))?;
            d.insert(lg.to_owned(), serde_json::from_slice(&t).with_context(|| format!("{lg}.json illisible"))?);
        }
        Ok(Self(d))
    }

    /// Une phrase simple, avec {0}, {1}... remplacés.
    pub fn phrase(&self, lg: &str, code: &str, valeurs: &[&str]) -> String {
        let trouve = self.0.get(lg).and_then(|d| d.get(code)).or_else(|| self.0["fr"].get(code));
        let mut p = trouve.map_or(code, String::as_str).to_owned();
        for (i, v) in valeurs.iter().enumerate() { p = p.replace(&format!("{{{i}}}"), v) }
        p
    }

    /// La phrase que lit le joueur : les codes deviennent des mots de sa langue (Langue.lire). Les briques comparent des phrases, pas des codes.
    pub fn lire<'a>(&self, t: &'a str, lg: &str) -> Cow<'a, str> {
        if !t.contains(O) { return t.into() }
        let phrase = self.suite(&mut t.chars().peekable(), if lg.is_empty() { "fr" } else { lg }, false);
        if lg == "fr" || lg.is_empty() { return phrase.into() }
        // Pas d'espace devant « : » et « % » ailleurs qu'en français.
        let l: Vec<char> = phrase.chars().collect();
        let trop = |i: usize| l[i] == ' ' && i > 0 && (l[i - 1].is_ascii_digit() && l.get(i + 1) == Some(&'%') || !l[i - 1].is_whitespace() && l.get(i + 1) == Some(&':') && l.get(i + 2) == Some(&' '));
        (0..l.len()).filter(|i| !trop(*i)).map(|i| l[i]).collect::<String>().into()
    }

    fn suite(&self, l: &mut Peekable<Chars>, lg: &str, dans: bool) -> String {
        let mut s = String::new();
        while let Some(c) = l.peek().copied() {
            if dans && (c == S || c == F) { break }
            l.next();
            if c == O { s += &self.code(l, lg) } else { s.push(c) }
        }
        s
    }

    fn code(&self, l: &mut Peekable<Chars>, lg: &str) -> String {
        let mut parts = vec![self.suite(l, lg, true)];
        while l.peek() == Some(&S) { l.next(); parts.push(self.suite(l, lg, true)) }
        l.next();   // la fin du code
        if parts[0] == "-" { return parts.get(1).map_or(String::new(), |p| p.to_lowercase()) }
        let phrase = self.0.get(lg).and_then(|d| d.get(&parts[0])).or_else(|| self.0["fr"].get(&parts[0])).unwrap_or(&parts[0]);
        if parts.len() == 1 { phrase.clone() } else { remplir(phrase, &parts[1..]) }
    }

    /// Rien n'est contenu nulle part (comme dans Godot).
    pub fn contient(&self, t: &str, bout: &str) -> bool { self.dans_une_langue(t, bout, |a, b| !b.is_empty() && a.contains(b)) }
    pub fn pareil(&self, a: &str, b: &str) -> bool { self.dans_une_langue(a, b, |a, b| a == b) }
    fn dans_une_langue(&self, a: &str, b: &str, f: impl Fn(&str, &str) -> bool) -> bool {
        if !a.contains(O) && !b.contains(O) { return f(&a.to_lowercase(), &b.to_lowercase()) }
        LANGUES.iter().any(|lg| f(&self.lire(a, lg).to_lowercase(), &self.lire(b, lg).to_lowercase()))
    }

    /// Tous les codes, dans l'ordre alphabétique (Langue.codes).
    pub fn codes(&self) -> impl Iterator<Item = &str> { self.0["fr"].keys().map(String::as_str) }
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn nombres_comme_godot() {
        for (t, x) in [("12", 12.0), ("-3.5", -3.5), (".5", 0.5), ("5.", 5.0), ("1e3", 1000.0), ("1e", 1.0), ("1e-", 1.0), ("+2", 2.0)] { assert_eq!(nombre(t), Some(x), "{t}") }
        for t in ["", ".", "-", "e3", "1.2.3", "12 ", "nan", "inf", "1e2.5", "1_0", "--1"] { assert_eq!(nombre(t), None, "{t}") }
    }

    #[test]
    fn phrases() {
        let t = Textes([("fr", [("a", "Bonjour {0}, {1:.1f} % : {n}"), ("b", "Épée {{0}")]), ("en", [("a", "Hello {0}, {1:.1f} % : {n}"), ("b", "Sword")])]
            .map(|(lg, d)| (lg.to_owned(), d.map(|(k, v)| (k.to_owned(), v.to_owned())).into())).into());
        let p = m("a", &[&m("b", &[]), "2.55", "n=x"]);
        assert_eq!(t.lire(&p, "en"), "Hello Sword, 2.5%: x");
        assert!(t.lire(&p, "").starts_with("Bonjour Épée {{0}, 2.5"));
        assert!(t.pareil(&m("b", &[]), "SWORD") && t.contient(&p, "épée") && !t.pareil("a", "b"));
        assert_eq!(t.lire(&m("-", &[&m("b", &[])]), "en"), "sword");
        assert_eq!(t.lire("⟦inconnu", "fr"), "inconnu");
    }
}
