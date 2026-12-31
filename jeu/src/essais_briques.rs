//! Les programmes : ceux que Godot a fait tourner au hasard, et ceux des vrais personnages (godot/verifier_briques.gd), refaits ici pas à pas.
use crate::{catalogue::Variante, chemin::Point, combat::{Etat, Quoi}, essais::{bilan, socle}, essais_quetes::{difference, dits, lire}, guildes::Guildes, joueur::{But, Joueur}, monstres::{Monstre, Monstres}, monde::{Lien, Monde, Sortie, VersJoueur}, perso::Objet, regles::{n, t}, sol::Tombe, vue::Id};
use commun::{dico, variant::V};
use rayon::prelude::*;
use serde_json::{Map, Value, json};

fn point(x: &Value, y: &Value) -> Point { Point::new(n(x, 0.0) as f32, n(y, 0.0) as f32) }
fn id(x: &Value) -> Id { n(x, 0.0) as Id }
fn sac(l: &[Option<Objet>]) -> String { l.iter().map(|o| o.as_ref().map_or("- ".into(), |o| format!("{}.{}.{} ", o.id, o.q, o.uid))).collect() }
fn arrondi(x: f64, pas: f64) -> f64 { (x / pas).round() * pas }

fn fiche(m: &Monde, j: &Joueur, deja: usize) -> Map<String, Value> {
    let (r, p) = (&m.s.regles, &j.perso);
    let but = match &j.but {
        But::Rien => json!(["idle", 0]), But::Aller(p) => json!(["move", [arrondi(p.x as f64, 0.01), arrondi(p.y as f64, 0.01)]]), But::Suivre(x) => json!(["follow", x]), But::Attaquer(x) => json!(["attack", x]),
        But::Ramasser(x) => json!(["pickup", x]), But::Parler(x) => json!(["talk", m.pnjs.get(*x).map_or("?", |p| p.qui.as_str())]), But::Monter => json!(["ride", 0]),
        But::Lancer { s, cible, .. } => json!(["skill", cible, r.c.competences.get_index(*s).unwrap().0]),
    };
    let vues: Vec<(&str, V)> = j.vues_du_programme().into();
    let vue = |k: &str| vues.iter().find(|x| x.0 == k).unwrap().1.json();
    let mut dbg = vue("dbg");
    if j.atelier.ctx.is_none() { dbg = Value::Null } else { dbg.as_object_mut().unwrap().shift_remove("key"); }
    let autre = |k: &str| p.autres.get(k).cloned().unwrap_or(json!({}));
    let f = json!({ "dits": dits(j, deja), "prog": j.du_programme && !matches!(j.but, But::Rien), "but": but, "boutons": vue("boutons"), "tri": j.atelier.tri, "bilan": j.atelier.bilan.as_ref().map(|b| json!(b.n)).unwrap_or(json!({})), "dbg": dbg, "pas": vue("debug"),
        "sac": sac(&p.inv), "fam": if j.familier.is_some() { sac(p.fam_sac.as_deref().unwrap_or(&[])) } else { String::new() }, "eq": p.eq.values().map(|o| o.uid).collect::<Vec<_>>(),
        "nombres": [json!(p.or), json!(p.sp), json!(p.points), json!(p.force), json!(p.intelligence), json!(arrondi(j.moi.vie, 0.001)), json!(arrondi(j.mana, 0.001)), json!(j.retour), json!(j.depart)], "memoire": autre("memoire"), "dit": j.bulle.0, "garde": p.autres.get("fam_garde").is_some_and(|x| *x == true), "familier": p.texte("familier"),
        "tenue": j.en_tenue().is_some(), "convoi": j.transport.is_some(), "savoir": [p.maitrises, p.competences], "sol": m.sol().tout().count() });
    let Value::Object(f) = f else { unreachable!() };
    f
}

