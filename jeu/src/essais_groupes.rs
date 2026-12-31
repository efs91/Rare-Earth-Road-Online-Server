//! Ce qui se fait à plusieurs : les ordres que Godot a joués au hasard entre huit joueurs (godot/verifier_groupes.gd), refaits ici.
//! Chacun ne reçoit que ce qui change dans sa fiche : on compare ce que son écran sait, pas ce que le serveur sait.
use crate::{chemin::Point, combat::Element, essais::{bilan, memes_effets, socle, variante}, essais_quetes::{difference, dits, lire}, etals::{Cite, Lot}, guildes::{Guilde, Guildes, heure}, monde::{Foule, Lien, Monde, Numeros, Ordre, Sortie}, monstres::Monstres, perso::{Objet, Perso}, registre::{Demande, Garde, Rangee},
    regles::{n, t}, sol::{Sol, Tombe}, vue::Id};
use commun::{dico, variant::V};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use rayon::prelude::*;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Les objets de Godot, écrits comme les nôtres.
fn objets(l: &mut Value) { for o in l.as_array_mut().into_iter().flatten().filter(|o| !o.is_null()) { *o = json!(serde_json::from_value::<Objet>(o.clone()).unwrap()) } }
fn pareil(fiche: &mut Value) {
    // Les permissions sont venues après Godot (guildes.rs les essaie).
    if let Some(g) = fiche["guilde"].as_object_mut() { g.shift_remove("droits"); }
    objets(&mut fiche["guilde"]["stock"]);
    for c in ["moi", "lui"] { objets(&mut fiche["echange"][c]["items"]) }
    // À égalité de points, l'ordre des membres n'a pas de sens. Godot affiche le niveau d'avant quand on vient d'en gagner un.
    if let Some(l) = fiche["guilde"]["membres"].as_array_mut() { for m in l.iter_mut() { m[1] = Value::Null; m.as_array_mut().unwrap().truncate(5) } l.sort_by_key(|m| (std::cmp::Reverse(n(&m[2], 0.0) as i64), t(&m[0]).to_owned())) }
}

