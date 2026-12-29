//! Le filtre des noms de joueurs et de guildes, le même que celui du serveur actuel (scripts/net/noms.gd, qui explique tout).
use anyhow::{Context, Result};
use regex::Regex;
use std::{collections::HashMap, fs, path::Path};

const ACCENTS: [(&str, &str); 22] = [("a", "àáâãäåāăąǎ"), ("c", "çćčĉċ"), ("d", "ďđð"), ("e", "èéêëēĕėęě"), ("g", "ĝğġģ"), ("h", "ĥħ"),
    ("i", "ìíîïĩīĭįıǐ"), ("j", "ĵ"), ("k", "ķĸ"), ("l", "ĺļľŀł"), ("n", "ñńņňŋ"), ("o", "òóôõöøōŏőǒ"), ("r", "ŕŗř"), ("s", "śŝşšș"),
    ("t", "ţťŧț"), ("u", "ùúûüũūŭůűųǔ"), ("w", "ŵ"), ("y", "ýÿŷ"), ("z", "źżž"), ("ae", "æ"), ("oe", "œ"), ("ss", "ß")];
/// Lettres d'autres alphabets qui ont le même dessin.
const SOSIES: [(char, &str); 23] = [('а', "a"), ('в', "b"), ('с', "c"), ('е', "e"), ('н', "h"), ('і', "i"), ('к', "k"), ('м', "m"), ('о', "o"),
    ('р', "p"), ('т', "t"), ('у', "y"), ('х', "x"), ('ѕ', "s"), ('α', "a"), ('ε', "e"), ('ι', "i"), ('κ', "k"), ('ν', "v"), ('ο', "o"),
    ('ρ', "p"), ('τ', "t"), ('υ', "u")];
/// Chiffres et signes écrits à la place d'une lettre.
const DEGUISE: [(char, &str); 11] = [('a', "a4@*"), ('b', "b8"), ('e', "e3€*"), ('g', "g9"), ('i', "i1!|*"), ('l', "l1|"), ('o', "o0*"),
    ('s', "s5$"), ('t', "t7"), ('u', "u*"), ('y', "y*")];
const SIGNES: &str = "0123456789@$€!|*";

pub struct Noms { seul: Option<Regex>, partout: Option<Regex>, entier: Option<Regex>, sauf: Vec<String>, plat: HashMap<char, &'static str> }

fn bas(c: char) -> char { c.to_lowercase().next().unwrap_or(c) }
fn maj(c: char) -> bool { c != bas(c) }
fn est_signe(c: char) -> bool { SIGNES.contains(c) }

impl Noms {
    pub fn charger(fichier: &Path) -> Result<Self> {
        Self::lire(&fs::read_to_string(fichier).with_context(|| format!("{} introuvable", fichier.display()))?)
    }

    fn lire(texte: &str) -> Result<Self> {
        let mut n = Noms { seul: None, partout: None, entier: None, sauf: vec![], plat: SOSIES.into_iter().collect() };
        for (simple, lettres) in ACCENTS {
            for c in lettres.chars() { n.plat.insert(c, simple); }
        }
        let (mut seul, mut partout, mut entier, mut partie) = (vec![], vec![], vec![], String::new());
        for ligne in texte.lines() {
            let ligne = ligne.split('#').next().unwrap_or("").trim().to_lowercase();
            if let Some(p) = ligne.strip_prefix('[') { partie = p.trim_end_matches(']').to_owned(); continue }
            let (mot, sauf) = ligne.split_once(':').unwrap_or((&ligne, ""));
            let mot = n.mots(mot).concat();
            if mot.is_empty() { continue }
            match partie.as_str() {
                "seul" => seul.push(motif(&mot, false)),
                "partout" => {
                    partout.push(motif(&mot, true));
                    entier.push(motif(&mot, true));
                    let mots = n.mots(sauf);
                    n.sauf.extend(mots.iter().map(|m| m.to_lowercase()));
                }
                _ => {}
            }
        }
        if !seul.is_empty() { n.seul = Some(Regex::new(&format!("^(?:{})s?$", seul.join("|")))?) }
        if !partout.is_empty() {
            n.partout = Some(Regex::new(&partout.join("|"))?);
            n.entier = Some(Regex::new(&format!("^(?:{})[es]*$", entier.join("|")))?);
        }
        Ok(n)
    }

    /// La phrase de refus dans la langue du joueur, ou None si le nom va bien.
    pub fn refus(&self, nom: &str, langue: &str) -> Option<&'static str> {
        self.interdit(nom).then_some(if langue == "en" { "This name is not allowed. Please choose another one." }
            else { "Ce nom n'est pas autorisé. Choisis-en un autre." })
    }