/// Une partie : trois joueurs, des monstres, des objets par terre, et le programme du premier. Rend ce qui n'est pas pareil.
fn rejouer(v: &Value) -> Result<(), String> {
    let s = socle();
    let r = &s.regles;
    let (vers, _registre) = tokio::sync::mpsc::unbounded_channel();
    let mut m = Monde::nouveau(s.clone(), vers, Guildes::nouvelles(vec![], 1)).unwrap();
    m.monstres = Monstres::vides(&s.carte, r);
    m.temps = n(&v["debut"], 0.0);
    let mut lus = vec![];
    for (q, x) in v["persos"].as_array().unwrap().iter().enumerate() {
        let (sortie, lu) = tokio::sync::mpsc::channel(4000);
        lus.push(lu);
        m.numeros.forcer(id(&x["id"]));
        m.entrer(serde_json::from_value(x["perso"].clone()).map_err(|e| e.to_string())?, "fr".into(), Lien { numero: q as u64 + 1, sortie, couper: Default::default() });
        let j = m.joueurs.last_mut().unwrap();
        (j.moi.vie, j.mana) = (n(&x["vie"], 0.0), n(&x["mana"], 0.0));
        if let Some(f) = &mut j.familier { f.moi.id = id(&x["pet"]) }
        if let Some(f) = &mut j.transport { f.moi.id = id(&x["cart"]) }
    }
    if v["groupe"] == true { for q in 1..3 { for (i, o) in [(0, dico! { "k" => "party_invite", "t" => m.joueurs[q].moi.id }), (q, dico! { "k" => "party_accept" })] { m.a_plusieurs(i, &o, &mut Sortie::default()) } } }
    for x in v["monstres"].as_array().unwrap() {
        let espece = r.c.especes.get_index_of(t(&x[1])).unwrap();
        let ici = point(&x[2], &x[3]);
        let mut b = if id(&x[6]) != 0 { Monstre::bandit(&r.c, espece, Variante::Normal, id(&x[0]), ici, id(&x[6]), 1e9) } else { Monstre::de_quete(&r.c, espece, Variante::Normal, id(&x[0]), ici, ici, 0) };
        (b.nom, b.moi.vie, b.moi.vie_max, b.moi.mort) = (r.c.especes[espece].label.clone(), n(&x[4], 0.0), 100.0, x[5] == true);
        m.monstres.poser(&s.carte, b);
    }
    let mut sol = std::mem::take(&mut m.sol);
    for x in v["chutes"].as_array().unwrap() {
        m.numeros.forcer(id(&x[0]));
        let ne = sol.tomber(&s.carte, r, Tombe { objet: serde_json::from_value(x[1].clone()).unwrap(), pos: point(&x[3], &x[4]), pour: t(&x[2]).into() }, m.temps, &m.numeros);
        if ne != id(&x[0]) { return Err(format!("numéro d'un objet : {ne} au lieu de {}", x[0])) }
    }
    m.sol = sol;
    let mut deja = m.joueurs[0].dits().len();
    let mut attendu = Map::new();
    for (rang, x) in v["pas"].as_array().unwrap().iter().enumerate() {
        let g = x.get("g").and_then(Value::as_array).cloned().unwrap_or_default();
        let (mut sortie, mut soins) = (Sortie::default(), 0);
        let avant = m.temps;
        crate::objets::DES.set(Some(crate::objets::Godot::new(n(&x["graine"], 0.0) as u64)));
        if rang == 0 { m.avec(|scene, l| { l[0].atelier.temps = avant; l[0].charger_le_programme(scene) }) }
        else {
            let quoi = g.first().map_or("", t);
            m.joueurs[0].atelier.temps = avant;
            match quoi {
                "fini" => { let j = &mut m.joueurs[0]; j.vouloir(But::Rien); j.retour = 0.0 }
                "place" => m.joueurs[0].moi.pos = point(&g[1], &g[2]),
                "vie" => { let j = &mut m.joueurs[id(&g[1]) as usize]; (j.moi.vie, j.mana) = (n(&g[2], 0.0), n(&g[3], 0.0)) }
                "signal" => m.joueurs[0].signaler(t(&g[1]), Some(id(&g[2])).filter(|x| *x != 0)),
                "ordre" => m.avec(|scene, l| l[0].obeir(scene, &V::from(&g[1]), &mut sortie)),
                "ko" => { let j = &mut m.joueurs[0]; j.moi.mort = g[1] == true; j.moi.vie = if j.moi.mort { 0.0 } else { j.moi.vie_max }; if j.moi.mort { j.vouloir(But::Rien) } }
                "coup" => {
                    let j = &mut m.joueurs[id(&g[1]) as usize];
                    if g[2] == true { if let Some(c) = &mut j.transport { c.coups_de.noter(id(&g[3]), avant) } }
                    else { j.coups_de.noter(id(&g[3]), avant); if id(&g[1]) == 0 { (j.attaque_a, j.moi.combat_a) = (avant, avant) } }
                }
                "etat" => m.joueurs[id(&g[1]) as usize].moi.etats.poser(Etat { quoi: Quoi::lire(t(&g[2])).ok_or(format!("état {}", g[2]))?, valeur: n(&g[3], 0.0), fin: avant + 20.0, de: 0, niveau: 1, element: None, don: None }),
                "mort" => m.monstres.pour_essai(id(&g[1])).unwrap().moi.mort = true,
                _ => {}
            }
            m.temps = n(&x["temps"], 0.0);
            let temps = m.temps;
            for j in &mut m.joueurs { j.moi.etats.0.retain(|e| crate::monde::avant(temps, e.fin)) }
            m.numeros.forcer(id(&x["suivant"]));
            m.avec(|scene, l| {
                l[0].atelier.temps = scene.temps;
                l[0].suivre_son_programme(scene, &mut sortie);
                soins = sortie.vers_joueurs.iter().filter(|x| matches!(x.1, VersJoueur::Soin(_))).count();
                for (id, v) in std::mem::take(&mut sortie.vers_joueurs) { if let Some(j) = l.iter_mut().find(|j| j.moi.id == id) { j.recevoir(scene, v, &mut sortie, &mut || 0.5) } }
            });
        }
        // Un ami est soigné juste après le tour de tous : un deuxième soin dans le même pas ne sait pas encore que le premier a servi.
        if soins > 1 { return Ok(()) }
        if let Some(o) = sortie.ordres.first() { return Err(format!("pas {rang} : ordre à plusieurs {:?}", o.1.json())) }
        // Ce qu'il jette tombe tout de suite dans Godot, un peu après ici.
        let mut sol = std::mem::take(&mut m.sol);
        for c in std::mem::take(&mut sortie.chutes) { sol.tomber(&s.carte, r, c, m.temps, &m.numeros); }
        m.sol = sol;
        for (k, y) in x["f"].as_object().unwrap() { attendu.insert(k.clone(), y.clone()); }
        let f = fiche(&m, &m.joueurs[0], deja);
        deja = m.joueurs[0].dits().len();
        m.joueurs[0].derniere_ligne = Default::default();   // verifier_briques.gd vide son journal à chaque pas
        if std::env::var("VOIR").is_ok() { println!("PAS {rang} {:.3} {} derniers {:?} | {}", m.temps, json!(g), m.joueurs[0].atelier.ctx.as_ref().map(|c| &c.derniers), json!([f["dits"], f["dbg"]["cur"], f["dbg"]["threads"], attendu["dbg"]["threads"]])) }
        // Un monstre meurt d'un sort lancé pendant ce pas : dans Godot tout de suite, ici au tour des monstres, qui n'est pas joué.
        let victoire = |l: &Value| l.as_array().is_some_and(|l| l.iter().any(|x| { let x = t(&x[0]); x.contains("jeu.xp_en_groupe") || x.contains("jeu.xp_2") }));
        if victoire(&attendu["dits"]) && !victoire(&f["dits"]) { return Ok(()) }
        for (k, y) in &attendu {
            if let Some(d) = difference(&f[k], y) { return Err(format!("pas {rang}, {} : {k} : {d}", json!(g))) }
        }
    }
    Ok(())
}

