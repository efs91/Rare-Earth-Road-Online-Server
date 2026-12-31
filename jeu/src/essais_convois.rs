//! Les métiers, les convois, les chevaux, les familiers et les voyages : les ordres que Godot a joués au hasard entre six joueurs
//! (godot/verifier_convois.gd), refaits ici.
use crate::{chemin::Point, combat::Element, essais::{bilan, memes_effets, socle}, essais_groupes::{Base, compter}, essais_quetes::{difference, dits, lire}, guildes::Guildes, joueur::{But, Joueur}, monstres::Monstres, monde::{Foule, Lien, Monde, Ordre, Sortie, VersJoueur}, perso::{Convoi, Objet, Perso}, registre::Demande, regles::{n, t}, sol::Tombe};
use commun::{dico, variant::V};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use rayon::prelude::*;
use serde_json::{Value, json};

fn sac(l: &[Option<Objet>]) -> String { l.iter().map(|o| o.as_ref().map_or("- ".into(), |o| format!("{}.{}.{}.{:.1} ", o.id, o.q, o.uid, o.autres.get("vie").map_or(0.0, |x| n(x, 0.0))))).collect() }
fn arrondi(x: f64, pas: f64) -> f64 { (x / pas).round() * pas }

fn fiche(m: &Monde, j: &Joueur, deja: usize) -> Value {
    let (r, temps, p) = (&m.s.regles, m.temps, &j.perso);
    let ville = m.villes.iter().find(|v| v.contient(j.moi.pos)).map_or("", |v| v.id.as_str());
    let sans = |v: V, k: &str| { let mut v = v.json(); if let Some(o) = v.as_object_mut() { o.shift_remove(k); } v };
    let mut fam = sans(j.vue_du_familier(r), "id");
    if !fam["type"].is_null() { fam["sac"] = sac(p.fam_sac.as_ref().unwrap()).into() }
    let but = match j.but { But::Rien => "idle", But::Monter => "ride", But::Attaquer(_) => "attack", _ => "autre" };
    json!({ "dits": dits(j, deja), "sac": sac(&p.inv), "fam": fam, "transport": sans(j.vue_du_transport(r), "id"), "cours": j.cours_du_jour(r, &m.demande, ville).json(), "cheval": j.vue_du_cheval(r).json(),
        "achats": p.achats.as_ref().map_or(json!({}), |a| json!(a)), "nombres": [p.or, p.xp, arrondi(j.moi.vie, 0.001), if j.moi.mort { 0.0 } else { j.moi.pos.x }, if j.moi.mort { 0.0 } else { j.moi.pos.y }],
        "metier": [j.metier().map_or("", |_| p.texte("metier")), j.en_tenue().is_some(), j.niveau_de_metier(r), j.points_de_metier(), j.prochain_niveau_de_metier(r)], "heures": [arrondi(j.retour, 0.1), arrondi(j.depart, 0.1), arrondi((j.protege - temps).max(0.0), 0.1)],
        "usure": p.eq.values().map(|o| arrondi(o.dur.unwrap_or(0.0), 0.01)).collect::<Vec<_>>(), "but": but, "retour": &p.ville_retour })
}

fn placer(m: &mut Monde, x: &Value) {
    for (q, p) in x["pos"].as_array().unwrap().iter().enumerate() {
        let v: Vec<f32> = p.as_array().unwrap().iter().map(|x| n(x, 0.0) as f32).collect();
        let j = m.joueurs.iter_mut().find(|j| j.perso.id == format!("g{q}")).unwrap();
        j.moi.pos = Point::new(v[0], v[1]);
        if let Some(t) = &mut j.transport && v.len() == 4 { t.moi.pos = Point::new(v[2], v[3]) }
    }
}

