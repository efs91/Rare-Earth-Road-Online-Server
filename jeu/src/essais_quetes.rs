//! Les quêtes : celles que Godot a jouées au hasard (godot/verifier_quetes.gd), refaites ici geste par geste.
//! Puis toutes les quêtes, du début à la fin, dans le vrai monde, comme tests/test_quetes.gd.
use crate::{catalogue::Variante, chemin::Point, combat::{Etat, Quoi}, essais::{bilan, point, socle, variante}, joueur::{But, Joueur}, monde::{Contexte, Foule, Lien, Monde, Numeros, Ordre, Scene, Sortie}, monstres::{Monstres, VersMonstre}, perso::{Objet, Perso}, pnj::Pnjs,
    quetes::{Avancee, Etape, EtatQuete, Sorte, est_objet_de_quete, points_au_sol}, registre::Demande, regles::{Regles, n, t}, sol::Sol, vue::Id};
use commun::{dico, variant::V};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::path::Path;

pub fn lire(nom: &str) -> Option<Value> {
    let Ok(l) = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../target").join(nom)) else { eprintln!("target/{nom} absent : lancer verifier.bat"); return None };
    Some(serde_json::from_slice(&l).unwrap())
}

/// Les mêmes valeurs : Godot écrit parfois 5.0 là où il y a 5. Renvoie le premier endroit différent.
pub fn difference(a: &Value, b: &Value) -> Option<String> {
    let non = || Some(format!("{a} au lieu de {b}"));
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => { let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap()); if (x - y).abs() <= 1e-6 * y.abs().max(1.0) { None } else { non() } }
        (Value::Array(x), Value::Array(y)) => if x.len() == y.len() { x.iter().zip(y).enumerate().find_map(|(i, (x, y))| difference(x, y).map(|e| format!("[{i}] {e}"))) } else { non() },
        (Value::Object(x), Value::Object(y)) => if x.len() == y.len() { y.iter().find_map(|(k, y)| x.get(k).map_or_else(|| Some(format!("{k} manque")), |x| difference(x, y).map(|e| format!("{k} : {e}")))) } else { non() },
        _ => if a == b { None } else { non() },
    }
}

/// Ses messages depuis le dernier regard : [texte, genre], ou l'événement.
pub fn dits(j: &Joueur, deja: usize) -> Value {
    j.dits()[deja..].iter().map(|x| { let l = x.liste(); if l[2].texte() == "event" { let mut e = l[4].json(); e.as_object_mut().unwrap().shift_remove("id"); e } else { json!([l[1].texte(), l[2].texte()]) } }).collect()
}

fn etat(j: &Joueur, r: &Regles, monstres: &Monstres, sortie: &Sortie, deja: usize) -> Value {
    let p = &j.perso;
    let sac: String = p.inv.iter().map(|o| o.as_ref().map_or("-".into(), |o| format!("{}.{}.{} ", o.id, o.q, o.plus))).collect();
    let la: serde_json::Map<String, Value> = j.cours.iter().filter_map(|c| {
        let mut choses: Vec<i64> = c.choses.iter().map(|x| x.i).collect();
        choses.sort();
        let l: Vec<Value> = c.monstres.iter().filter_map(|id| monstres.get(*id)).filter(|x| !x.moi.mort).map(|x| json!([r.c.especes.get_index(x.espece).unwrap().0, x.variante.nom(), x.nom, x.moi.vie_max, x.cible == j.moi.id])).collect();
        if choses.is_empty() && l.is_empty() { None } else { Some((r.quetes.get_index(c.q).unwrap().0.clone(), json!([choses, l]))) }
    }).collect();
    json!({ "dits": dits(j, deja), "quetes": p.quetes, "sac": sac, "nombres": [p.niveau, p.xp, p.or, p.sp, p.points], "dispo": j.quetes_proposees(r).map(|(k, _)| k).collect::<Vec<_>>(),
        "pretes": j.quetes_pretes(r).map(|(k, _)| k).collect::<Vec<_>>(), "suivi": j.suivi(r).json(), "chutes": sortie.chutes.iter().map(|x| json!([x.objet.id, x.objet.q])).collect::<Vec<_>>(), "la": la })
}