fn fichiers() -> Vec<Value> { (1..=if std::env::var("PLUS").is_ok() { 12 } else { 4 }).into_par_iter().filter_map(|i| lire(&format!("briques_{i}.json"))).collect() }

#[test]
fn memes_programmes() {
    let l = fichiers();
    if let Ok(x) = std::env::var("VOIR") { let (f, i) = x.split_once(',').unwrap(); println!("{:?}", rejouer(&l[f.parse::<usize>().unwrap() - 1]["parties"][i.parse::<usize>().unwrap()])); return }
    let parties: Vec<(usize, usize, &Value)> = l.iter().enumerate().flat_map(|(f, v)| v["parties"].as_array().unwrap().iter().enumerate().map(move |(i, x)| (f + 1, i, x))).collect();
    let faux = parties.par_iter().filter_map(|(f, i, x)| rejouer(x).err().map(|e| format!("briques_{f} n° {i}, {e}"))).collect();
    bilan("Programmes en marche", parties.len(), faux);
}

/// Un programme bizarre est nettoyé pareil, et chaque brique se dit avec les mêmes mots.
#[test]
fn meme_nettoyage() {
    let (l, s) = (fichiers(), socle());
    let (b, textes) = (&s.regles.briques, &s.regles.textes);
    let tous: Vec<&Value> = l.iter().flat_map(|v| v["textes"].as_array().unwrap()).collect();
    let faux = tous.par_iter().enumerate().filter_map(|(i, x)| {
        let propre = b.nettoyer(&x[0], textes);
        let sans_numero = |v: &Value| { let mut v = v.clone(); oublier_les_numeros(&mut v); v };
        let l = b.textes_pour_essai(&propre);
        difference(&sans_numero(&propre), &sans_numero(&x[1])).or_else(|| difference(&json!(l), &x[2])).map(|e| format!("n° {i} : {e}"))
    }).collect();
    bilan("Programmes nettoyés", tous.len(), faux);
}

