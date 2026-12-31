//! Les objets : ceux que Godot a tirés, achetés, améliorés et rangés (godot/verifier_objets.gd), refaits ici avec les mêmes tirages au sort.
//! Puis une foule qui jette, ramasse, range et se déconnecte sans arrêt : à la fin, rien n'est perdu ni copié.
use crate::{chemin::Point, essais::{bilan, memes_effets, point, pres, socle, variante}, joueur::Joueur, monde::{Contexte, Foule, Lien, Monde, Numeros, Ordre, Scene, Sortie}, monstres::Monstres, objets::Godot, perso::{Objet, Perso, SACOCHE},
    pnj::Pnjs, registre::Demande, regles::{n, t}, sol::{Sol, Tombe, butin}, vue::Id};
use commun::{dico, variant::V};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashMap, HashSet}, path::Path};

fn lire(nom: &str) -> Option<Value> {
    let l = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target").join(nom);
    let Ok(t) = std::fs::read(l) else { eprintln!("target/{nom} absent : lancer verifier.bat"); return None };
    Some(serde_json::from_slice(&t).unwrap())
}

fn objet(v: &Value) -> Objet {
    let mut v = v.clone();
    if v.get("uid").is_none() { v["uid"] = 0.into() }
    serde_json::from_value(v).unwrap()
}

/// Ce qui est tombé : le même objet, au même endroit, pour le même joueur.
fn memes_chutes(l: Vec<(Objet, Point, String)>, b: &Value) -> Result<(), String> {
    let b = b.as_array().unwrap();
    let bon = |(o, p, pour): &(Objet, Point, String), x: &Value| *o == objet(&x[0]) && p.loin(point(&json!([x[1], x[2]]))) < 0.01 && pour == t(&x[3]);
    if l.len() == b.len() && l.iter().zip(b).all(|(a, b)| bon(a, b)) { Ok(()) } else { Err(format!("{:?} au lieu de {}", l.iter().map(|x| (json!(x.0).to_string(), x.1)).collect::<Vec<_>>(), json!(b))) }
}

#[test]
fn memes_butins() {
    let Some(v) = lire("butins.json") else { return };
    let (s, l) = (socle(), v["butins"].as_array().unwrap());
    let faux = l.par_iter().filter_map(|k| {
        let espece = s.regles.c.especes.get_index_of(t(&k["type"])).unwrap();
        let chutes = butin(&s.carte, &s.regles, espece, variante(&k["variante"]), point(&k["pos"]), &mut Godot::new(n(&k["graine"], 0.0) as u64));
        memes_chutes(chutes.into_iter().map(|(o, p)| (o, p, String::new())).collect(), &k["chutes"]).err().map(|e| format!("{} : {e}", k["graine"]))
    }).collect();
    bilan("Butins", l.len(), faux);
}

#[test]
fn memes_pnj_a_cote() {
    let Some(v) = lire("butins.json") else { return };
    let (s, l) = (socle(), v["voisins"].as_array().unwrap());
    let (c, pnjs) = (&s.carte, Pnjs::nouveaux(&s.carte, &s.regles, &Numeros::default()));
    let faux = l.iter().filter_map(|k| {
        let p = point(&json!([k[1], k[2]]));
        let a = json!([pnjs.a_cote(c, p, |x| !x.vend.is_empty()).is_some(), pnjs.a_cote(c, p, |x| x.repare).is_some(), pnjs.a_cote(c, p, |x| x.coffre).is_some(), pnjs.nomme(t(&k[0])).unwrap().joignable(c, p)]);
        if a.as_array().unwrap()[..] == k.as_array().unwrap()[3..] { None } else { Some(format!("{k} : {a}")) }
    }).collect();
    bilan("Places près des PNJ", l.len(), faux);
}

/// Pareil, à un nombre écrit 3 ou 3.0 près.
fn meme_valeur(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9,
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| meme_valeur(x, y)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, x)| y.get(k).is_some_and(|y| meme_valeur(x, y))),
        _ => a == b,
    }
}

/// Où est chaque objet (_signe de verifier_objets.gd).
fn signe(p: &Perso) -> String {
    let (mut s, vide) = (String::new(), vec![vec![], vec![]]);
    for l in [&p.inv, &p.stock].into_iter().chain(p.stock_pages.as_ref().unwrap_or(&vide)) {
        for o in l { match o { None => s.push('-'), Some(o) => s += &format!("{}.{}.{}.{} ", o.id, o.q, o.plus, o.uid) } }
        s.push('|');
    }
    let mut eq: Vec<_> = p.eq.iter().collect();
    eq.sort_by_key(|(k, _)| k.as_str());
    for (k, o) in eq { s += &format!("{k}.{}.{}.{} ", o.id, o.plus, o.uid) }
    use md5::Digest;
    md5::Md5::digest(s.as_bytes()).iter().take(4).map(|o| format!("{o:02x}")).collect()
}

