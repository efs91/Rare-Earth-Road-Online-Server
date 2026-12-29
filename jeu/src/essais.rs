//! Les combats joués par Godot (godot/verifier_combats.gd), refaits ici : mêmes coups, mêmes compétences, mêmes monstres, même expérience.
use crate::{catalogue::Variante, chemin::Point, combat::{Element, Etat, Etats}, joueur::Joueur, monde::{Contexte, DT, Foule, Lien, Numeros, Scene, Socle, Sortie, VersJoueur}, monstres::{Monstres, VersMonstre}, pnj::Pnjs,
    regles::{n, t}, sol::Sol, vue::{Effet, Id}};
use commun::variant::V;
use rayon::prelude::*;
use serde_json::Value;
use std::{collections::{HashMap, HashSet}, path::Path, sync::{Arc, OnceLock}};

const MOI: Id = 10;

struct Banc { s: Arc<Socle>, detours: rayon::ThreadPool, v: Value, sol: Sol, pnjs: Pnjs, numeros: Numeros }

/// La carte et les règles, lues une seule fois pour tous les essais.
pub fn socle() -> Arc<Socle> {
    static S: OnceLock<Arc<Socle>> = OnceLock::new();
    S.get_or_init(|| Arc::new(crate::ouvrir_le_socle(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap())).clone()
}

fn banc() -> Option<&'static Banc> {
    static B: OnceLock<Option<Banc>> = OnceLock::new();
    B.get_or_init(|| {
        let ici = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let Ok(t) = std::fs::read(ici.join("target/combats.json")) else { eprintln!("target/combats.json absent : lancer verifier.bat"); return None };
        Some(Banc { s: socle(), sol: Sol::default(), pnjs: Pnjs::default(), numeros: Numeros::default(), detours: rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap(), v: serde_json::from_slice(&t).unwrap() })
    }).as_ref()
}

impl Banc {
    fn liste(&self, k: &str) -> &Vec<Value> { self.v[k].as_array().unwrap() }
    fn lieu(&self) -> Point { point(&self.v["lieu"]) }
    fn joueur(&self, perso: &Value, id: Id, pos: Point) -> Joueur {
        let r = &self.s.regles;
        let mut p: Box<crate::perso::Perso> = serde_json::from_value(perso.clone()).unwrap();
        p.mettre_a_jour(r);
        let lien = Lien { numero: 0, sortie: tokio::sync::mpsc::channel(1).0, couper: Default::default() };
        Joueur::nouveau(r, &[], id, p, pos, "fr".into(), lien)
    }
    fn cx<'a>(&'a self, foule: &'a Foule, temps: f64, pas: u64) -> Contexte<'a> { Contexte { s: &self.s, detours: &self.detours, villes: &[], foule, groupes: crate::monde::sans_groupes(), numeros: &self.numeros, temps, pas } }
}

pub fn point(v: &Value) -> Point { Point::new(n(&v[0], 0.0) as f32, n(&v[1], 0.0) as f32) }
pub fn variante(v: &Value) -> Variante { serde_json::from_value(v.clone()).unwrap() }
pub fn pres(a: f64, b: &Value, combien: f64) -> bool { (a - n(b, f64::NAN)).abs() <= combien * n(b, 0.0).abs().max(1.0) }

fn etats(l: &Value, de: Id, temps: f64) -> Etats {
    Etats(l.as_array().unwrap().iter().map(|e| {
        let mut x = Etat::new(serde_json::from_value(e[0].clone()).unwrap(), n(&e[1], 0.0), temps + n(&e[2], 0.0));
        (x.de, x.element) = (de, Element::lire(t(&e[3])));
        x
    }).collect())
}

/// Les mêmes effets, dans n'importe quel ordre.
fn memes_etats(a: &Etats, b: &Value, temps: f64) -> bool {
    let b = b.as_array().unwrap();
    a.0.len() == b.len() && b.iter().all(|e| a.0.iter().any(|x| x.quoi.nom() == e[0] && pres(x.valeur, &e[1], 1e-6) && pres(x.fin - temps, &e[2], 1e-6)))
}

pub fn memes_effets(l: &[Effet], b: &Value) -> Result<(), String> {
    let mut a: Vec<String> = l.iter().map(|e| { let V::Liste(v) = e.vue() else { unreachable!() }; format!("{} {} {:?} {:?} {}", e.texte, e.genre, v[0].ent(), v[1].ent(), v.get(7).map_or("", |s| s.liste()[0].texte())) }).collect();
    let mut b: Vec<String> = b.as_array().unwrap().iter().map(|e| format!("{} {} {:?} {:?} {}", t(&e[0]), t(&e[1]), Some(n(&e[2], 0.0) as i64), Some(n(&e[3], 0.0) as i64), t(&e[4]))).collect();
    a.sort();
    b.sort();
    if a == b { Ok(()) } else { Err(format!("{a:?} au lieu de {b:?}")) }
}