/// Un bloc sans numéro en reçoit un au hasard.
fn oublier_les_numeros(v: &mut Value) {
    match v {
        Value::Array(l) => l.iter_mut().for_each(oublier_les_numeros),
        Value::Object(d) => { d.shift_remove("id"); d.values_mut().for_each(oublier_les_numeros) }
        _ => {}
    }
}

/// Un programme de chasse vit dans le vrai monde : il se bat, ramasse, boit, relève son ami, et ses quêtes avancent. Il se garde, s'efface et se reprend.
#[test]
fn un_programme_chasse_tout_seul() {
    let s = socle();
    let r = &s.regles;
    let (vers, _registre) = tokio::sync::mpsc::unbounded_channel();
    let mut m = Monde::nouveau(s.clone(), vers, Guildes::nouvelles(vec![], 1)).unwrap();
    let ici = Point::new(510.0 * 32.0, 802.0 * 32.0);
    let brique = |id: i64, t: &str, p: Value| json!({"id": id, "t": t, "p": p});
    let pile = |l: Vec<Value>| json!({"t": "stack", "id": 1, "x": 0, "y": 0, "c": l});
    let mut boucle = brique(2, "forever", json!({}));
    let mut releve = brique(3, "if", json!({"cond": {"t": "gt", "a": {"t": "g_count", "ob": "parchemin_resurrection"}, "b": "0"}}));
    releve["c"] = json!([brique(4, "g_revive_ally", json!({}))]);
    boucle["c"] = json!([releve, brique(5, "g_target_near", json!({"cq": "monstre"})), brique(6, "g_skill", json!({"sk": "coup_puissant"})), brique(7, "g_attack", json!({})), brique(8, "g_pickup", json!({"fi": "tout"}))]);
    let prog = json!([pile(vec![brique(1, "start", json!({})), boucle]), pile(vec![brique(9, "ev_hp_low", json!({"jg": "vie", "n": "60"})), brique(10, "g_use", json!({"ob": "potion_vie_1"}))]),
        pile(vec![brique(11, "ev_kill", json!({})), brique(12, "change_var", json!({"v": "compteur", "n": "1"}))])]);
    let mut lus = vec![];
    for i in 0..2 {
        let mut p = crate::perso::Perso::nouveau(r, format!("p{i}"), format!("u{i}"), "Chasseur", "");
        (p.niveau, p.force, p.pos) = (20, 400, vec![ici.x as f64, ici.y as f64]);
        p.inv[4] = Some(Objet { uid: 900, ..Objet::simple("parchemin_resurrection", 1) });
        p.inv[5] = Some(Objet { uid: 901, ..Objet::simple("potion_vie_1", 200) });
        p.maitrises.insert("epee".into(), 20);
        p.competences.insert("coup_puissant".into(), 1);
        p.quetes = serde_json::from_value(json!({"q_premier_programme": {"etat": "en_cours", "n": 0}, "q_potion_auto": {"etat": "en_cours", "n": 0}, "q_combo": {"etat": "en_cours", "n": 0}, "s1_7": {"etat": "en_cours", "n": 0}})).unwrap();
        if i == 0 { p.autres.insert("programmes".into(), json!({ "principal": prog })); }
        let (sortie, lu) = tokio::sync::mpsc::channel(9000);
        lus.push(lu);
        m.entrer(Box::new(p), "fr".into(), Lien { numero: i, sortie, couper: Default::default() });
    }
    for j in &mut m.joueurs { j.moi.pos = ici }
    let ami = &mut m.joueurs[1];
    (ami.moi.mort, ami.moi.vie) = (true, 0.0);
    m.obeir(crate::monde::Ordre::Commande(0, dico! { "k" => "equip", "i" => 0, "slot" => "arme" }));
    let (mut releve, mut pas) = (false, 0);
    let pretes = |m: &Monde| m.joueurs[0].quetes_pretes(&m.s.regles).count();
    // Sans oublier son trajet, il le reprendrait tout droit, à travers les rochers, et resterait dedans.
    let revenir = |m: &mut Monde| { let j = &mut m.joueurs[0]; j.moi.pos = ici; j.vouloir(crate::joueur::But::Rien) };
    while pretes(&m) < 4 || !releve {
        pas += 1;
        assert!(pas < 8_000, "{} quêtes prêtes, ami relevé : {releve}, {}", pretes(&m), json!(m.joueurs[0].perso.quetes));
        if m.joueurs[0].moi.mort { m.obeir(crate::monde::Ordre::Commande(0, dico! { "k" => "respawn" })); revenir(&mut m) }
        // Il chasse toujours au même endroit, sinon les monstres du coin finissent par manquer.
        if m.joueurs[0].moi.pos.loin(ici) > 2500.0 { revenir(&mut m) }
        if pas % 200 == 0 { let j = &mut m.joueurs[0]; j.moi.vie = j.moi.vie.min(j.moi.vie_max * 0.3) }
        m.avancer();
        releve |= !m.joueurs[1].moi.mort;
        if releve { m.joueurs[1].moi.vie = m.joueurs[1].moi.vie_max }
        for l in &mut lus { while l.try_recv().is_ok() {} }
    }
    let j = &m.joueurs[0];
    let compte = j.atelier.ctx.as_ref().unwrap().vars["compteur"].nombre();
    let (battus, objets) = (j.bilan("monstres", m.temps), j.bilan("objets", m.temps));
    println!("{pas} pas, {battus} monstres, {objets} objets ramassés");
    assert!(battus >= 40.0 && objets > 0.0 && compte > 20.0 && compte <= battus);
    // Garder, effacer, reprendre.
    let mut dire = |m: &mut Monde, o: V| { m.obeir(crate::monde::Ordre::Commande(0, o)); m.avancer(); m.avancer(); for l in &mut lus { while l.try_recv().is_ok() {} } };
    dire(&mut m, dico! { "k" => "prog_save", "nom" => "Ma chasse" });
    assert_eq!(m.joueurs[0].programmes_gardes, ["Ma chasse"]);
    dire(&mut m, dico! { "k" => "prog_set", "prog" => V::from(&json!([])) });
    assert!(m.joueurs[0].atelier.ctx.is_none());
    dire(&mut m, dico! { "k" => "prog_load", "nom" => "Ma chasse" });
    dire(&mut m, dico! { "k" => "prog_run", "on" => true });
    assert!(m.joueurs[0].atelier.ctx.is_some());
    dire(&mut m, dico! { "k" => "prog_del", "nom" => "Ma chasse" });
    assert!(m.joueurs[0].programmes_gardes.is_empty());
}