fn rejouer(v: &Value) -> Result<usize, String> {
    let s = socle();
    let (r, c) = (&s.regles, &s.carte);
    let (vers, mut registre) = tokio::sync::mpsc::unbounded_channel();
    let mut m = Monde::nouveau(s.clone(), vers, Guildes::nouvelles(vec![], 1)).unwrap();
    m.monstres = Monstres::vides(&s.carte, &s.regles);
    let (mut lus, mut numero) = (vec![], 0);
    let mut lien = || { numero += 1; let (sortie, lu) = tokio::sync::mpsc::channel(4000); lus.push(lu); Lien { numero, sortie, couper: Default::default() } };
    let persos = v["persos"].as_array().unwrap();
    for p in persos { m.entrer(serde_json::from_value(p.clone()).unwrap(), "fr".into(), lien()) }
    let mut deja: Vec<usize> = m.joueurs.iter().map(|j| j.dits().len()).collect();
    let mut attendus: Vec<Value> = vec![Value::Null; persos.len()];
    let ordres = v["ordres"].as_array().unwrap();
    for (rang, x) in ordres.iter().enumerate() {
        let (o, qui) = (&x["o"], n(&x["qui"], 0.0) as usize);
        let k = t(&o["k"]);
        let ou = |m: &Monde, q: usize| m.joueurs.iter().position(|j| j.perso.id == format!("g{q}")).unwrap();
        m.temps = n(&x["temps"], 0.0);
        placer(&mut m, x);
        let i = ou(&m, qui);
        let en_route: Vec<(bool, Point)> = m.joueurs.iter().map(|j| (j.retour > 0.0 || j.depart > 0.0, j.moi.pos)).collect();
        if let Some(or) = o.get("_or") { m.joueurs[i].perso.or = n(or, 0.0) as i64 }
        let mut sortie = Sortie::default();
        match k {
            "_rien" => {}
            "_ko" => { let j = &mut m.joueurs[i].moi; j.mort = x["ko"] == true; j.vie = if j.mort { 0.0 } else { j.vie_max } }
            "_don" => { let p = &mut m.joueurs[i].perso; p.or = n(&x["or"], 0.0) as i64; p.autres.insert("metiers".into(), x["metiers"].clone()); }
            "_oublier" => m.demande.oublier_un_peu(),
            "_blesser" => if let Some(t) = &mut m.joueurs[i].transport { t.moi.vie = t.moi.vie_max * n(&x["part"], 0.0) },
            "_attendre" => { m.temps = n(&x["temps2"], 0.0); m.avec(|scene, l| for q in 0..l.len() { let i = l.iter().position(|j| j.perso.id == format!("g{q}")).unwrap(); l[i].attendre_les_parchemins(scene, &mut sortie) }) }
            "_bandits" => m.avec(|scene, l| l[i].attirer_des_bandits(scene, &mut sortie)),
            "_depart" => {
                let moi = (m.joueurs[i].moi.pos, m.joueurs[i].moi.vie, m.joueurs[i].moi.mort);
                let numero = m.joueurs[i].lien.numero;
                m.obeir(Ordre::Sortir(numero));
                let mut garde = None;
                while let Ok(d) = registre.try_recv() { if let Demande::Sauver(l, _) = d { garde = l.into_iter().map(|g| g.perso).find(|p| p.id == format!("g{qui}")).or(garde) } }
                m.entrer(Box::new(garde.expect("sauvegarde")), "fr".into(), lien());
                let j = ou(&m, qui);
                (m.joueurs[j].moi.pos, m.joueurs[j].moi.vie, m.joueurs[j].moi.mort) = moi;
                deja[qui] = 0;
            }
            "_coup" => {
                let mut tirages = x["tirages"].as_array().unwrap().iter();
                let mut h = || n(tirages.next().expect("trop de tirages"), 0.0);
                let (sur, convoi) = (ou(&m, n(&x["sur"][0], 0.0) as usize), x["sur"][1] == true);
                m.avec(|scene, l| {
                    let lui = &mut l[sur];
                    let c = if convoi { &mut lui.transport.as_mut().expect("transport").moi } else { &mut lui.moi };
                    if let Some(vie) = x.get("vie") { c.vie = n(vie, 0.0) }
                    let id = c.id;
                    l[i].frapper(scene, id, n(&x["coup"][0], 0.0), n(&x["coup"][1], 0.0), n(&x["coup"][2], 0.0), Element::lire(t(&x["coup"][3])), &mut sortie);
                    while !sortie.vers_joueurs.is_empty() { for (id, v) in std::mem::take(&mut sortie.vers_joueurs) { l.iter_mut().find(|j| j.moi.id == id).unwrap().recevoir(scene, v, &mut sortie, &mut h) } }
                });
            }
            "_caisses" | "_ramasser" => {
                let mut premiere = 0;
                for (q, y) in x["objets"].as_array().unwrap().iter().enumerate() {
                    let tombe = Tombe { objet: serde_json::from_value(y[0].clone()).unwrap(), pos: Point::new(n(&y[2], 0.0) as f32, n(&y[3], 0.0) as f32), pour: t(&y[1]).into() };
                    let temps = m.temps;
                    let mut sol = std::mem::take(&mut m.sol);
                    sol.tomber(c, r, tombe, temps, &m.numeros);
                    if q == 0 { premiere = sol.tout().next().unwrap().id }
                    m.sol = sol;
                }
                let foule = Foule::new(c, m.joueurs.iter().map(|j| j.vu(c, r, m.temps)).collect());
                m.donner(&foule, i, premiere, x["familier"] == true, &mut sortie);
                sortie.chutes.extend(std::mem::take(&mut m.sol).tout().map(|x| Tombe { objet: x.objet.clone(), pos: x.pos, pour: x.pour.clone() }));
            }
            _ => {
                let mut o = o.clone();
                if let Some(but) = o.get("t").and_then(|b| b.as_str()).filter(|_| k == "attack") {
                    let (q, quoi) = but.split_once(' ').unwrap();
                    let j = &m.joueurs[ou(&m, q.parse().unwrap())];
                    o["t"] = if quoi == "transport" { j.transport.as_ref().expect("transport").moi.id } else { j.moi.id }.into();
                }
                let o = V::from(&o);
                if crate::groupes::a_plusieurs(&o) { m.a_plusieurs(i, &o, &mut sortie) } else { m.avec(|scene, l| l[i].obeir(scene, &o, &mut sortie)) }
            }
        }
        // Ce qu'un joueur dit à un autre (détruit, bandits).
        for (id, v) in std::mem::take(&mut sortie.vers_joueurs) { let VersJoueur::Dire { texte, genre } = v else { unreachable!() }; let (i, temps) = (m.rang(id).unwrap(), m.temps); m.joueurs[i].dire(&texte, genre, temps) }
        memes_effets(&sortie.effets, &x["effets"]).map_err(|e| format!("n° {rang} {o} : {e}"))?;
        let mut a: Vec<String> = sortie.chutes.iter().map(|x| format!("{} {} {:?} {:?} {}", x.objet.id, x.objet.q, x.objet.autres.get("de").map(t), x.objet.autres.get("paye").map(|x| n(x, 0.0)), x.pour)).collect();
        let mut b: Vec<String> = x["chutes"].as_array().unwrap().iter().map(|x| format!("{} {} {:?} {:?} {}", t(&x[0]["id"]), n(&x[0]["q"], 0.0), x[0].get("de").map(t), x[0].get("paye").map(|x| n(x, 0.0)), t(&x[1]))).collect();
        a.sort();
        b.sort();
        if a != b { return Err(format!("n° {rang} {o} : par terre {a:?} au lieu de {b:?}")) }
        // Leur place est tirée au hasard ; un bandit qui n'en trouve aucune ne vient pas. Leur nombre voulu est dans ce que dit le joueur.
        let mut a: Vec<&str> = sortie.naissances.iter().map(|x| r.c.especes.get_index(x.espece).unwrap().0.as_str()).collect();
        let mut b: Vec<&str> = x["bandits"].as_array().unwrap().iter().map(t).collect();
        a.dedup();
        b.dedup();
        if a != b { return Err(format!("n° {rang} {o} : bandits {a:?} au lieu de {}", x["bandits"])) }
        // Celui qu'on attaquait n'est plus là : Godot l'oublie tout de suite, ici c'est au pas suivant.
        let parti = |j: &Joueur| { let (route, avant) = en_route[ou(&m, j.perso.id[1..].parse().unwrap())]; k == "_attendre" && route && j.moi.pos.loin(avant) > 0.0 };
        let debout: Vec<_> = m.joueurs.iter().filter(|j| !parti(j)).flat_map(|j| [(!j.moi.mort).then_some(j.moi.id), j.transport.as_ref().map(|t| t.moi.id)]).flatten().collect();
        for j in &mut m.joueurs { if let But::Attaquer(id) = j.but && !debout.contains(&id) { j.but = But::Rien } }
        for q in 0..persos.len() {
            let i = ou(&m, q);
            m.joueurs[i].pres_du_receleur = m.pnjs.a_cote(c, m.joueurs[i].moi.pos, |p| p.receleur).is_some();
            let mut f = fiche(&m, &m.joueurs[i], deja[q]);
            deja[q] = m.joueurs[i].dits().len();
            if let Some(a) = x["fiches"].get(q.to_string()) { attendus[q] = a.clone() }
            if k == "_attendre" {   // en ville, on arrive au hasard sur la place
                let ou = |x: &Value| Point::new(n(&x["nombres"][3], 0.0) as f32, n(&x["nombres"][4], 0.0) as f32);
                if ou(&f).loin(ou(&attendus[q])) < 150.0 { for i in 3..5 { f["nombres"][i] = attendus[q]["nombres"][i].clone() } }
            }
            for l in [&mut f, &mut attendus[q]] { l["dits"].as_array_mut().unwrap().sort_by_key(Value::to_string) }
            if let Some(d) = difference(&f, &attendus[q]) { return Err(format!("n° {rang}, joueur {qui} {o} {} : chez {q}, {d}", x.get("sur").unwrap_or(&Value::Null))) }
        }
    }
    Ok(ordres.len())
}