fn memes_progres(j: &Joueur, b: &Value) -> Result<(), String> {
    let p = &j.perso;
    let autre = |k: &str| p.autres.get(k).map_or(0.0, |x| n(x, 0.0));
    let stats = &p.autres["stats"];
    let a = [("niveau", p.niveau as f64), ("plus", autre("niveaux_plus")), ("xp", p.xp as f64), ("sp", p.sp as f64), ("points", p.points as f64), ("part", autre("sp_part")), ("monstres", n(&stats["monstres"], 0.0)), ("morts", n(&stats["morts"], 0.0))];
    match a.iter().find(|(k, x)| !pres(*x, &b[*k], 1e-9) && !(*k == "part" && pres(*x, &b[*k], 1e-6))) { None => Ok(()), Some((k, x)) => Err(format!("{k} : {x} au lieu de {}", b[*k])) }
}

pub fn bilan(quoi: &str, total: usize, faux: Vec<String>) {
    println!("{quoi} : {} sur {total} identiques", total - faux.len());
    assert!(faux.is_empty(), "{quoi} : {} différences\n{}", faux.len(), faux.iter().take(12).cloned().collect::<Vec<_>>().join("\n"));
}

/// Mêmes tirages au sort : mêmes esquives, blocages, critiques, dégâts au point près, états, et même victoire.
#[test]
fn memes_coups() {
    let Some(b) = banc() else { return };
    let (r, l, lieu) = (&b.s.regles, b.liste("coups"), b.lieu());
    let faux = l.par_iter().enumerate().filter_map(|(i, k)| {
        let (temps, autre) = (1000.0, MOI + 1);
        let mut j = b.joueur(&k["perso"], MOI, lieu);
        (j.moi.vie, j.moi.etats) = (n(&k["vie"], 0.0), etats(&k["etats"], MOI, temps));
        let mut monstres = Monstres::vides(&b.s.carte, r);
        let x = monstres.mettre(&b.s.carte, r, t(&k["type"]), variante(&k["variante"]), autre, lieu.plus(Point::new(60.0, 0.0), 1.0));
        (x.moi.vie, x.moi.etats) = (n(&k["vie_m"], 0.0), etats(&k["etats_m"], MOI, temps));
        let foule = Foule::new(&b.s.carte, vec![j.vu(&b.s.carte, &b.s.regles, 0.0)]);
        let mut tirages = k["tirages"].as_array().unwrap().iter();
        let mut h = || n(tirages.next().expect("trop de tirages"), 0.0);
        let mut sortie = Sortie::default();
        let coup = |i: usize| n(&k["coup"][i], 0.0);
        if k["attaque"] == true {
            let scene = Scene { cx: b.cx(&foule, temps, 1), monstres: &monstres, sol: &b.sol, pnjs: &b.pnjs };
            j.frapper(&scene, autre, coup(0), coup(1), coup(2), Element::lire(t(&k["coup"][3])), &mut sortie);
            let cx = b.cx(&foule, temps, 1);
            for (_, v) in std::mem::take(&mut sortie.vers_monstres) { monstres.modifier(autre).recevoir(&cx, &v, &mut sortie, &mut h) }
        } else {
            let x = monstres.modifier(autre);
            let v = x.valeurs(&r.c);
            if !(pres(v.phys, &k["coup"][0], 1e-9) && pres(v.mag, &k["coup"][1], 1e-9)) { return Some(format!("{i} : force du monstre")) }
            x.frapper(&b.cx(&foule, temps, 1), MOI, v.phys, v.mag, false, &mut sortie);
        }
        for (_, v) in std::mem::take(&mut sortie.vers_joueurs) { j.recevoir(&b.cx(&foule, temps, 1), v, &mut sortie, &mut h) }
        let (x, a) = (monstres.modifier(autre), &k["apres"]);
        let cheval = j.perso.autres.get("a_cheval").map_or(0.0, |c| n(&c["vie"], 0.0));
        let tout = [("vie", pres(j.moi.vie, &a["vie"], 1e-6)), ("vie du monstre", pres(x.moi.vie, &a["vie_m"], 1e-6)), ("mort", j.moi.mort == (a["mort"] == true)), ("mort du monstre", x.moi.mort == (a["mort_m"] == true)),
            ("états", j.moi.mort || memes_etats(&j.moi.etats, &a["etats"], temps)), ("états du monstre", x.moi.mort || memes_etats(&x.moi.etats, &a["etats_m"], temps)),
            ("cheval", pres(cheval, &a["cheval"], 1e-6)), ("cible", x.moi.mort || k["attaque"] != true || (x.cible == MOI) == (a["cible"] == true))];
        let faux: Vec<_> = tout.iter().filter(|(_, bon)| !bon).map(|(q, _)| *q).collect();
        let reste = memes_effets(&sortie.effets, &a["effets"]).and(memes_progres(&j, &a["progres"]));
        if faux.is_empty() && reste.is_ok() { None } else { Some(format!("{i} : {faux:?} {reste:?} ; vie {} {} ; monstre {} {}", j.moi.vie, a["vie"], x.moi.vie, a["vie_m"])) }
    }).collect();
    bilan("Coups", l.len(), faux);
}