fn rejouer(v: &Value) -> Result<usize, String> {
    let s = socle();
    let (r, c, numeros) = (&s.regles, &s.carte, Numeros::default());
    let (registre, _garde) = tokio::sync::mpsc::unbounded_channel();
    let mut m = Monde::nouveau(s.clone(), registre, Guildes::nouvelles(vec![], 1)).unwrap();
    let (mut lus, mut numero) = (vec![], 0);
    let mut lien = || { numero += 1; let (sortie, lu) = tokio::sync::mpsc::channel(4000); lus.push(lu); Lien { numero, sortie, couper: Default::default() } };
    let persos = v["persos"].as_array().unwrap();
    for p in persos { m.entrer(serde_json::from_value(p.clone()).unwrap(), "fr".into(), lien()) }
    let mut deja: Vec<usize> = m.joueurs.iter().map(|j| j.dits().len()).collect();
    let mut ecrans: Vec<Map<String, Value>> = vec![Map::new(); persos.len()];
    let mut attendus: Vec<Value> = vec![Value::Null; persos.len()];
    let ordres = v["ordres"].as_array().unwrap();
    for (rang, x) in ordres.iter().enumerate() {
        let (o, qui) = (&x["o"], n(&x["qui"], 0.0) as usize);
        let k = t(&o["k"]);
        let ou = |m: &Monde, q: usize| m.joueurs.iter().position(|j| j.perso.id == format!("g{q}")).unwrap();
        m.temps = n(&x["temps"], 0.0);
        for (q, p) in x["pos"].as_array().unwrap().iter().enumerate() {
            let i = ou(&m, q);
            m.joueurs[i].moi.pos = Point::new(n(&p[0], 0.0) as f32, n(&p[1], 0.0) as f32);
        }
        let i = ou(&m, qui);
        if let Some(or) = o.get("_or") { m.joueurs[i].perso.or = n(or, 0.0) as i64 }
        let mut sortie = Sortie::default();
        m.guildes.tout_permettre();
        match k {
            "_rien" => {}
            "_surveiller" => m.surveiller_les_echanges(),
            "_ko" => { let j = &mut m.joueurs[i].moi; j.mort = x["ko"] == true; j.vie = if j.mort { 0.0 } else { j.vie_max } }
            "_don" => m.joueurs[i].perso.sp = n(&x["sp"], 0.0) as i64,
            "_attente" => if let Some(h) = x.get("heures") { m.joueurs[i].perso.autres.insert("guilde_quittee".into(), (heure() - n(h, 0.0) * 3600.0 + 60.0).into()); m.joueurs[i].change = true },
            "_depart" => {
                let (p, moi) = (m.joueurs[i].perso.clone(), (m.joueurs[i].moi.pos, m.joueurs[i].moi.vie, m.joueurs[i].moi.mort));
                let numero = m.joueurs[i].lien.numero;
                m.obeir(Ordre::Sortir(numero));
                m.entrer(p, "fr".into(), lien());
                let i = ou(&m, qui);
                (m.joueurs[i].moi.pos, m.joueurs[i].moi.vie, m.joueurs[i].moi.mort) = moi;
                (deja[qui], ecrans[qui]) = (0, Map::new());
            }
            "_coup" => {
                let mut tirages = x["tirages"].as_array().unwrap().iter();
                let mut h = || n(tirages.next().expect("trop de tirages"), 0.0);
                m.avec(|scene, l| {
                    let lui = l[i].duel;
                    if let Some(vie) = x.get("vie") { l.iter_mut().find(|j| j.moi.id == lui).unwrap().moi.vie = n(vie, 0.0) }
                    l[i].frapper(scene, lui, n(&x["coup"][0], 0.0), n(&x["coup"][1], 0.0), n(&x["coup"][2], 0.0), Element::lire(t(&x["coup"][3])), &mut sortie);
                    for (id, v) in std::mem::take(&mut sortie.vers_joueurs) { l.iter_mut().find(|j| j.moi.id == id).unwrap().recevoir(scene, v, &mut sortie, &mut h) }
                });
            }
            "_ramasser" => {
                let mut sol = Sol::default();
                let pour = t(&x["pour"]).to_owned();
                sol.tomber(c, r, Tombe { objet: serde_json::from_value(x["objet"].clone()).unwrap(), pos: m.joueurs[i].moi.pos, pour }, m.temps, &numeros);
                let id = sol.tout().next().unwrap().id;
                let mut chute = sol.prendre(id).unwrap();
                let reste = if m.partager(i, &mut chute, &mut sortie) { None } else { let temps = m.temps; m.joueurs[i].ramasser(r, chute, false, temps, &mut sortie).map(|(x, pourquoi)| { m.joueurs[i].dire(&pourquoi, "warn", temps); x }) };
                if reste.as_ref().map(|x| x.objet.q as f64) != x.get("reste").map(|x| n(x, 0.0)) { return Err(format!("n° {rang} {x} : il reste {:?}", reste.map(|x| x.objet.q))) }
            }
            "_victoire" => m.avec(|scene, l| {
                let mut monstres = Monstres::vides(c, r);
                let mort = monstres.mettre(c, r, t(&x["type"]), variante(&x["variante"]), 900_000_000, l[i].moi.pos);
                let joueur = |q: &Value| l.iter().find(|j| j.perso.id == format!("g{}", n(q, 0.0))).unwrap().moi.id;
                mort.degats_de = x["parts"].as_array().unwrap().iter().map(|p| (joueur(&p[0]), n(&p[1], 0.0))).collect();
                mort.mourir(scene, l[i].moi.id, false, &mut sortie);
                sortie.chutes.clear();
                for (id, v) in std::mem::take(&mut sortie.vers_joueurs) { l.iter_mut().find(|j| j.moi.id == id).unwrap().recevoir(scene, v, &mut sortie, &mut || 0.0) }
            }),
            _ => {
                let mut o = o.clone();
                if let Some(q) = o.get("t") { let id = m.joueurs[ou(&m, n(q, 0.0) as usize)].moi.id; o["t"] = id.into() }
                m.a_plusieurs(i, &V::from(&o), &mut sortie);
            }
        }
        for (perdant, gagnant) in std::mem::take(&mut sortie.duels) { let i = m.rang(perdant).unwrap(); m.finir_le_duel(i, Some(gagnant), &mut sortie) }
        for (id, xp) in std::mem::take(&mut sortie.xp_guilde) { let i = m.rang(id).unwrap(); m.xp_de_guilde(i, xp) }
        memes_effets(&sortie.effets, &x["effets"]).map_err(|e| format!("n° {rang} {o} : {e}"))?;

        let foule = Foule::new(c, m.joueurs.iter().map(|j| j.vu(c, r, 0.0)).collect());
        for q in 0..persos.len() {
            let i = ou(&m, q);
            let maitre = m.pnjs.maitre_en_vue(c, m.joueurs[i].moi.pos);
            let j = &mut m.joueurs[i];
            if maitre != j.maitre { (j.maitre, j.guilde_a_montrer) = (maitre, true) }
            for (k, v) in m.liens(i, &foule) { ecrans[q].insert(k.into(), v.json()); }
            let rang_de = |id: &Value| m.rang(n(id, 0.0) as Id).map_or(-1, |i| m.joueurs[i].perso.id[1..].parse::<i64>().unwrap());
            let (j, mut f) = (&m.joueurs[i], ecrans[q].clone());
            for x in f["groupe"].as_array_mut().unwrap() { x[0] = rang_de(&x[0]).into() }
            f["duel"] = rang_de(&f["duel"]).into();
            let attend = n(&f.shift_remove("guilde_attente").unwrap(), 0.0) > 0.0;
            let sac: String = j.perso.inv.iter().map(|o| o.as_ref().map_or("-".into(), |o| format!("{}.{}.{}.{} ", o.id, o.q, o.plus, o.uid))).collect();
            let monstres = j.perso.autres["stats"]["monstres"].clone();
            f.extend([("dits".to_owned(), dits(j, deja[q])), ("sac".into(), sac.into()), ("nombres".into(), json!([j.perso.niveau, j.perso.xp, j.perso.or, j.perso.sp, j.moi.vie, monstres])), ("nom_guilde".into(), j.guilde.clone().into()), ("attend".into(), attend.into())]);
            deja[q] = j.dits().len();
            if let Some(a) = x["fiches"].get(q.to_string()) { attendus[q] = a.clone(); pareil(&mut attendus[q]) }
            let mut f = Value::Object(f);
            pareil(&mut f);
            // La guilde compte l'expérience après tout le monde, et un duel finit après le coup : seul l'ordre des messages change.
            if matches!(k, "_victoire" | "_coup") { for l in [&mut f, &mut attendus[q]] { l["dits"].as_array_mut().unwrap().sort_by_key(Value::to_string) } }
            if let Some(d) = difference(&f, &attendus[q]) { return Err(format!("n° {rang}, joueur {qui} {o} : chez {q}, {d}")) }
            (m.joueurs[i].change, m.joueurs[i].guilde_a_montrer) = (false, false);
        }
    }
    Ok(ordres.len())
}