#[test]
fn memes_convois() {
    let l: Vec<Value> = (1..=4).filter_map(|i| lire(&format!("convois_{i}.json"))).collect();
    let faits: Vec<_> = l.par_iter().map(rejouer).collect();
    println!("{} ordres de métiers et de convois", faits.iter().flatten().sum::<usize>());
    bilan("Suites de convois", l.len(), faits.into_iter().filter_map(Result::err).collect());
}

// ------------------------------------------------------------ rien de perdu, rien de copié

/// Des marchands, des voleurs et des chasseurs se battent autour de leurs transports, rangent leurs affaires chez leur familier, sortent et rangent
/// leurs transports, pendant que des connexions se coupent. Aucune pièce ne se perd ni ne se copie, et il n'y a jamais une caisse ou un transport de plus,
/// ni dans le monde, ni dans la base seule (ce qui resterait si le serveur s'arrêtait net).
#[test]
fn rien_de_perdu_dans_les_convois() {
    const JOUEURS: usize = 20;
    let s = socle();
    let (r, mut h) = (&s.regles, StdRng::seed_from_u64(12));
    let (vers, mut registre) = tokio::sync::mpsc::unbounded_channel();
    let mut m = Monde::nouveau(s.clone(), vers, Guildes::nouvelles(vec![], 1)).unwrap();
    m.monstres = Monstres::vides(&s.carte, r);
    let mut ici = r.place("guilde_1").unwrap();
    while m.villes[0].contient(ici.plus(Point::new(400.0, 0.0), 1.0)) { ici.x -= 320.0 }
    let pieces: Vec<&String> = r.section("objets").as_object().unwrap().iter().filter(|(_, d)| crate::objets::est_une_piece(d)).map(|(k, _)| k).collect();
    let (mut lus, mut base) = (vec![], Base::default());
    let lien = |numero: u64, lus: &mut Vec<_>| { let (sortie, lu) = tokio::sync::mpsc::channel(4000); lus.push(lu); Lien { numero, sortie, couper: Default::default() } };
    let mut marque = 0;
    for i in 0..JOUEURS {
        let mut p = Perso::nouveau(r, format!("p{i}"), "u1".into(), &format!("Joueur {i}"), "");
        let metier = ["marchand", "voleur", "chasseur", "voleur"][i % 4];
        (p.niveau, p.force, p.pos) = (50, 200, vec![ici.x as f64, ici.y as f64]);
        for (k, v) in [("metier", json!(metier)), ("metiers", json!({ metier: 3_000_000 })), ("tenue", true.into()), ("familier", "fouineur".into()), ("fam_garde", true.into())] { p.autres.insert(k.into(), v); }
        p.inv.fill(None);
        for case in 0..h.random_range(5..r.places_du_sac() - 5) {
            let mut o = match h.random_range(0..4) { 0 => Objet::simple(&format!("carte_transport_{}", h.random_range(1..5)), 1), 1 | 2 => Objet::simple(pieces[h.random_range(0..pieces.len())], 1), _ => Objet::simple(["gelee", "potion_vie_1"][h.random_range(0..2)], h.random_range(1..60)) };
            (marque, o.uid, p.uid) = (marque + 1, p.uid, p.uid + 1);
            if crate::objets::est_une_piece(r.objet(&o.id)) { o.autres.insert("marque".into(), marque.into()); }
            p.inv[case] = Some(o);
        }
        if metier != "chasseur" { p.transport = Some(Convoi { genre: "transport_1".into(), vie: -1.0, cargo: [("m_tapis".to_string(), 12), ("m_epices".to_string(), 7)].into_iter().collect() }) }
        base.persos.insert(p.id.clone(), p.clone());
        m.entrer(Box::new(p), "fr".into(), lien(i as u64, &mut lus));
    }
    // Les objets d'abord (une carte sortie compte comme une carte), puis les caisses et les transports.
    let peser = |l: &[&Perso], par_terre: i64, quand: &str| {
        let (or, mut objets) = compter(l.iter().copied(), [].iter(), quand);
        let mut cartes = 0;
        objets.retain(|id, q| if id.starts_with("carte_") { cartes += *q; false } else { true });
        let convois = || l.iter().filter_map(|p| p.transport.as_ref());
        ((or, objets), convois().flat_map(|x| x.cargo.values()).sum::<i64>() + par_terre, cartes + convois().count() as i64)
    };
    let avant = peser(&base.persos.values().collect::<Vec<_>>(), 0, "au début");
    let (mut numero, mut coupures, mut detruits, mut ko, mut reprises, mut caisses, mut cartes) = (JOUEURS as u64, 0, 0, 0, 0, avant.1, avant.2);
    for pas in 0..2500 {
        for j in &mut m.joueurs {
            j.moi.pos = ici.plus(Point::new(h.random_range(-60.0..60.0), h.random_range(-60.0..60.0)), 1.0);
            if let Some(t) = &mut j.transport { t.moi.pos = j.moi.pos; t.moi.vie = t.moi.vie.min(150.0) }
            (j.protege, j.moi.combat_a, j.moi.vie) = (0.0, j.moi.combat_a - 4.0, j.moi.vie.min(50.0));
            if j.moi.mort { ko += 1; j.recus.push(dico! { "k" => "respawn" }) }
        }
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
            let autre = &m.joueurs[h.random_range(0..m.joueurs.len())];
            let cible = autre.transport.as_ref().map_or(autre.moi.id, |t| if h.random_range(0..3) > 0 { t.moi.id } else { autre.moi.id });
            let caisse = m.sol().tout().nth(h.random_range(0..4)).map(|x| x.id);
            let j = m.joueur(&id).unwrap();
            let (sien, carte) = (j.lien.numero, j.perso.inv.iter().position(|o| o.as_ref().is_some_and(|o| o.id.starts_with("carte_"))));
            let mut x = |n: i64| h.random_range(-1..n);
            let (a, b, q) = (x(36), x(31), x(4));
            let o = match x(40) {
                0 | 1 => dico! { "k" => "pet_put", "i" => a, "to" => b, "n" => q },
                2 | 3 => dico! { "k" => "pet_take", "i" => b, "to" => a, "n" => q },
                4 => dico! { "k" => "pet_move", "a" => b, "b" => x(31) },
                5 => dico! { "k" => "pet_split", "i" => b, "n" => q },
                6 => dico! { "k" => "inv_move", "a" => a, "b" => x(36) },
                7 => dico! { "k" => "equip", "i" => a },
                8 if carte.is_some() => dico! { "k" => "use", "i" => carte.unwrap() as i64 },
                9 => dico! { "k" => "cart_dismiss" },
                10..=12 => dico! { "k" => "attack", "t" => cible },
                13..=15 if caisse.is_some() => dico! { "k" => "pickup", "t" => caisse.unwrap() },
                _ => continue,
            };
            m.obeir(Ordre::Commande(sien, o));
            if h.random_range(0..400) == 0 { m.obeir(Ordre::Sortir(sien)); coupures += 1 }
        }
        let quand = format!("pas {pas}");
        let mut ecrire = |base: &mut Base| while let Ok(d) = registre.try_recv() { if let Demande::Sauver(l, g) = d {
            for x in &l { detruits += x.journal.iter().filter(|j| j.contains("perdu")).count(); reprises += x.journal.iter().filter(|j| j.contains("charg")).count() }
            base.recevoir(l, g);
            let b = peser(&base.persos.values().collect::<Vec<_>>(), 0, &quand);
            assert!(b.1 <= avant.1 && b.2 <= avant.2, "{quand} : {} caisses et {} transports dans la base, {} et {} au début", b.1, b.2, avant.1, avant.2);
        } };
        ecrire(&mut base);
        m.avancer();
        for lu in &mut lus { while lu.try_recv().is_ok() {} }
        ecrire(&mut base);
        let partis: Vec<&Perso> = base.persos.values().filter(|p| m.joueur_vu(&p.id).is_none()).collect();
        let sol = m.sol().tout().map(|x| { assert!(x.objet.id.starts_with("m_"), "{} est tombé", x.objet.id); x.objet.q }).sum();
        let monde = peser(&m.joueurs.iter().map(|j| &*j.perso).chain(partis).collect::<Vec<_>>(), sol, &quand);
        assert_eq!(monde.0, avant.0, "{quand} : le monde");
        assert!(monde.1 <= caisses && monde.2 <= cartes, "{quand} : {} caisses, {} transports, {caisses} et {cartes} avant", monde.1, monde.2);
        (caisses, cartes) = (monde.1, monde.2);
        assert_eq!(peser(&base.persos.values().collect::<Vec<_>>(), 0, &quand).0, avant.0, "{quand} : les objets de la base");
    }
    println!("2500 pas, {JOUEURS} joueurs, {coupures} coupures, {ko} pas à terre, {detruits} piles de caisses perdues, {reprises} reprises, {} caisses puis {caisses}, {} transports puis {cartes} : rien de copié", avant.1, avant.2);
    assert!(coupures > 20 && detruits > 8 && reprises > 10 && ko > 100);
}