fn entrer(perso: &Value) -> Joueur {
    let r = &socle().regles;
    let mut p: Box<Perso> = serde_json::from_value(perso.clone()).unwrap();
    p.mettre_a_jour(r);
    Joueur::nouveau(r, &[], 10, p, Point::new(0.0, 0.0), "fr".into(), Lien { numero: 0, sortie: tokio::sync::mpsc::channel(1).0, couper: Default::default() })
}

/// Mêmes ordres, mêmes tirages : après chacun, les mêmes objets aux mêmes places, le même or, les mêmes messages.
#[test]
fn memes_ordres_sur_les_objets() {
    const TEMPS: f64 = 1000.0;
    let Some(v) = lire("ordres.json") else { return };
    let (s, l) = (socle(), v["ordres"].as_array().unwrap());
    let detours = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
    let (r, pnjs, monstres, foule) = (&s.regles, Pnjs::nouveaux(&s.carte, &s.regles, &Numeros::default()), Monstres::vides(&s.carte, &s.regles), Foule::default());
    let faux = l.par_iter().filter_map(|k| {
        let mut j = entrer(&k["perso"]);
        let mut sol = Sol::default();
        for (i, x) in k["ordres"].as_array().unwrap().iter().enumerate() {
            let (o, mut des) = (&x[0], Godot::new(n(&x[1], 0.0) as u64));
            j.moi.pos = point(&json!([x[2], x[3]]));
            let (deja, mut sortie) = (j.dits().len(), Sortie::default());
            match t(&o["k"]) {
                "_ramasser" => {
                    let numeros = Numeros::default();
                    sol.tomber(&s.carte, r, Tombe { objet: objet(&o["objet"]), pos: j.moi.pos, pour: t(&o["pour"]).into() }, TEMPS, &numeros);
                    let chute = sol.prendre(1).unwrap();
                    if let Some((reste, pourquoi)) = j.ramasser(r, chute, false, TEMPS, &mut sortie) { j.dire(&pourquoi, "warn", TEMPS); sortie.chutes.push(Tombe { objet: reste.objet, pos: reste.pos, pour: t(&o["pour"]).into() }) }
                }
                "_user" => if let Some(p) = j.perso.eq.get_index_of(t(&o["piece"])) { j.user(r, p, n(&o["x"], 0.0), TEMPS) },
                genre => {
                    let scene = Scene { cx: Contexte { s: &s, detours: &detours, villes: &[], foule: &foule, groupes: crate::monde::sans_groupes(), numeros: &Numeros::default(), temps: TEMPS, pas: 1 }, monstres: &monstres, sol: &sol, pnjs: &pnjs };
                    let ordre = V::from(o);
                    if matches!(genre, "use" | "corps" | "vue_3d") { j.obeir(&scene, &ordre, &mut sortie) }
                    else if let Err(e) = j.manier(&scene, &ordre, &mut des, &mut sortie).expect("ordre inconnu") { j.dire(&e, "warn", TEMPS) }
                }
            }
            // Sac plein : ce que donne un objet cassé tombe à ses pieds. Godot le perdait.
            if o["k"] == "break" { sortie.chutes.clear() }
            let dits: Value = j.dits()[deja..].iter().map(|m| json!([m.liste()[1].texte(), m.liste()[2].texte()])).collect();
            let (st, p) = (&j.valeurs, &j.perso);
            let casse = j.arme_cassee(r).err().unwrap_or_default();
            let force = [p.or as f64, p.uid as f64, j.moi.vie_max, st.phys, st.def_phys];
            let tout = memes_chutes(sortie.chutes.into_iter().map(|c| (c.objet, c.pos, c.pour)).collect(), &x[6]).and(memes_effets(&sortie.effets, &x[5]))
                .and(if dits == x[4] { Ok(()) } else { Err(format!("{dits} au lieu de {}", x[4])) })
                .and(if signe(p) == x[7] { Ok(()) } else { Err("les objets ne sont pas aux mêmes places".into()) })
                .and(if force.iter().enumerate().all(|(i, a)| pres(*a, &x[8][i], 1e-9)) && casse == x[8][5] && p.prix_reparation(r) as f64 == n(&x[8][6], -1.0) { Ok(()) } else { Err(format!("{force:?} {casse} au lieu de {}", x[8])) });
            let refait = json!([p.sp, p.points, p.force, p.intelligence, p.competences, p.barre(r).json(), p.corps().cloned().unwrap_or_default()]);
            let tout = tout.and(if meme_valeur(&refait, &x[9]) { Ok(()) } else { Err(format!("{refait} au lieu de {}", x[9])) });
            if let Err(e) = tout { return Some(format!("{} n° {i}, {o} : {e}", p.id)) }
        }
        let (a, b): (&Perso, Perso) = (&j.perso, serde_json::from_value(k["apres"].clone()).unwrap());
        let pages = |p: &Perso| p.stock_pages.clone().unwrap_or(vec![vec![], vec![]]);
        let tous = |p: &Perso| -> Vec<Option<Objet>> { p.inv.iter().chain(&p.stock).chain(pages(p).iter().flatten()).cloned().chain(p.eq.values().cloned().map(Some)).collect() };
        let (l, m) = (tous(a), tous(&b));
        let autre = l.iter().zip(&m).find(|(x, y)| x != y).map(|(x, y)| format!("{} au lieu de {}", json!(x), json!(y)));
        if autre.is_none() && l.len() == m.len() { None } else { Some(format!("{} : un objet n'a pas les mêmes valeurs à la fin : {autre:?}", a.id)) }
    }).collect();
    bilan("Joueurs et leurs 150 ordres", l.len(), faux);
}