#[test]
fn meme_experience() {
    let Some(b) = banc() else { return };
    let (r, l, lieu) = (&b.s.regles, b.liste("victoires"), b.lieu());
    let faux = l.par_iter().enumerate().filter_map(|(i, k)| {
        let mut j = b.joueur(&k["perso"], MOI, lieu);
        j.moi.vie = 5.0;
        let mut monstres = Monstres::vides(&b.s.carte, r);
        let x = monstres.mettre(&b.s.carte, r, t(&k["type"]), variante(&k["variante"]), MOI + 1, lieu);
        x.degats_de = vec![(MOI, n(&k["part"][0], 0.0)), (999, n(&k["part"][1], 0.0))];
        let foule = Foule::new(&b.s.carte, vec![j.vu(&b.s.carte, &b.s.regles, 0.0)]);
        let (cx, mut sortie) = (b.cx(&foule, 1000.0, 1), Sortie::default());
        x.mourir(&cx, MOI, false, &mut sortie);
        for (qui, v) in std::mem::take(&mut sortie.vers_joueurs) { if qui == MOI { j.recevoir(&cx, v, &mut sortie, &mut || 0.0) } }
        let mut dits: Vec<String> = j.dits().iter().map(|m| m.liste()[1].texte().to_owned()).collect();
        dits.extend(sortie.annonces.clone());
        let attendus: Vec<&str> = k["messages"].as_array().unwrap().iter().map(t).collect();
        let mut tout = memes_effets(&sortie.effets, &k["effets"]).and(memes_progres(&j, &k["apres"]));
        if dits != attendus { tout = Err(format!("{dits:?} au lieu de {attendus:?}")) }
        if !(pres(j.moi.vie, &k["vie"], 1e-9) && pres(j.moi.vie_max, &k["vie_max"], 1e-9)) { tout = Err("vie".into()) }
        j.mourir(r, 1000.0);
        tout.and(memes_progres(&j, &k["mort"]).map_err(|e| format!("après sa mort, {e}"))).err().map(|e| format!("{i} : {e}"))
    }).collect();
    bilan("Victoires et morts", l.len(), faux);
}