    pub fn interdit(&self, nom: &str) -> bool {
        let mots = self.mots(nom);
        let trouve = |r: &Option<Regex>, t: &str| r.as_ref().is_some_and(|r| r.is_match(t));
        for mot in &mots {
            let petit = mot.to_lowercase();
            let reste = self.sauf.iter().fold(petit.clone(), |r, s| r.replace(s, " "));
            if trouve(&self.partout, &reste) || self.mot_seul(&petit) || bouts(mot).iter().any(|b| self.mot_seul(b)) { return true }
        }
        for i in 0..mots.len() {
            let mut colle = mots[i].to_lowercase();
            for m in &mots[i + 1..] {
                colle += &m.to_lowercase();
                if self.mot_seul(&colle) || trouve(&self.entier, &colle) { return true }
            }
        }
        false
    }

    fn mot_seul(&self, mot: &str) -> bool {
        let Some(seul) = &self.seul else { return false };
        let nu = mot.trim_matches(est_signe);
        let mut essais = vec![mot, nu];
        if nu.starts_with("xx") || nu.ends_with("xx") { essais.push(nu.trim_matches('x')) }
        essais.extend(nu.split(est_signe));
        essais.iter().any(|e| !e.is_empty() && seul.is_match(e))
    }

    fn mots(&self, nom: &str) -> Vec<String> {
        let mut out = String::new();
        for c in nom.chars() {
            let n = c as u32;
            if n == 0xAD || (0x300..=0x36F).contains(&n) || (0x200B..=0x200F).contains(&n) || n == 0x2060 || n == 0xFEFF { continue }
            let c = if (0xFF01..=0xFF5E).contains(&n) { char::from_u32(n - 0xFEE0).unwrap_or(c) } else { c };
            let b = bas(c);
            if let Some(simple) = self.plat.get(&b) {
                if c == b { out += simple } else { out += &simple.to_uppercase() }
            } else if b.is_ascii_lowercase() || est_signe(c) { out.push(c) } else { out.push(' ') }
        }
        out.split_whitespace().map(str::to_owned).collect()
    }
}

fn bouts(mot: &str) -> Vec<String> {
    let l: Vec<char> = mot.chars().collect();
    let (mut out, mut bout) = (vec![], String::new());
    for (i, &c) in l.iter().enumerate() {
        let avant_maj = i > 0 && maj(l[i - 1]);
        let apres_min = l.get(i + 1).is_some_and(|&s| !s.to_uppercase().eq([s]));
        if maj(c) && !bout.is_empty() && (!avant_maj || apres_min) { out.push(std::mem::take(&mut bout).to_lowercase()) }
        bout.push(c);
    }
    if !out.is_empty() { out.push(bout.to_lowercase()) }
    out
}

fn motif(mot: &str, large: bool) -> String {
    let l: Vec<char> = mot.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    while i < l.len() {
        let n = l[i..].iter().take_while(|&&c| c == l[i]).count();
        let signes = DEGUISE.iter().find(|d| d.0 == l[i]).map_or(l[i].to_string(), |d| d.1.to_owned());
        i += n;
        out += &if large { format!("[{signes}]{{{n},}}") } else { format!("(?:[{signes}]{{{n}}}|[{signes}]{{{},}})", n.max(3)) };
    }
    out
}

#[cfg(test)]
mod essais {
    use super::*;

    #[test]
    fn regles_du_filtre() {
        let n = Noms::lire("[seul]\ncon # commentaire\n[partout]\nconnard\nputain : seputaine\n").unwrap();
        for non in ["Con", "Gros Con", "GrosCon", "Con42", "c.o.n", "C O N", "xXconXx", "cooon", "c0nn4rd", "connaaaard", "leconnardfou", "con nard", "соn", "ｃｏｎ", "çon"] {
            assert!(n.interdit(non), "{non}");
        }
        for oui in ["Constance", "Faucon", "Conn", "Léa", "", "42", "Seputaine", "Ben"] { assert!(!n.interdit(oui), "{oui}") }
    }

    /// Mêmes réponses que dans Godot (godot/verifier.gd), avec la vraie liste.
    #[test]
    fn memes_noms_que_godot() {
        let ici = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let Ok(t) = fs::read(ici.join("target/verif.json")) else { return eprintln!("target/verif.json absent : lancer verifier.bat") };
        let v: serde_json::Value = serde_json::from_slice(&t).unwrap();
        let n = Noms::charger(&ici.join("regles/noms_interdits.txt")).unwrap();
        for l in v["noms"].as_array().unwrap() { assert_eq!(n.interdit(l[0].as_str().unwrap()), l[1] == true, "{}", l[0]) }
    }
}