#[test]
fn memes_quetes() {
    let fichiers: Vec<Value> = ["quetes_1.json", "quetes_2.json"].iter().filter_map(|f| lire(f)).collect();
    let (s, detours, numeros) = (socle(), rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap(), Numeros::default());
    let (r, c, pnjs) = (&s.regles, &s.carte, Pnjs::nouveaux(&s.carte, &s.regles, &numeros));
    let points: Vec<&Value> = fichiers.iter().flat_map(|f| f["points"].as_array().unwrap()).collect();
    let faux = points.iter().filter_map(|k| {
        let e = n(&k[1], 0.0) as i64;
        let l: Value = points_au_sol(c, r, t(&k[0]), e, &r.quetes[t(&k[0])].etapes[e as usize]).iter().map(|p| json!([p.x, p.y])).collect();
        difference(&l, &k[2]).map(|d| format!("{} {e} : {d}", k[0]))
    }).collect();
    bilan("Choses à trouver", points.len(), faux);

    let l: Vec<&Value> = fichiers.iter().flat_map(|f| f["parties"].as_array().unwrap()).collect();
    let faux = l.par_iter().filter_map(|k| {
        let mut p: Box<crate::perso::Perso> = serde_json::from_value(k["perso"].clone()).unwrap();
        p.mettre_a_jour(r);
        let mut j = Joueur::nouveau(r, &[], 1_000_000 - 1, p, Point::new(0.0, 0.0), "fr".into(), Lien { numero: 0, sortie: tokio::sync::mpsc::channel(1).0, couper: Default::default() });
        let (mut monstres, sol) = (Monstres::vides(c, r), Sol::default());
        for (i, g) in k["gestes"].as_array().unwrap().iter().enumerate() {
            let (x, temps, deja, mut sortie) = (&g[0], n(&g[3], 0.0), j.dits().len(), Sortie::default());
            j.moi.pos = point(&json!([g[1], g[2]]));
            let foule = Foule::new(c, vec![j.vu(c, r, 0.0)]);
            let cx = Contexte { s: &s, detours: &detours, villes: &[], foule: &foule, groupes: crate::monde::sans_groupes(), numeros: &numeros, temps, pas: 1 };
            let scene = Scene { cx, monstres: &monstres, sol: &sol, pnjs: &pnjs };
            let q = |x: &Value| r.quetes.get_index_of(t(x)).unwrap();
            let mut tue = None;
            match t(&x[0]) {
                "ordre" => j.obeir(&scene, &V::from(&x[1]), &mut sortie),
                "parler" => {
                    let mots = j.parler(&cx, t(&x[1]), &mut sortie);
                    let bulle = j.bulle_du_pnj(r, t(&x[1]));
                    if bulle != t(&x[2]) { return Some(format!("{} n° {i} {x} : il dit {bulle}", k["perso"]["id"])) }
                    j.evenement(dico! { "k" => "npc", "npc" => t(&x[1]), "mots" => mots }, temps);
                }
                "donner" => { j.recevoir_un_objet(r, &mut Objet::simple(t(&x[1]), n(&x[2], 0.0) as i64)); }
                "battre" => j.battu(&cx, r.c.especes.get_index_of(t(&x[1])).unwrap(), variante(&x[2]), &mut sortie),
                "abattre" => {
                    let l = j.cours.iter().find(|c| c.q == q(&x[1])).map(|c| c.monstres.iter().filter_map(|id| monstres.get(*id)).filter(|x| !x.moi.mort).collect::<Vec<_>>()).unwrap_or_default();
                    let Some(m) = l.get(n(&x[2], 0.0) as usize) else { return Some(format!("{} n° {i} {x} : ce monstre n'existe pas", k["perso"]["id"])) };
                    j.battu(&cx, m.espece, m.variante, &mut sortie);
                    tue = Some(m.moi.id);
                }
                "ramasser" => {
                    let Some(id) = j.cours.iter().find(|c| c.q == q(&x[1])).and_then(|c| c.choses.iter().find(|y| y.i == n(&x[2], 0.0) as i64)).map(|y| y.id) else { return Some(format!("{} n° {i} {x} : cette chose n'existe pas", k["perso"]["id"])) };
                    j.ramasser_une_chose(&cx, id, &mut sortie);
                }
                "progresser" => j.progresser(&cx, serde_json::from_value::<Sorte>(x[1].clone()).unwrap(), &mut sortie),
                "passer" | "presser" => {
                    if x[0] == "presser" { j.perso.quetes.get_mut(t(&x[1])).unwrap().reste = Some(0.4) }
                    let pas = 5 - j.moi.id as u64 % 5;
                    j.passage_des_quetes(&Scene { cx: Contexte { pas, ..cx }, ..scene }, &mut sortie);
                    for (_, q) in std::mem::take(&mut sortie.vagues) { j.lancer_la_vague(&cx, q, &mut sortie) }
                }
                "rien" => {}
                autre => panic!("{autre}"),
            }
            if let Some(id) = tue { monstres.retirer(id, &numeros) }
            for x in std::mem::take(&mut sortie.naissances) { monstres.poser(c, x) }
            for id in std::mem::take(&mut sortie.retraits) { monstres.retirer(id, &numeros) }
            for (id, v) in std::mem::take(&mut sortie.vers_monstres) { if let VersMonstre::Vise(qui) = v { let m = monstres.modifier(id); if m.cible == 0 { m.cible = qui } } }
            let (mut ici, mut attendu) = (etat(&j, r, &monstres, &sortie, deja), g[4].clone());
            // Une vague part après tout le reste : seul l'ordre des messages change.
            if x[0] == "passer" || x[0] == "presser" { for l in [&mut ici, &mut attendu] { l["dits"].as_array_mut().unwrap().sort_by_key(Value::to_string) } }
            if let Some(d) = difference(&ici, &attendu) { return Some(format!("{} n° {i} {x} : {d}", k["perso"]["id"])) }
        }
        None
    }).collect();
    bilan("Parties de 60 gestes", l.len(), faux);
}