/// Chaque compétence, au rang 1 et au dernier, en 2D et en 3D : qui est touché, quand, avec quelle force ; mana, recharge, bonus, dessins.
#[test]
fn memes_competences() {
    let Some(b) = banc() else { return };
    let (r, c, l, lieu) = (&b.s.regles, &b.s.carte, b.liste("competences"), b.lieu());
    let faux = l.par_iter().enumerate().filter_map(|(i, k)| {
        let mut j = b.joueur(&k["perso"], MOI, lieu);
        (j.moi.vie, j.en_3d) = (n(&k["vie"], 0.0), k["3d"] == true);
        let mut lui = b.joueur(&k["ami"], MOI + 1, lieu.plus(Point::new(-50.0, 0.0), 1.0));
        lui.moi.vie = n(&k["vie_ami"], 0.0);
        let mut monstres = Monstres::vides(c, r);
        for (i, p) in k["monstres"].as_array().unwrap().iter().enumerate() { monstres.mettre(c, r, "roi_gloubi", Variante::Unique, MOI + 2 + i as Id, point(p)); }
        let (mut temps, mut pas, mana, mut t0) = (n(&k["t"], 0.0), n(&k["pas"], 0.0) as u64, j.mana, -1.0);
        let ordre = commun::dico! { "k" => "skill", "s" => t(&k["s"]), "t" => if k["sur_ami"] == true { MOI + 1 } else { MOI + 2 } };
        let (mut coups, mut vus, mut effets, mut faux) = (vec![], Vec::<(i64, String, f64, f64)>::new(), vec![], vec![]);
        for tour in 0..=45 {
            let foule = Foule::new(c, vec![j.vu(c, r, 0.0), lui.vu(c, r, 0.0)]);
            let mut sortie = Sortie::default();
            // L'ordre d'abord, puis 45 pas.
            if tour > 0 { temps += DT; pas += 1 }
            let scene = Scene { cx: b.cx(&foule, temps, pas), monstres: &monstres, sol: &b.sol, pnjs: &b.pnjs };
            if tour == 0 { j.obeir(&scene, &ordre, &mut sortie) } else { j.avancer(&scene, &mut sortie); lui.avancer(&scene, &mut sortie) }
            if t0 < 0.0 && j.mana < mana {
                t0 = temps;
                let recharge = j.recharges.first().map_or(0.0, |(_, fin)| fin - t0);
                let geste: Vec<Value> = j.geste.liste().iter().map(|x| match x { V::Ent(n) if *n != 0 => (n - MOI as i64).into(), x => x.json() }).collect();
                for (quoi, a, b) in [("mana", mana - j.mana, &k["mana"]), ("recharge", recharge, &k["recharge"]), ("attente", j.moi.attente, &k["cool"]), ("occupé", (j.moi.occupe - t0).max(0.0), &k["occupe"]), ("action", j.moi.action as i32 as f64, &k["action"])] {
                    if !pres(a, b, 1e-6) { faux.push(format!("{quoi} {a} au lieu de {b}")) }
                }
                if j.dessin != t(&k["dessin"]) || geste.len() != k["geste"].as_array().unwrap().len() || !geste.iter().zip(k["geste"].as_array().unwrap()).all(|(a, b)| a == b || a.as_f64().is_some_and(|a| pres(a, b, 1e-6))) { faux.push(format!("geste {geste:?} au lieu de {}", k["geste"])) }
            }
            for (id, v) in sortie.vers_monstres.drain(..) {
                match v {
                    VersMonstre::Coup(a) => coups.push((temps - t0, id - MOI, a.phys, a.mag, a.lent, a.element)),
                    VersMonstre::Vise(_) => {}
                    VersMonstre::Etat(e) => vus.push(((id - MOI) as i64, e.quoi.nom().into(), e.valeur, e.fin - t0)),
                }
            }
            for (_, v) in std::mem::take(&mut sortie.vers_joueurs) { lui.recevoir(&b.cx(&foule, temps, pas), v, &mut sortie, &mut || 0.0) }
            for (i, qui) in [(0, &j), (1, &lui)] {
                for e in &qui.moi.etats.0 { if !vus.iter().any(|v| v.0 == i && v.1 == e.quoi.nom()) { vus.push((i, e.quoi.nom().into(), e.valeur, e.fin - t0)) } }
            }
            effets.extend(sortie.effets.into_iter().map(|e| (temps - t0, e)));
        }
        let attendus = k["coups"].as_array().unwrap();
        if coups.len() != attendus.len() || !coups.iter().zip(attendus).all(|(a, b)| pres(a.0, &b[0], 1e-6) && a.1 as i64 == n(&b[1], -1.0) as i64 && pres(a.2, &b[2], 1e-6) && pres(a.3, &b[3], 1e-6) && pres(a.4, &b[4], 1e-6) && a.5 == Element::lire(t(&b[5]))) {
            faux.push(format!("coups {coups:?} au lieu de {}", k["coups"]));
        }
        let attendus = k["etats"].as_array().unwrap();
        if vus.len() != attendus.len() || !attendus.iter().all(|b| vus.iter().any(|a| a.0 == n(&b[0], -1.0) as i64 && a.1 == b[1] && pres(a.2, &b[2], 1e-6) && pres(a.3, &b[3], 1e-6))) { faux.push(format!("états {vus:?} au lieu de {}", k["etats"])) }
        for (i, x) in [j.moi.pos.x as f64, j.moi.pos.y as f64, j.moi.vie, lui.moi.vie].into_iter().enumerate() { if !pres(x, &k["apres"][i], 1e-6) { faux.push(format!("après [{i}] {x} au lieu de {}", k["apres"][i])) } }
        let attendus = k["effets"].as_array().unwrap();
        let mut a_nous: Vec<Vec<Value>> = effets.iter().filter(|(_, e)| e.sort.is_some() || e.genre == "heal").map(|(dt, e)| {
            let V::Liste(v) = e.vue() else { unreachable!() };
            let mut l: Vec<Value> = vec![(*dt).into(), e.texte.clone().into(), e.genre.into(), v[0].json(), v[1].json()];
            if let Some(V::Liste(s)) = v.get(7) {
                let (V::Vec2(ax, ay), V::Vec2(bx, by), V::Points(p)) = (&s[2], &s[3], &s[5]) else { unreachable!() };
                let suit = s[4].ent().filter(|x| *x != 0).map_or(-1, |x| x - MOI as i64);
                l.extend([s[0].json(), s[1].json(), (*ax as f64).into(), (*ay as f64).into(), (*bx as f64).into(), (*by as f64).into(), suit.into(), p.len().into(), e.cale.into()]);
            }
            l
        }).collect();
        let pareil = |a: &Vec<Value>, b: &Value| a.len() == b.as_array().unwrap().len() && a.iter().zip(b.as_array().unwrap()).all(|(a, b)| a == b || a.as_f64().is_some_and(|a| pres(a, b, 1e-6)));
        let mut manque = vec![];
        for b in attendus { match a_nous.iter().position(|a| pareil(a, b)) { Some(i) => { a_nous.remove(i); } None => manque.push(b) } }
        if !manque.is_empty() || !a_nous.is_empty() { faux.push(format!("effets en trop {a_nous:?}, en moins {manque:?}")) }
        (!faux.is_empty()).then(|| format!("{i} {} 3D {} : {}", k["s"], k["3d"], faux.join(" ; ")))
    }).collect();
    bilan("Compétences", l.len(), faux);
}