#[test]
fn memes_ordres_a_plusieurs() {
    let l: Vec<Value> = (1..=4).filter_map(|i| lire(&format!("groupes_{i}.json"))).collect();
    let faits: Vec<_> = l.par_iter().map(rejouer).collect();
    println!("{} ordres entre huit joueurs", faits.iter().flatten().sum::<usize>());
    bilan("Suites d'ordres à plusieurs", l.len(), faits.into_iter().filter_map(Result::err).collect());
}

// ------------------------------------------------------------ rien de perdu, rien de copié

/// Ce que la base a reçu.
#[derive(Default)]
pub struct Base { pub persos: HashMap<String, Perso>, pub guildes: HashMap<String, Guilde>, pub lots: HashMap<String, Lot>, pub villes: HashMap<String, Cite> }
fn ranger<T: serde::de::DeserializeOwned>(l: &mut HashMap<String, T>, x: Rangee) { match x.donnees { Some(d) => { l.insert(x.id, serde_json::from_str(&d).unwrap()); } None => { l.remove(&x.id); } } }
impl Base {
    pub fn recevoir(&mut self, l: Vec<Garde>, rangees: Vec<Rangee>) {
        for g in l { assert!(self.persos.insert(g.perso.id.clone(), g.perso).is_some()) }
        for x in rangees { match x.table { "guildes" => ranger(&mut self.guildes, x), "marche" => ranger(&mut self.lots, x), "villes" => ranger(&mut self.villes, x), t => panic!("table {t}") } }
    }
}