// ------------------------------------------------------------ toutes les quêtes, du début à la fin

const VUS: i64 = 6;

/// Un joueur dans le vrai monde. Rien ne le blesse : ce sont les quêtes qu'on essaie.
struct Partie { m: Monde, id: String, lu: tokio::sync::mpsc::Receiver<Vec<bytes::Bytes>>, _registre: tokio::sync::mpsc::UnboundedReceiver<Demande> }
impl Partie {
    fn nouvelle() -> Self {
        let s = socle();
        let (vers, registre) = tokio::sync::mpsc::unbounded_channel();
        let mut m = Monde::nouveau(s.clone(), vers, Default::default()).unwrap();
        let mut p = Perso::nouveau(&s.regles, "p1".into(), "u1".into(), "P", "");
        let ici = s.regles.place("maitre_quetes").unwrap();
        p.pos = vec![ici.x as f64, ici.y as f64];
        let (sortie, lu) = tokio::sync::mpsc::channel(4000);
        m.entrer(Box::new(p), "fr".into(), Lien { numero: 1, sortie, couper: Default::default() });
        Self { m, id: "p1".into(), lu, _registre: registre }
    }
    fn j(&mut self) -> &mut Joueur { let id = self.id.clone(); self.m.joueur(&id).unwrap() }
    fn pas(&mut self, n: i64) {
        for _ in 0..n {
            let j = self.j();
            (j.moi.vie_max, j.moi.vie, j.moi.etats) = (1e9, 1e9, Default::default());
            self.m.avancer();
            while self.lu.try_recv().is_ok() {}
            assert!(!self.j().moi.mort);
        }
    }
    fn aller(&mut self, p: Point) { let j = self.j(); j.moi.pos = p; if let Some(t) = &mut j.transport { t.arriver(p) } j.vouloir(But::Rien) }
    /// Il a ce métier, sa tenue et un transport dehors.
    fn metier(&mut self, quoi: &str) {
        let j = &mut self.m.joueurs[0];
        if j.caisses() == 0 { j.deteler(&self.m.numeros); j.perso.transport = None }
        for (k, v) in [("metier", json!(quoi)), ("tenue", true.into())] { j.perso.autres.insert(k.into(), v); }
        if j.perso.transport.is_none() { j.perso.inv[0] = Some(Objet { uid: 9100, ..Objet::simple("carte_transport_1", 1) }); self.ordre(dico! { "k" => "use", "i" => 0 }) }
    }
    fn ordre(&mut self, v: V) { self.m.obeir(Ordre::Commande(1, v)); self.pas(1) }
    fn chez(&mut self, r: &Regles, pnj: &str) { self.aller(r.place(pnj).unwrap().plus(Point::new(0.0, 24.0), 1.0)) }
    fn parler(&mut self, r: &Regles, pnj: &str) { self.chez(r, pnj); self.ordre(dico! { "k" => "talk", "npc" => pnj }); self.pas(1) }
    fn cours(&mut self, q: usize) -> Option<&mut crate::quetes::Cours> { self.j().cours.iter_mut().find(|c| c.q == q) }
    /// Ceux de cette quête encore debout.
    fn monstres(&mut self, q: usize) -> Vec<Id> { let l = self.cours(q).map(|c| c.monstres.clone()).unwrap_or_default(); l.into_iter().filter(|id| self.m.monstres.get(*id).is_some_and(|x| !x.moi.mort)).collect() }
    /// Une brûlure de sa part en vient à bout à la prochaine seconde.
    fn tuer(&mut self, l: Vec<Id>) {
        let moi = self.j().moi.id;
        for id in l { let fin = self.m.temps + 99.0; self.m.monstres.modifier(id).moi.etats.poser(Etat { de: moi, ..Etat::new(Quoi::Brulure, 1e12, fin) }) }
        self.pas(11);
    }
    /// Des monstres de plus à côté de lui, vaincus aussitôt.
    fn battre(&mut self, r: &Regles, espece: &str, v: Variante, combien: i64) {
        let (c, pos) = (&socle().carte, self.j().moi.pos.plus(Point::new(60.0, 0.0), 1.0));
        let l: Vec<Id> = (0..combien).map(|k| 900_000_000 + k as Id).collect();
        for id in &l { self.m.monstres.mettre(c, r, espece, v, *id, pos); }
        self.tuer(l.clone());
        for id in l { self.m.monstres.oublier(id) }
    }
}