// ------------------------------------------------------------ un convoi sur la route

/// Un marchand assis sur son transport traverse le monde, de la première ville à celle du centre, avec un chasseur qui bat les bandits.
#[test]
fn un_convoi_traverse_le_monde() {
    let s = socle();
    let r = &s.regles;
    let (vers, mut registre) = tokio::sync::mpsc::unbounded_channel();
    let mut m = Monde::nouveau(s.clone(), vers, Guildes::nouvelles(vec![], 1)).unwrap();
    let ici = r.place("comptoir_1").unwrap();
    let mut lus = vec![];
    for (i, metier) in ["marchand", "chasseur"].into_iter().enumerate() {
        let mut p = Perso::nouveau(r, format!("p{i}"), "u1".into(), metier, "");
        (p.niveau, p.force, p.or, p.pos) = (60, 400, 1_000_000, vec![ici.x as f64, ici.y as f64 + 24.0]);
        for (k, v) in [("metier", json!(metier)), ("metiers", json!({ metier: 1_000_000 })), ("tenue", true.into())] { p.autres.insert(k.into(), v); }
        p.inv[0] = Some(Objet { uid: 900, ..Objet::simple("carte_transport_2", 1) });
        let (sortie, lu) = tokio::sync::mpsc::channel(4000);
        lus.push(lu);
        m.entrer(Box::new(p), "fr".into(), Lien { numero: i as u64, sortie, couper: Default::default() });
    }
    for j in &mut m.joueurs { j.moi.pos = ici.plus(Point::new(0.0, 24.0), 1.0) }
    let chasseur = m.joueurs[1].moi.id;
    for (qui, o) in [(0, dico! { "k" => "party_invite", "t" => chasseur }), (1, dico! { "k" => "party_accept" })] { m.obeir(Ordre::Commande(qui, o)); m.avancer() }
    let caisse = r.section("objets").as_object().unwrap().iter().filter(|(_, d)| d["type"] == "marchandise" && d["ville"] == "ville_1").max_by_key(|(_, d)| n(&d["prix"], 0.0) as i64).unwrap().0;
    for o in [dico! { "k" => "use", "i" => 0 }, dico! { "k" => "goods_buy", "g" => caisse, "n" => 100 }, dico! { "k" => "cart_ride" }] { m.obeir(Ordre::Commande(0, o)); m.avancer(); m.avancer() }
    assert_eq!((m.joueurs[0].caisses(), m.joueurs[0].assis()), (35, true), "{}", dits(&m.joueurs[0], 0));
    let (but, prix) = (r.place("comptoir_5").unwrap().plus(Point::new(0.0, 24.0), 1.0), m.joueurs[0].perso.or);
    let (mut secteurs, mut embuscades, mut battus, mut avant, mut pas) = (std::collections::HashSet::new(), 0, 0, vec![], 0);
    while m.joueurs[0].moi.pos.loin(but) > 40.0 {
        pas += 1;
        assert!(pas < 20_000, "jamais arrivé : {:?}", m.joueurs[0].moi.pos);
        for j in &mut m.joueurs { (j.moi.vie, j.moi.etats) = (j.moi.vie_max, Default::default()); if let Some(t) = &mut j.transport { t.moi.vie = t.moi.vie_max } }
        let ou = m.joueurs[0].moi.pos;
        if m.joueurs[0].but == But::Rien { m.obeir(Ordre::Commande(0, dico! { "k" => "move", "x" => but.x as f64, "y" => but.y as f64 })) }
        let bandits: Vec<_> = m.monstres.autour(&s.carte, ou).filter(|x| x.est_un_bandit()).map(|x| (x.moi.id, x.moi.mort)).collect();
        embuscades += (avant.is_empty() && !bandits.is_empty()) as usize;
        battus += bandits.iter().filter(|(id, mort)| *mort && avant.contains(&(*id, false))).count();
        if pas % 5 == 0 {
            // Le chasseur suit, et frappe fort : c'est la route qu'on essaie.
            let o = match bandits.iter().find(|x| !x.1) { Some((id, _)) => dico! { "k" => "attack", "t" => *id }, None => dico! { "k" => "move", "x" => ou.x as f64, "y" => ou.y as f64 } };
            m.obeir(Ordre::Commande(1, o));
            if m.joueurs[1].moi.pos.loin(ou) > 600.0 { m.joueurs[1].moi.pos = ou }
            m.joueurs[1].valeurs.phys = 1e6;
        }
        avant = bandits;
        m.avancer();
        for lu in &mut lus { while lu.try_recv().is_ok() {} }
        while registre.try_recv().is_ok() {}
        let j = &m.joueurs[0];
        assert!(j.assis() && j.transport.as_ref().unwrap().moi.pos.loin(j.moi.pos) < 2.0, "le transport n'est plus là");
        secteurs.insert(crate::chemin::secteur_de(&s.carte, j.moi.pos));
    }
    m.joueurs[1].moi.pos = but;
    let (or, points) = (m.joueurs[1].perso.or, m.joueurs[1].points_de_metier());
    m.obeir(Ordre::Commande(0, dico! { "k" => "goods_sell" }));
    m.avancer();
    let (gain, part) = (m.joueurs[0].perso.or - prix, m.joueurs[1].perso.or - or);
    println!("{} secteurs en {} minutes, {embuscades} embuscades, {battus} bandits battus, {gain} or, {part} pour le chasseur", secteurs.len(), pas / 600);
    assert!(secteurs.len() > 60 && embuscades > 3 && battus > 5 && gain > 0 && part > 0 && points > 1_000_000 && m.joueurs[0].caisses() == 0);
}