/// Chaque monstre : ses coups et leur rythme en 2D et en 3D, s'il voit le joueur, sa course, et son retour chez lui.
#[test]
fn memes_monstres() {
    let Some(b) = banc() else { return };
    let (r, c, l, lieu) = (&b.s.regles, &b.s.carte, b.liste("monstres"), b.lieu());
    let faux = l.par_iter().enumerate().filter_map(|(i, k)| {
        let (id, espece, var) = (MOI + 1, t(&k["type"]), variante(&k["variante"]));
        let e = &r.c.especes[espece];
        let mut faux = vec![];
        for (en_3d, ou, quand) in [(false, "coups", "t"), (true, "coups_3d", "t_3d")] {
            let mut j = b.joueur(&k["perso"], MOI, lieu);
            j.en_3d = en_3d;
            let mut monstres = Monstres::vides(c, r);
            let (debut, mut coups) = (n(&k[quand], 0.0), vec![]);
            let x = monstres.mettre(c, r, espece, var, id, lieu.plus(Point::new((e.portee as f32 + 14.0) * 0.9, 0.0), 1.0));
            x.cible = MOI;
            if i % 2 == 0 { x.moi.etats.poser(Etat::new(crate::combat::Quoi::Vitesse, -0.4, debut + 100.0)) }
            let mut temps = debut;
            for pas in 1..=60 { temps += DT; for v in tour(b, &mut monstres, &j, temps, pas) { if let VersJoueur::Coup(a) = v { coups.push((temps - debut, a.phys, a.mag)) } } }
            let attendus = k[ou].as_array().unwrap();
            if coups.len() != attendus.len() || !coups.iter().zip(attendus).all(|(a, b)| pres(a.0, &b[0], 1e-6) && pres(a.1, &b[1], 1e-6) && pres(a.2, &b[2], 1e-6)) { faux.push(format!("{ou} {coups:?} au lieu de {}", k[ou])) }
        }
        let j = b.joueur(&k["perso"], MOI, lieu);
        for (part, voit) in [0.9, 1.1].into_iter().zip(k["voit"].as_array().unwrap()) {
            let mut monstres = Monstres::vides(c, r);
            monstres.mettre(c, r, espece, var, id, lieu.plus(Point::new(0.0, e.detection * part + 1.0), 1.0));
            tour(b, &mut monstres, &j, 10.0, 100);
            if (monstres.modifier(id).cible == MOI) != (*voit == true) { faux.push(format!("voit à {part}")) }
        }
        let mut monstres = Monstres::vides(c, r);
        monstres.mettre(c, r, espece, var, id, lieu.plus(Point::new(-390.0, 170.0), 1.0)).cible = MOI;
        let mut places = vec![];
        for pas in 1..=130 {
            tour(b, &mut monstres, &j, pas as f64 * DT, pas);
            let x = monstres.modifier(id);
            if pas % 5 == 0 { places.push([x.moi.pos.x as f64, x.moi.pos.y as f64, if pas <= 30 { x.moi.face } else { x.moi.vie }]) }
            if pas == 30 { (x.maison, x.moi.vie, x.degats_de) = (x.moi.pos.plus(Point::new(530.0, 0.0), 1.0), x.moi.vie_max * 0.4, vec![(MOI, 5.0)]) }
        }
        let x = monstres.modifier(id);
        if (x.degats_de.is_empty(), x.cible == MOI) != (k["fini"][0] == true, k["fini"][1] == true) { faux.push(format!("retour {:?} {}", x.degats_de, x.cible)) }
        if let Some((q, (a, b))) = places.iter().zip(k["places"].as_array().unwrap()).enumerate().find(|(_, (a, b))| !(0..3).all(|i| pres(a[i], &b[i], 1e-6))) { faux.push(format!("place {q} : {a:?} au lieu de {b}")) }
        (!faux.is_empty()).then(|| format!("{espece} {} : {}", k["variante"], faux.join(" ; ")))
    }).collect();
    bilan("Monstres", l.len(), faux);
}