/// Fait une étape comme un joueur. Renvoie ce qui n'a pas marché.
fn faire(p: &mut Partie, r: &Regles, id: &str, i: usize, o: &Etape) -> Result<(), String> {
    macro_rules! il_faut { ($bon:expr, $($quoi:tt)*) => { if !$bon { return Err(format!($($quoi)*)) } } }
    let q = r.quetes.get_index_of(id).unwrap();
    let ici = |id: &str| r.place(id).unwrap();
    let sous = |p: Point, y: f32| p.plus(Point::new(0.0, y), 1.0);
    let e = |p: &mut Partie| p.j().numero_d_etape(r, q).unwrap_or(-1);
    match o.k {
        Sorte::Parler => p.parler(r, &o.pnj),
        Sorte::Objet => {
            p.j().recevoir_un_objet(r, &mut Objet::simple(&o.objet, o.n));
            if !o.pnj.is_empty() { p.parler(r, &o.pnj); il_faut!(p.j().perso.combien(&o.objet) == 0, "objets pas donnés") }
        }
        Sorte::Porter => {
            if o.chercher { il_faut!(p.j().perso.combien(&o.objet) == 0, "déjà pris"); p.parler(r, &o.de) }
            il_faut!(p.j().perso.combien(&o.objet) == 1, "l'objet n'est pas dans le sac");
            let case = p.j().perso.trouver(&o.objet).unwrap() as i64;
            for k in ["throw", "stock_put", "sell"] { p.ordre(dico! { "k" => k, "i" => case }); il_faut!(p.j().perso.combien(&o.objet) == 1, "{k} : il ne doit pas partir") }
            p.parler(r, &o.pnj);
        }
        Sorte::Sol => {
            p.aller(ici(&o.lieu));
            p.pas(VUS);
            let l: Vec<(Id, Point)> = p.cours(q).map(|c| c.choses.iter().map(|x| (x.id, x.pos)).collect()).unwrap_or_default();
            il_faut!(l.len() as i64 == o.n, "{} choses au sol au lieu de {}", l.len(), o.n);
            for (id, pos) in l { p.aller(pos); p.ordre(dico! { "k" => "pickup", "t" => id }); p.pas(1); il_faut!(p.j().chose(id).is_none(), "chose pas ramassée") }
        }
        Sorte::Tuer if !o.lieu.is_empty() => {
            p.aller(sous(ici(&o.lieu), 40.0));
            p.pas(VUS);
            let l = p.monstres(q);
            il_faut!(l.len() as i64 == o.n, "{} gardiens au lieu de {}", l.len(), o.n);
            p.tuer(l);
        }
        Sorte::Tuer => {
            p.aller(ici("flanelle"));
            let espece = if o.monstre.is_empty() { "loupiot" } else { &o.monstre };
            if o.variante.is_some() { p.battre(r, espece, Variante::Normal, 1); il_faut!(p.j().perso.quetes[id].n == Some(0), "un petit ne compte pas") }
            p.battre(r, espece, o.variante.unwrap_or(Variante::Normal), o.n);
        }
        Sorte::Bandits => for tour in 0..400 {
            if e(p) != i as i64 || p.j().perso.quetes[id].n.unwrap_or(0) >= o.n { break }
            p.aller(sous(ici("zephyr"), if tour % 2 == 0 { 250.0 } else { -250.0 }));
            p.pas(5);
            let l = p.monstres(q);
            if !l.is_empty() { p.tuer(l) }
        },
        Sorte::Escorte => {
            p.aller(sous(ici(&o.depart), 30.0));
            p.pas(VUS);
            let amis = |p: &mut Partie| p.cours(q).map(|c| c.amis.iter().map(|a| (a.moi.id, a.moi.pos)).collect::<Vec<_>>()).unwrap_or_default();
            let l = amis(p);
            il_faut!(l.len() == o.groupe.len(), "les compagnons ne sont pas là");
            let but = ici(&o.vers);
            p.ordre(dico! { "k" => "move", "x" => but.x as f64, "y" => but.y as f64 });
            p.pas(60);
            let moi = p.j().moi.pos;
            let chef = amis(p).first().map(|a| a.1);
            il_faut!(chef.is_some_and(|c| c.loin(l[0].1) > 100.0 || c.loin(moi) < 160.0), "ils ne suivent pas");
            p.ordre(dico! { "k" => "talk", "t" => l[0].0 });
            p.aller(moi.plus(Point::new(4000.0, 0.0), 1.0));
            p.pas(VUS);
            il_faut!(amis(p).is_empty(), "semés, ils devraient attendre");
            let ou = p.j().perso.quetes[id].pos.clone().ok_or("où attendent-ils ?")?;
            p.aller(Point::new(ou[0] as f32, ou[1] as f32));
            p.pas(VUS);
            il_faut!(!amis(p).is_empty(), "pas retrouvés");
            let l = p.monstres(q);
            if !l.is_empty() { p.tuer(l) }
            p.aller(but);
            for a in &mut p.cours(q).unwrap().amis { a.moi.pos = but }
            p.pas(VUS);
        }
        Sorte::Vagues => {
            let lieu = ici(&o.lieu);
            p.aller(sous(lieu, 40.0));
            p.pas(VUS);
            il_faut!(p.monstres(q).len() == o.nombre, "{} monstres dans la vague au lieu de {}", p.monstres(q).len(), o.nombre);
            p.aller(sous(lieu, 1400.0));
            p.pas(VUS);
            il_faut!(p.monstres(q).is_empty(), "partir n'arrête pas la bataille");
            for _ in 0..60 {
                if e(p) != i as i64 { break }
                p.aller(sous(lieu, 40.0));
                p.pas(10);
                let l = p.monstres(q);
                if !l.is_empty() { p.tuer(l) }
            }
        }
        Sorte::Lieu => { p.aller(ici(&o.lieu)); p.pas(VUS) }
        Sorte::Choix => {
            let choisir = |p: &mut Partie, c: V| p.ordre(dico! { "k" => "quest_choix", "q" => id, "c" => c });
            let ordre = |l: Vec<usize>| V::Liste(l.into_iter().map(V::from).collect());
            let n = o.choix.len();
            if o.ordre { choisir(p, ordre((0..n).rev().collect())) } else { for k in (0..n).filter(|k| o.choix[*k].faux) { choisir(p, k.into()) } }
            il_faut!(e(p) == i as i64, "mauvaise réponse acceptée");
            choisir(p, if o.ordre { ordre((0..n).collect()) } else { (0..n).find(|k| !o.choix[*k].faux).unwrap().into() });
        }
        Sorte::Apprendre => {
            let j = p.j();
            j.perso.sp = 1_000_000_000;
            for a in r.c.arbres.keys() { j.perso.maitrises.insert(a.clone(), 100); }
            j.perso.competences.clear();
            for s in r.c.competences.keys().take(o.n as usize) { p.ordre(dico! { "k" => "learn", "s" => s }) }
        }
        Sorte::Alchimie => {
            for _ in 0..200 {
                if p.j().quetes_pretes(r).any(|(k, _)| k == id) || e(p) != i as i64 && !r.quetes[id].etapes.is_empty() { break }
                let j = p.j();
                (j.perso.inv[0], j.perso.inv[1]) = (Some(Objet { uid: 9001, ..Objet::simple("epee_1", 1) }), Some(Objet { uid: 9002, ..Objet::simple("elixir_arme_1", 1) }));
                p.ordre(dico! { "k" => "enhance", "i" => 0, "x" => 1 });
            }
            p.j().perso.inv[0] = None;
        }
        // Acheter les caisses dans leur ville, les apporter à la bonne ville, les vendre.
        Sorte::Vendre => {
            p.metier("marchand");
            let (depart, prix) = (t(&r.objet(&o.marchandise)["ville"]).replace("ville", "comptoir"), n(&r.objet(&o.marchandise)["prix"], 0.0) as i64);
            for _ in 0..30 {
                if e(p) != i as i64 || p.j().quetes_pretes(r).any(|(k, _)| k == id) { break }
                p.chez(r, &depart);
                p.j().perso.or = prix * 20;
                p.ordre(dico! { "k" => "goods_buy", "g" => &o.marchandise, "n" => 20 });
                il_faut!(p.j().caisses() > 0, "rien d'acheté : {}", dits(p.j(), 0));
                p.chez(r, &o.ville.replace("ville", "comptoir"));
                p.ordre(dico! { "k" => "goods_sell" });
                il_faut!(p.j().caisses() == 0, "rien de vendu : {}", dits(p.j(), 0));
            }
        }
        // Un convoi passe sur la route : battre ses gardes, prendre leurs caisses, les vendre au receleur.
        Sorte::Voler => {
            p.metier("voleur");
            for tour in 0..400 {
                if e(p) != i as i64 || p.j().quetes_pretes(r).any(|(k, _)| k == id) { break }
                p.aller(sous(ici("maitre_quetes"), 0.0).plus(Point::new(-5000.0 - 300.0 * (tour % 8) as f32, 0.0), 1.0));
                p.pas(VUS);
                let l = p.monstres(q);
                if l.is_empty() { continue }
                p.tuer(l);
                let caisses: Vec<Id> = p.m.sol().tout().filter(|x| x.objet.id.starts_with("m_")).map(|x| x.id).collect();
                il_faut!(!caisses.is_empty(), "pas de caisses");
                for x in caisses { let Some(ou) = p.m.sol().get(x).map(|x| x.pos) else { continue }; p.aller(ou); p.ordre(dico! { "k" => "pickup", "t" => x }); p.pas(3) }
                il_faut!(p.j().caisses() > 0, "rien de pris : {}", dits(p.j(), 0));
                p.chez(r, "receleur");
                p.ordre(dico! { "k" => "goods_sell" });
            }
        }
        // Les étapes à faire avec un programme sont essayées avec les briques : ici, on compte sans jouer.
        _ => for _ in 0..o.n { p.m.avec(|scene, l| l[0].progresser(scene, o.k, &mut Sortie::default())) }
    }
    Ok(())
}