// ------------------------------------------------------------ rien de perdu, rien de copié

/// Combien il y en a de chaque sorte.
fn compter<'a>(l: impl Iterator<Item = &'a Objet>) -> BTreeMap<String, i64> {
    let mut d = BTreeMap::new();
    for o in l { *d.entry(o.id.clone()).or_default() += o.q }
    d
}

/// Trente joueurs au même endroit échangent leurs objets par terre, pendant que des connexions se coupent. Chaque pièce porte une marque.
/// À chaque pas, on regarde aussi ce qui serait dans la base si le serveur s'arrêtait net à cet instant.
#[test]
fn rien_de_perdu_ni_de_copie() {
    const JOUEURS: usize = 30;
    let s = socle();
    let (r, mut h) = (&s.regles, StdRng::seed_from_u64(7));
    let (vers_registre, mut registre) = tokio::sync::mpsc::unbounded_channel();
    let mut m = Monde::nouveau(s.clone(), vers_registre, Default::default()).unwrap();
    let gardien = Pnjs::nouveaux(&s.carte, r, &Numeros::default()).nomme("stockage").unwrap().pos;
    let pieces: Vec<&String> = r.section("objets").as_object().unwrap().iter().filter(|(_, d)| crate::objets::est_une_piece(d)).map(|(k, _)| k).collect();
    let mut base: HashMap<String, Perso> = HashMap::new();
    let mut lus = vec![];
    let lien = |numero: u64, lus: &mut Vec<_>| { let (sortie, lu) = tokio::sync::mpsc::channel(4000); lus.push(lu); Lien { numero, sortie, couper: Default::default() } };
    let mut marque = 0;
    for i in 0..JOUEURS {
        let mut p = Perso::nouveau(r, format!("p{i}"), "u1".into(), &format!("Joueur {i}"), "");
        (p.niveau, p.pos) = (100, vec![gardien.x as f64 + h.random_range(-30.0..30.0), gardien.y as f64 + h.random_range(-30.0..30.0)]);
        p.inv.fill(None);
        for case in 0..20 {
            let mut o = if h.random_range(0..2) == 0 { Objet::simple(pieces[h.random_range(0..pieces.len())], 1) } else { Objet::simple(["gelee", "elem_feu", "poudre_chance", "potion_vie_1"][h.random_range(0..4)], h.random_range(1..60)) };
            (marque, o.uid) = (marque + 1, p.uid);
            p.uid += 1;
            if r.pile(&o.id) <= 1 { o.autres.insert("marque".into(), marque.into()); }
            p.inv[case] = Some(o);
        }
        base.insert(p.id.clone(), p.clone());
        m.entrer(Box::new(p), "fr".into(), lien(i as u64, &mut lus));
    }
    let avant = compter(base.values().flat_map(Perso::objets));
    let marques = |l: Vec<&Objet>| -> Vec<i64> { l.iter().filter_map(|o| o.autres.get("marque")).map(|x| n(x, 0.0) as i64).collect() };
    let (mut ramasses, mut coupures, mut echanges) = (0, 0, HashSet::new());
    let mut numero = JOUEURS as u64;
    for pas in 0..850 {   // moins de 90 s : rien ne disparaît tout seul du sol
        for i in 0..JOUEURS {
            let id = format!("p{i}");
            let par_terre: Vec<Id> = m.sol().tout().map(|x| x.id).collect();
            let Some(j) = m.joueur(&id) else {
                // Il était parti : il revient, tel que la base l'a gardé.
                if h.random_range(0..4) == 0 {
                    numero += 1;
                    let (a, _reponse) = tokio::sync::oneshot::channel();
                    m.obeir(Ordre::Entrer { compte: "u1".into(), id: id.clone(), perso: Some(Box::new(base[&id].clone())), langue: "fr".into(), lien: lien(numero, &mut lus), a });
                    assert!(m.joueur(&id).is_some(), "{id} n'a pas pu revenir");
                }
                continue;
            };
            let sien = j.lien.numero;
            for _ in 0..h.random_range(0..4) {
                let mut x = |n: i64| h.random_range(-1..n);
                let (a, b, p) = (x(36), x(36), x(3));
                let o = match x(12) {
                    // Souvent le même objet pour plusieurs joueurs au même moment.
                    0..=3 if !par_terre.is_empty() => dico! { "k" => "pickup", "t" => par_terre[(x(4).max(0) as usize).min(par_terre.len() - 1)] },
                    4 | 5 => dico! { "k" => "throw", "i" => a },
                    6 => dico! { "k" => "inv_split", "i" => a, "n" => b },
                    7 => dico! { "k" => "equip", "i" => a },
                    8 => dico! { "k" => "unequip", "slot" => ["arme", "torse", "anneau1", "secondaire"][x(4).max(0) as usize], "to" => b },
                    9 => dico! { "k" => "stock_put", "i" => a, "p" => p },
                    10 => dico! { "k" => "stock_take", "i" => x(6), "p" => p },
                    11 => dico! { "k" => "stock_vers", "a" => x(6), "p" => p, "vers" => x(4) },
                    _ => dico! { "k" => "inv_move", "a" => a, "b" => b },
                };
                m.obeir(Ordre::Commande(sien, o));
            }
            if h.random_range(0..150) == 0 { m.obeir(Ordre::Sortir(sien)); coupures += 1 }
        }
        let au_sol = m.sol().tout().count();
        m.avancer();
        ramasses += au_sol.saturating_sub(m.sol().tout().count());
        for lu in &mut lus { while lu.try_recv().is_ok() {} }
        // Ce que la base a reçu, dans l'ordre. Après chaque écriture, aucune pièce n'est chez deux joueurs.
        while let Ok(d) = registre.try_recv() { if let Demande::Sauver(l, _) = d {
            for g in l { base.insert(g.perso.id.clone(), g.perso); }
            let l = marques(base.values().flat_map(Perso::objets).collect());
            assert_eq!(l.len(), l.iter().collect::<HashSet<_>>().len(), "pas {pas} : une pièce est deux fois dans la base");
        } }
        // Dans le monde : les joueurs présents, ceux qui sont partis (dans la base), et le sol.
        let partis = base.values().filter(|p| m.joueur_vu(&p.id).is_none());
        let presents: Vec<&Perso> = (0..JOUEURS).filter_map(|i| m.joueur_vu(&format!("p{i}"))).map(|j| &*j.perso).chain(partis).collect();
        let tout: Vec<&Objet> = presents.iter().flat_map(|p| p.objets()).chain(m.sol().tout().map(|x| &x.objet)).collect();
        assert_eq!(compter(tout.iter().copied()), avant, "pas {pas}");
        let l = marques(tout);
        assert_eq!(l.len(), l.iter().collect::<HashSet<_>>().len(), "pas {pas} : une pièce existe deux fois");
        for p in presents {
            let l: Vec<i64> = p.objets().map(|o| o.uid).collect();
            assert_eq!(l.len(), l.iter().collect::<HashSet<_>>().len(), "pas {pas} : deux objets de {} ont le même numéro", p.id);
            for (k, id) in SACOCHE.iter().enumerate() { assert!(p.inv[r.places_du_sac() + k].as_ref().is_none_or(|o| o.id == *id)) }
            for o in p.objets().filter(|o| o.autres.contains_key("marque")) { echanges.insert((p.id.clone(), n(&o.autres["marque"], 0.0) as i64)); }
        }
    }
    let changes = echanges.len() - marques(base.values().flat_map(Perso::objets).chain(m.sol().tout().map(|x| &x.objet)).collect()).len();
    println!("850 pas, {JOUEURS} joueurs, {coupures} coupures, au moins {ramasses} ramassages, {changes} pièces passées d'un joueur à un autre : rien de perdu, rien de copié");
    assert!(ramasses > 300 && coupures > 50 && changes > 200);
}