fn tour(b: &Banc, monstres: &mut Monstres, j: &Joueur, temps: f64, pas: u64) -> Vec<VersJoueur> {
    let foule = Foule::new(&b.s.carte, vec![j.vu(&b.s.carte, &b.s.regles, 0.0)]);
    let centres = HashSet::from([crate::chemin::secteur_de(&b.s.carte, j.moi.pos)]);
    monstres.avancer(&b.cx(&foule, temps, pas), &centres, vec![]).vers_joueurs.into_iter().map(|(_, v)| v).collect()
}

/// Autant de monstres de chaque sorte dans la nature (les places sont tirées au sort : on compte).
#[test]
fn meme_peuple() {
    let Some(b) = banc() else { return };
    let (r, c) = (&b.s.regles, &b.s.carte);
    let (monstres, (l, h)) = (Monstres::vides(c, r), c.secteurs());
    let mut nous: HashMap<&str, f64> = HashMap::new();
    for s in (0..l * h).filter(|s| (s % l + 3 * (s / l)) % 7 == 0) { for e in monstres.naissances(c, s as u32) { *nous.entry(r.c.especes.get_index(e).unwrap().0).or_default() += 1.0 } }
    let eux = b.v["peuple"].as_object().unwrap();
    let faux: Vec<String> = eux.iter().map(|(k, x)| (k, nous.remove(k.as_str()).unwrap_or(0.0), n(x, 0.0))).filter(|(_, a, b)| (a - b).abs() > 4.0 * (a + b).sqrt() + 2.0).map(|(k, a, b)| format!("{k} {a} au lieu de {b}")).collect();
    assert!(nous.values().sum::<f64>() < 6.0, "{nous:?}");
    bilan("Espèces en plein air", eux.len(), faux);
}

fn textes(l: &[V]) -> Vec<Value> { l.iter().map(|m| Value::Array(vec![m.liste()[1].json(), m.liste()[2].json()])).collect() }

/// Apprendre, monter de rang ou de maîtrise ; boire une potion, prendre une pilule : mêmes prix, mêmes refus, mêmes phrases.
#[test]
fn memes_ordres() {
    let Some(b) = banc() else { return };
    let (r, c, lieu) = (&b.s.regles, &b.s.carte, b.lieu());
    let monstres = Monstres::vides(c, r);
    let jouer = |j: &mut Joueur, ordres: Vec<V>| {
        let (foule, mut sortie) = (Foule::new(c, vec![j.vu(c, r, 0.0)]), Sortie::default());
        j.recus = ordres;
        for o in std::mem::take(&mut j.recus) { j.obeir(&Scene { cx: b.cx(&foule, 1000.0, 1), monstres: &monstres, sol: &b.sol, pnjs: &b.pnjs }, &o, &mut sortie) }
        sortie
    };
    let faux = b.liste("savoir").par_iter().enumerate().filter_map(|(i, k)| {
        let mut j = b.joueur(&k["perso"], MOI, lieu);
        jouer(&mut j, k["ordres"].as_array().unwrap().iter().map(V::from).collect());
        let p = &j.perso;
        let entiers = |v: &Value| v.as_object().unwrap().iter().map(|(k, x)| (k.clone(), n(x, 0.0) as i64)).collect::<HashMap<_, _>>();
        let bon = p.sp == n(&k["apres"][0], -1.0) as i64 && p.maitrises.clone().into_iter().collect::<HashMap<_, _>>() == entiers(&k["apres"][1]) && p.competences.clone().into_iter().collect::<HashMap<_, _>>() == entiers(&k["apres"][2]);
        (!bon || &textes(j.dits()) != k["messages"].as_array().unwrap()).then(|| format!("{i} : {bon} {:?} au lieu de {}", textes(j.dits()), k["messages"]))
    }).collect();
    bilan("Apprentissages", b.liste("savoir").len(), faux);

    let faux = b.liste("sac").par_iter().enumerate().filter_map(|(i, k)| {
        let mut j = b.joueur(&k["perso"], MOI, lieu);
        (j.moi.vie, j.mana, j.moi.etats) = (n(&k["vie"], 0.0), n(&k["mana"], 0.0), etats(&k["etats"], 0, 1000.0));
        for (e, v) in j.moi.etats.0.iter_mut().zip(k["etats"].as_array().unwrap()) { e.niveau = n(&v[4], 0.0) as i64 }
        let sortie = jouer(&mut j, [3, 3, 4].map(|i| commun::dico! { "k" => "use", "i" => i }).into());
        let a = &k["apres"];
        let reste = j.perso.inv[3].as_ref().map_or(0, |o| o.q);
        let bon = pres(j.moi.vie, &a["vie"], 1e-9) && pres(j.mana, &a["mana"], 1e-9) && reste == n(&a["reste"], -1.0) as i64 && memes_etats(&j.moi.etats, &a["etats"], 1000.0) && &textes(j.dits()) == a["messages"].as_array().unwrap();
        let effets = memes_effets(&sortie.effets, &a["effets"]);
        (!bon || effets.is_err()).then(|| format!("{i} : {bon} {effets:?} ; {reste} {:?} {:?} au lieu de {a}", j.moi.etats, textes(j.dits())))
    }).collect();
    bilan("Potions et pilules", b.liste("sac").len(), faux);
}