/// Le bon niveau, et la quête d'avant déjà finie.
fn preparer(p: &mut Partie, r: &Regles, id: &str) {
    let (d, j) = (&r.quetes[id], p.j());
    j.perso.quetes.clear();
    j.perso.inv.fill(None);
    if let Some(a) = &d.apres { j.perso.quetes.insert(a.clone(), EtatQuete::finie()); }
    (j.perso.niveau, j.perso.xp) = (d.niveau.max(1), 0);
    j.moi.niveau = j.perso.niveau;
    j.recalculer(r);
}

fn jouer(p: &mut Partie, r: &Regles, id: &str) -> Result<(), String> {
    let d = &r.quetes[id];
    preparer(p, r, id);
    p.chez(r, &d.pnj);
    if !p.j().quetes_proposees(r).any(|(k, _)| k == id) { return Err("pas proposée".into()) }
    p.ordre(dico! { "k" => "quest_accept", "q" => id });
    if p.j().perso.quetes.get(id).is_none_or(|s| s.etat != Avancee::EnCours) { return Err("pas acceptée".into()) }
    let etapes: Vec<&Etape> = if d.etapes.is_empty() { d.objectif.iter().collect() } else { d.etapes.iter().collect() };
    for (i, o) in etapes.iter().enumerate() {
        let prete = |p: &mut Partie| p.j().quetes_pretes(r).any(|(k, _)| k == id);
        if prete(p) { return Err(format!("étape {i} : déjà finie")) }
        let s = p.j().suivi(r);
        if s.get(id).get("sur").ent().unwrap_or(0) < 1 { return Err(format!("étape {i} : pas de suivi")) }
        if o.min.is_some() && p.j().perso.quetes[id].pris != Some(false) && s.get(id).get("reste").ent().unwrap_or(0) < 1 { return Err(format!("étape {i} : pas de chronomètre")) }
        faire(p, r, id, i, o).map_err(|e| format!("étape {i} : {e}"))?;
        let fini = if d.etapes.is_empty() { prete(p) } else { p.j().perso.quetes[id].e == Some(i as i64 + 1) };
        if !fini { return Err(format!("étape {i} : pas faite, {}", json!(p.j().perso.quetes[id]))) }
    }
    let avant = (p.j().perso.or, p.j().perso.niveau, p.j().perso.xp);
    p.chez(r, d.receveur());
    p.ordre(dico! { "k" => "quest_done", "q" => id });
    let j = p.j();
    if j.perso.quetes[id].etat != Avancee::Finie { return Err("pas validée".into()) }
    if j.perso.or != avant.0 + d.recompense.or { return Err("pas le bon or".into()) }
    if d.recompense.xp > 0 && avant.1 < 100 && (j.perso.niveau, j.perso.xp) <= (avant.1, avant.2) { return Err("pas d'expérience".into()) }
    if let Some((o, _)) = d.recompense.objets.iter().find(|(o, _)| j.perso.combien(o) < 1) { return Err(format!("{o} pas reçu")) }
    if !j.cours.is_empty() { return Err("il reste quelque chose dans le monde".into()) }
    if j.perso.inv.iter().flatten().any(|o| est_objet_de_quete(r, &o.id)) { return Err("il reste un objet de quête dans le sac".into()) }
    Ok(())
}