/// Tout l'or, et le nombre d'objets de chaque sorte. Au passage : aucune pièce marquée n'existe deux fois, et dans un coffre ou un sac aucun numéro ne sert deux fois.
pub fn compter<'a>(persos: impl Iterator<Item = &'a Perso>, guildes: impl Iterator<Item = &'a Guilde>, quand: &str) -> (i64, BTreeMap<String, i64>) {
    let (mut or, mut l, mut marques) = (0, BTreeMap::new(), HashSet::new());
    let mut noter = |qui: &str, objets: Vec<&Objet>| {
        let mut uids = HashSet::new();
        for o in objets {
            assert!(uids.insert(o.uid), "{quand} : deux objets de {qui} ont le numéro {}", o.uid);
            if let Some(x) = o.autres.get("marque") { assert!(marques.insert(n(x, 0.0) as i64), "{quand} : la pièce {x} existe deux fois ({qui})") }
            *l.entry(o.id.clone()).or_insert(0) += o.q;
        }
    };
    for p in persos { or += p.or; noter(&p.id, p.objets().collect()) }
    for g in guildes { or += g.or; noter(&g.id, g.coffre.iter().flatten().flatten().collect()) }
    (or, l)
}

/// Vingt joueurs près du maître de guilde s'échangent tout ce qu'ils ont, par des échanges et par les coffres et l'or de leurs guildes, pendant que
/// des connexions se coupent. À chaque écriture, la base seule doit contenir tout l'or et toutes les pièces : c'est ce qui resterait si le serveur s'arrêtait net.
#[test]
fn rien_de_perdu_entre_joueurs_et_guildes() {
    const JOUEURS: usize = 20;
    let s = socle();
    let (r, mut h) = (&s.regles, StdRng::seed_from_u64(11));
    let (vers, mut registre) = tokio::sync::mpsc::unbounded_channel();
    let mut m = Monde::nouveau(s.clone(), vers, Guildes::nouvelles(vec![], 1)).unwrap();
    let ici = r.place("guilde_1").unwrap();
    let pieces: Vec<&String> = r.section("objets").as_object().unwrap().iter().filter(|(_, d)| crate::objets::est_une_piece(d)).map(|(k, _)| k).collect();
    let (mut lus, mut base) = (vec![], Base::default());
    let lien = |numero: u64, lus: &mut Vec<_>| { let (sortie, lu) = tokio::sync::mpsc::channel(4000); lus.push(lu); Lien { numero, sortie, couper: Default::default() } };
    let mut marque = 0;
    for i in 0..JOUEURS {
        let mut p = Perso::nouveau(r, format!("p{i}"), "u1".into(), &format!("Joueur {i}"), "");
        (p.niveau, p.or, p.sp) = (50, h.random_range(15_000..60_000), 1000);
        p.pos = vec![ici.x as f64, ici.y as f64];
        p.inv.fill(None);
        for case in 0..h.random_range(5..r.places_du_sac()) {
            let mut o = if h.random_range(0..2) == 0 { Objet::simple(pieces[h.random_range(0..pieces.len())], 1) } else { Objet::simple(["gelee", "elem_feu", "potion_vie_1"][h.random_range(0..3)], h.random_range(1..60)) };
            (marque, o.uid) = (marque + 1, p.uid);
            p.uid += 1;
            if r.pile(&o.id) <= 1 { o.autres.insert("marque".into(), marque.into()); }
            p.inv[case] = Some(o);
        }
        base.persos.insert(p.id.clone(), p.clone());
        m.entrer(Box::new(p), "fr".into(), lien(i as u64, &mut lus));
    }
    let avant = compter(base.persos.values(), base.guildes.values(), "au début");
    let (mut numero, mut coupures, mut faits) = (JOUEURS as u64, 0, BTreeMap::<&str, usize>::new());
    // Créer une guilde coûte de l'or.
    let prix = r.nombre("guilde", "prix", 0.0) as i64;
    let mut guildes = 0;
    for pas in 0..1500 {
        for j in &mut m.joueurs { j.moi.pos = ici.plus(Point::new(0.0, 40.0), 1.0) }
        for i in 0..JOUEURS {
            let id = format!("p{i}");
            if m.joueur(&id).is_none() {
                if h.random_range(0..4) == 0 {
                    numero += 1;
                    let (a, _reponse) = tokio::sync::oneshot::channel();
                    m.obeir(Ordre::Entrer { compte: "u1".into(), id: id.clone(), perso: Some(Box::new(base.persos[&id].clone())), langue: "fr".into(), lien: lien(numero, &mut lus), a });
                }
                continue;
            }
            let autre = m.joueurs[h.random_range(0..m.joueurs.len())].moi.id;
            let j = m.joueur(&id).unwrap();
            let (sien, en_echange, d, or, a_une_guilde) = (j.lien.numero, j.en_echange, j.demandes, j.perso.or, !j.guilde.is_empty());
            let mut x = |n: i64| h.random_range(-1..n);
            let (a, b, p) = (x(36), x(36), x(3));
            let o = match x(if a_une_guilde { 24 } else { 13 }) {
                0 if !a_une_guilde => dico! { "k" => "guild_create", "nom" => format!("Guilde {i} {pas}") },
                1 if d.guilde != 0 => dico! { "k" => "guild_accept" },
                0..=4 if d.echange != 0 => dico! { "k" => "trade_accept" },
                0..=3 if !en_echange => dico! { "k" => "trade_ask", "t" => autre },
                0..=4 if en_echange => dico! { "k" => "trade_put", "i" => a },
                5..=8 if en_echange => dico! { "k" => "trade_ok" },
                9 if en_echange => dico! { "k" => "trade_gold", "n" => x(or.min(500) + 1) },
                10 => dico! { "k" => "inv_move", "a" => a, "b" => b },
                11 => dico! { "k" => "inv_split", "i" => a, "n" => b },
                12 => dico! { "k" => "equip", "i" => a },
                13 => dico! { "k" => "guild_ask", "t" => autre },
                14 | 15 => dico! { "k" => "stock_put", "g" => true, "i" => a, "p" => p },
                16 | 17 => dico! { "k" => "stock_take", "g" => true, "i" => x(8), "p" => p },
                18 => dico! { "k" => "stock_move", "g" => true, "a" => x(8), "b" => x(8), "p" => p },
                19 => dico! { "k" => "guild_or_put", "n" => x(or.min(900) + 1) },
                20 => dico! { "k" => "guild_or_take", "n" => x(500) },
                21 => dico! { "k" => "guild_leave" },
                22 | 23 => dico! { "k" => "guild_droit", "id" => format!("p{}", x(JOUEURS as i64)), "quoi" => ["inviter", "coffre", "coffre", "gerer"][(x(3) + 1) as usize], "oui" => x(4) > -1 },
                _ => continue,
            };
            m.obeir(Ordre::Commande(sien, o));
            if h.random_range(0..400) == 0 { m.obeir(Ordre::Sortir(sien)); coupures += 1 }
        }
        let quand = format!("pas {pas}");
        let attendu = |creees: i64| (avant.0 - prix * creees, avant.1.clone());
        // Une coupure écrit aussitôt : la base doit être juste après chaque écriture, pas seulement à la fin du pas.
        let mut ecrire = |base: &mut Base, faits: &mut BTreeMap<&str, usize>| while let Ok(d) = registre.try_recv() { if let Demande::Sauver(l, g) = d {
            for x in &l { for k in ["\"echange\"", "guilde +objet", "guilde -objet", "guilde creee"] { *faits.entry(k).or_default() += x.journal.iter().map(|j| j.matches(k).count()).sum::<usize>() } }
            base.recevoir(l, g);
            guildes = faits["guilde creee"] as i64;
            assert_eq!(compter(base.persos.values(), base.guildes.values(), &quand).0, attendu(guildes).0, "{quand} : l'or de la base");
        } };
        ecrire(&mut base, &mut faits);
        m.avancer();
        for lu in &mut lus { while lu.try_recv().is_ok() {} }
        ecrire(&mut base, &mut faits);
        assert!(m.sol().tout().next().is_none(), "un objet est tombé");
        let partis: Vec<Perso> = base.persos.values().filter(|p| m.joueur_vu(&p.id).is_none()).cloned().collect();
        assert_eq!(compter(m.joueurs.iter().map(|j| &*j.perso).chain(&partis), m.guildes.toutes(), &quand), attendu(guildes), "{quand} : le monde");
        // Les piles séparées ou regroupées peuvent attendre, mais aucun objet ne manque dans la base.
        assert_eq!(compter(base.persos.values(), base.guildes.values(), &quand).1, avant.1, "{quand} : les objets de la base");
    }
    println!("1500 pas, {JOUEURS} joueurs, {coupures} coupures, {faits:?} : rien de perdu, rien de copié");
    assert!(faits["\"echange\""] > 100 && faits["guilde +objet"] > 200 && faits["guilde -objet"] > 100 && coupures > 40);
}