#[test]
fn meme_poison() {
    let Some(b) = banc() else { return };
    let (r, c, lieu, l) = (&b.s.regles, &b.s.carte, b.lieu(), b.liste("poison"));
    let faux = l.par_iter().enumerate().filter_map(|(i, k)| {
        let mut j = b.joueur(&k["perso"], MOI, lieu);
        let (mut temps, pas0) = (n(&k["t"], 0.0), n(&k["pas"], 0.0) as u64);
        let mut monstres = Monstres::vides(c, r);
        let x = monstres.mettre(c, r, t(&k["type"]), variante(&k["variante"]), MOI + 1, lieu.plus(Point::new(60.0, 0.0), 1.0));
        (x.moi.vie, x.moi.etats) = (n(&k["vie_m"], 0.0), etats(&k["etats_m"], MOI, temps));
        x.moi.etats.poser(Etat::new(crate::combat::Quoi::Gel, 1.0, temps + 99.0));   // il ne fait que souffrir
        j.moi.etats = etats(&k["etats"], MOI + 1, temps);
        for (q, attendu) in k["vies"].as_array().unwrap().iter().enumerate() {
            temps += DT;
            let foule = Foule::new(c, vec![j.vu(c, r, 0.0)]);
            let (cx, mut sortie) = (|| b.cx(&foule, temps, pas0 + q as u64 + 1), Sortie::default());
            j.avancer(&Scene { cx: cx(), monstres: &monstres, sol: &b.sol, pnjs: &b.pnjs }, &mut sortie);
            let s = monstres.avancer(&cx(), &HashSet::from([crate::chemin::secteur_de(c, lieu)]), vec![]);
            for (_, v) in s.vers_joueurs { j.recevoir(&cx(), v, &mut sortie, &mut || 0.0) }
            let x = monstres.modifier(MOI + 1);
            // Le poison d'un monstre qui rend l'âme lui rapporte aussitôt : à un niveau gagné près, sa vie est la même.
            if !(pres(j.moi.vie, &attendu[0], 1e-9) && pres(x.moi.vie, &attendu[1], 1e-9)) || x.moi.mort != (attendu[2] == true) { return Some(format!("{i} pas {q} : {} {} {} au lieu de {attendu}", j.moi.vie, x.moi.vie, x.moi.mort)) }
        }
        memes_progres(&j, &k["apres"]).err().map(|e| format!("{i} : {e}"))
    }).collect();
    bilan("Poisons et brûlures", l.len(), faux);
}

/// Gelé en plein geste : ce qui n'est pas parti attend, ce qui vole arrive ; puis l'attaque simple reprend.
#[test]
fn meme_geste_gele() {
    let Some(b) = banc() else { return };
    let (r, c, lieu, l) = (&b.s.regles, &b.s.carte, b.lieu(), b.liste("gels"));
    let faux = l.par_iter().filter_map(|k| {
        let mut j = b.joueur(&k["perso"], MOI, lieu);
        j.en_3d = true;
        let mut monstres = Monstres::vides(c, r);
        monstres.mettre(c, r, "roi_gloubi", Variante::Unique, MOI + 1, point(&k["m"]));
        let ordre = |quoi: &str| commun::dico! { "k" => quoi, "s" => t(&k["s"]), "t" => MOI + 1 };
        let (debut, mut coups) = (n(&k["t"], 0.0), vec![]);
        j.recus = vec![ordre("skill"), ordre("skill")];
        let mut temps = debut;
        for pas in 0..50 {
            temps += DT;
            let (foule, mut sortie) = (Foule::new(c, vec![j.vu(c, r, 0.0)]), Sortie::default());
            j.avancer(&Scene { cx: b.cx(&foule, temps, pas + 1), monstres: &monstres, sol: &b.sol, pnjs: &b.pnjs }, &mut sortie);
            for (_, v) in sortie.vers_monstres { if let VersMonstre::Coup(a) = v { coups.push((temps - debut, a.phys, a.mag)) } }
            if pas == 0 { j.recus.push(ordre("attack")) }
            if pas == n(&k["quand"], 0.0) as u64 { j.moi.etats.poser(Etat::new(crate::combat::Quoi::Gel, 1.0, temps + 1.25)) }
        }
        let attendus = k["coups"].as_array().unwrap();
        (coups.len() != attendus.len() || !coups.iter().zip(attendus).all(|(a, b)| pres(a.0, &b[0], 1e-6) && pres(a.1, &b[1], 1e-6) && pres(a.2, &b[2], 1e-6))).then(|| format!("{} gel au pas {} : {coups:?} au lieu de {}", k["s"], k["quand"], k["coups"]))
    }).collect();
    bilan("Gestes gelés", l.len(), faux);
}