#[test]
fn toutes_les_quetes() {
    let s = socle();
    let (r, ids) = (&s.regles, s.regles.quetes.keys().collect::<Vec<_>>());
    let faux: Vec<String> = ids.par_chunks(14).flat_map_iter(|l| {
        let mut p = Partie::nouvelle();
        l.iter().filter_map(|id| jouer(&mut p, r, id).err().map(|e| format!("{id} : {e}"))).collect::<Vec<_>>()
    }).collect();
    assert_eq!(ids.len(), 203);
    bilan("Quêtes du début à la fin", ids.len(), faux);
}

/// Ce qui doit être refusé, et ce que le temps écoulé ou l'abandon défait.
#[test]
fn quetes_refusees() {
    let s = socle();
    let r = &s.regles;
    let mut p = Partie::nouvelle();
    let prendre = |p: &mut Partie, q: &str| p.ordre(dico! { "k" => "quest_accept", "q" => q });
    preparer(&mut p, r, "e1_1");
    p.aller(r.place("zephyr").unwrap());
    prendre(&mut p, "e1_1");
    assert!(!p.j().perso.quetes.contains_key("e1_1"), "prise loin du PNJ");
    p.chez(r, "maitre_quetes");
    prendre(&mut p, "e1_1");
    for k in ["quest_done", "quest_choix"] { p.ordre(dico! { "k" => k, "q" => "e1_1", "c" => 0 }) }
    assert_eq!(p.j().numero_d_etape(r, r.quetes.get_index_of("e1_1").unwrap()), Some(0));
    p.ordre(dico! { "k" => "quest_drop", "q" => "e1_1" });
    assert!(!p.j().perso.quetes.contains_key("e1_1") && p.j().cours.is_empty(), "abandonnée");

    // Le temps écoulé fait recommencer l'étape.
    preparer(&mut p, r, "e1_5");
    p.chez(r, &r.quetes["e1_5"].pnj);
    prendre(&mut p, "e1_5");
    p.pas(VUS);
    let q = p.j().perso.quetes.get_mut("e1_5").unwrap();
    (q.reste, q.n) = (Some(0.2), Some(1));
    p.pas(VUS);
    let q = &p.j().perso.quetes["e1_5"];
    assert!(q.n == Some(0) && q.reste.unwrap() > 500.0, "{}", json!(q));
}

/// Une arme, une armure ou un bijou donné par une quête n'est jamais un objet de base.
#[test]
fn les_pieces_des_quetes_sont_pimpees() {
    let s = socle();
    let r = &s.regles;
    let mut combien = 0;
    for (id, _) in r.quetes.values().flat_map(|q| &q.recompense.objets).filter(|(id, _)| crate::objets::est_une_piece(r.objet(id))) {
        for _ in 0..200 {
            let mut o = crate::perso::Objet::simple(id, 1);
            o.pimper(r, &mut crate::objets::VraisDes);
            let (stats, options) = (o.bs.as_ref().unwrap(), o.opt.as_ref().unwrap());
            assert!(o.plus == 2 && (2..=3).contains(&options.len()), "{id} : {}", json!(o));
            assert!(stats.len() == crate::perso::stats_de_base(r.objet(id)).len() && stats.values().all(|v| (10..=20).contains(v)), "{id} : {}", json!(o));
        }
        combien += 1;
    }
    assert!(combien >= 48);
}