#[test]
fn meme_bande() {
    let Some(b) = banc() else { return };
    let (r, c, lieu, l) = (&b.s.regles, &b.s.carte, b.lieu(), b.liste("bandes"));
    let faux = l.par_iter().enumerate().filter_map(|(i, k)| {
        let mut monstres = Monstres::vides(c, r);
        for (q, p) in k["places"].as_array().unwrap().iter().enumerate() { monstres.mettre(c, r, t(&k["type"]), Variante::Normal, MOI + 1 + q as Id, point(p)); }
        let mut j = b.joueur(&k["perso"], MOI, lieu);
        // Trop loin pour être vu : seuls viennent ceux qu'on appelle.
        let coup = VersMonstre::Coup(crate::combat::Attaque { de: MOI, joueur: true, niveau: 1, phys: 0.1, taux: 1e9, ..Default::default() });
        j.moi.pos = lieu.plus(Point::new(2_500.0, 0.0), 1.0);
        let foule = Foule::new(c, vec![j.vu(c, r, 0.0)]);
        let centres = HashSet::from([crate::chemin::secteur_de(c, lieu)]);
        monstres.avancer(&b.cx(&foule, 1.0, 1), &centres, vec![(MOI + 1, coup)]);
        monstres.avancer(&b.cx(&foule, 1.1, 2), &centres, vec![]);
        let viennent: Vec<bool> = (1..6).map(|q| monstres.modifier(MOI + 1 + q).cible == MOI).collect();
        let attendus: Vec<bool> = k["viennent"].as_array().unwrap()[1..].iter().map(|x| *x == true).collect();
        (viennent != attendus).then(|| format!("{i} {} : {viennent:?} au lieu de {attendus:?}", k["type"]))
    }).collect();
    bilan("Bandes", l.len(), faux);
}

/// Combien de temps prend un pas du monde avec 30 joueurs dispersés qui chassent (54 ms sur l'ancien serveur). À lancer avec --ignored.
#[test]
#[ignore]
fn trente_joueurs() {
    let Some(b) = banc() else { return };
    for fils in [1, 32] {
        rayon::ThreadPoolBuilder::new().num_threads(fils).build().unwrap().install(|| {
            let (registre, _garde) = tokio::sync::mpsc::unbounded_channel();
            let mut m = crate::monde::Monde::nouveau(b.s.clone(), registre, Default::default()).unwrap();
            let c = &b.s.carte;
            let mut lus = vec![];
            for (i, k) in b.liste("coups").iter().take(30).enumerate() {
                let (x, y) = (300 + (i as i32 % 6) * 800, 400 + (i as i32 / 6) * 850);
                let (x, y) = (0..200).flat_map(|d| [(x + d, y), (x, y + d)]).find(|&(x, y)| c.passable(x, y, false)).unwrap();
                let mut p: Box<crate::perso::Perso> = serde_json::from_value(k["perso"].clone()).unwrap();
                (p.id, p.pos) = (format!("p{i}"), vec![x as f64 * 32.0 + 16.0, y as f64 * 32.0 + 16.0]);
                let (sortie, lu) = tokio::sync::mpsc::channel(4000);
                lus.push(lu);
                m.entrer(p, "fr".into(), Lien { numero: i as u64, sortie, couper: Default::default() });
            }
            let (mut l, mut octets) = (vec![], 0usize);
            for pas in 0..400 {
                if pas % 20 == 0 { m.chasser() }
                let debut = std::time::Instant::now();
                m.avancer();
                l.push(debut.elapsed().as_secs_f64() * 1000.0);
                for lu in &mut lus { while let Ok(x) = lu.try_recv() { octets += x.iter().map(|b| b.len()).sum::<usize>() } }
            }
            let l = &mut l[50..];
            l.sort_by(f64::total_cmp);
            println!("{fils} fil(s), 30 joueurs : {:.2} ms par pas en moyenne, {:.2} au plus ; {:.1} ko/s par joueur", l.iter().sum::<f64>() / l.len() as f64, l.last().unwrap(), octets as f64 / 40.0 / 30.0 / 1024.0);
        });
    }
}

/// Une recharge finie à l'écran l'est aussi pour le serveur, à la même heure.
#[test]
fn recharges_a_l_heure() {
    for debut in 1..20_000_i64 { for duree in [5, 10, 25, 30, 47, 120, 600] {
        let (fin, heure) = (debut as f64 * DT + duree as f64 / 10.0, |pas: i64| pas as f64 * DT);
        assert!(!crate::monde::avant(heure(debut + duree), fin) && crate::monde::avant(heure(debut + duree - 1), fin), "{debut} + {duree}");
    } }
}
