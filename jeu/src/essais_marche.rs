//! Le marché : tout l'or et tous les objets sont toujours quelque part, une seule fois.
use crate::{chemin::Point, essais::socle, essais_groupes::{Base, compter}, etals::{Lot, cout}, guildes::Guildes, monde::{Lien, Monde, Ordre}, perso::{Objet, Perso}, registre::Demande};
use commun::{dico, variant::V};
use rand::{RngExt, SeedableRng, rngs::StdRng};
use std::collections::{BTreeMap, HashMap};

const JOUEURS: usize = 14;

/// Les objets et l'or qui sont au marché, comptés comme ceux d'un personnage de plus. Chaque lot a son sac : leurs numéros se ressemblent.
fn tout<'a>(persos: impl Iterator<Item = &'a Perso>, lots: impl Iterator<Item = &'a Lot>, caisses: i64, quand: &str) -> (i64, BTreeMap<String, i64>) {
    let modele = Perso::nouveau(&socle().regles, "x".into(), "u1".into(), "X", "");
    let au_marche: Vec<Perso> = lots.map(|l| {
        let mut p = modele.clone();
        (p.or, p.inv) = if l.vendu.is_some() { (l.prix, vec![]) } else { (0, vec![Some(l.objet.clone())]) };
        p.eq.clear();
        p
    }).collect();
    let mut tous: Vec<&Perso> = persos.collect();
    tous.extend(&au_marche);
    let (or, l) = compter(tous.into_iter(), std::iter::empty(), quand);
    (or + caisses, l)
}

/// Des joueurs déposent, changent leurs prix, achètent, reprennent et encaissent au hasard pendant que des connexions se coupent. À chaque écriture, la base seule contient tout.
#[test]
fn rien_de_perdu_au_marche() {
    let s = socle();
    let (r, mut h) = (&s.regles, StdRng::seed_from_u64(5));
    let (vers, mut registre) = tokio::sync::mpsc::unbounded_channel();
    let mut m = Monde::nouveau(s.clone(), vers, Guildes::nouvelles(vec![], 1)).unwrap();
    let pieces: Vec<&String> = r.section("objets").as_object().unwrap().iter().filter(|(_, d)| crate::objets::est_une_piece(d)).map(|(k, _)| k).collect();
    let (mut lus, mut base) = (vec![], Base::default());
    let lien = |numero: u64, lus: &mut Vec<_>| { let (sortie, lu) = tokio::sync::mpsc::channel(4000); lus.push(lu); Lien { numero, sortie, couper: Default::default() } };
    let mut marque = 0;
    // Deux villes : chacune garde ses taxes.
    let ici = |i: usize| r.place(if i % 2 == 0 { "marche_1" } else { "marche_4" }).expect("la marchande");
    for i in 0..JOUEURS {
        let mut p = Perso::nouveau(r, format!("p{i}"), "u1".into(), &format!("Joueur {i}"), "");
        (p.niveau, p.or) = (50, h.random_range(5_000..40_000));
        p.inv.fill(None);
        for case in 0..h.random_range(8..r.places_du_sac()) {
            let mut o = if h.random_range(0..2) == 0 { Objet::simple(pieces[h.random_range(0..pieces.len())], 1) } else { Objet::simple(["gelee", "elem_feu", "potion_vie_1"][h.random_range(0..3)], h.random_range(1..60)) };
            (marque, o.uid) = (marque + 1, p.uid);
            p.uid += 1;
            if r.pile(&o.id) <= 1 { o.autres.insert("marque".into(), marque.into()); }
            p.inv[case] = Some(o);
        }
        base.persos.insert(p.id.clone(), p.clone());
        m.entrer(Box::new(p), "fr".into(), lien(i as u64, &mut lus));
    }
    let avant = tout(base.persos.values(), base.lots.values(), 0, "au début");
    let (mut numero, mut coupures, mut faits, mut vues, mut parties) = (JOUEURS as u64, 0, HashMap::<&str, usize>::new(), 0, 0);
    for pas in 0..1500 {
        for j in &mut m.joueurs { let i: usize = j.perso.id[1..].parse().unwrap(); j.moi.pos = ici(i).plus(Point::new(0.0, 40.0), 1.0) }
        let en_vente: Vec<Lot> = m.etals.tous().filter(|l| l.vendu.is_none()).cloned().collect();
        parties += m.etals.tous().filter(|l| l.de > 0).count();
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
            let j = m.joueur(&id).unwrap();
            let sien = j.lien.numero;
            let case = h.random_range(0..j.perso.inv.len());
            let (uid, q) = j.perso.inv[case].as_ref().map_or((0, 1), |o| (o.uid, o.q));
            // Souvent plusieurs joueurs veulent le même objet au même pas.
            let (vise, q_vise, p_vise) = if en_vente.is_empty() { (0, 1, 0) } else { let x = &en_vente[h.random_range(0..en_vente.len().min(3))]; (x.id, x.objet.q, x.prix) };
            let n_vise = if h.random_range(0..3) == 0 { q_vise } else { h.random_range(1..q_vise + 2) };
            let sienne = en_vente.iter().find(|x| x.vendeur == id).map_or(0, |x| x.id);
            let o = match h.random_range(0..14) {
                0..=2 => dico! { "k" => "market_put", "i" => case as i64, "u" => uid + (h.random_range(0..20) == 0) as i64, "n" => h.random_range(0..q + 2), "prix" => h.random_range(0..3000), "unite" => h.random_range(0..4) > 0 },
                3..=5 => dico! { "k" => "market_buy", "id" => vise, "n" => n_vise, "prix" => cout(p_vise, q_vise, n_vise) },
                6 => dico! { "k" => "market_take", "id" => if h.random_range(0..3) == 0 { vise } else { sienne } },
                7 => dico! { "k" => "market_or" },
                8 => dico! { "k" => "market_list", "q" => ["", "Épée", "potion"][h.random_range(0..3)], "tri" => ["", "prix", "cher", "niveau"][h.random_range(0..4)], "page" => h.random_range(-1..4) },
                9 => dico! { "k" => "inv_move", "a" => case as i64, "b" => h.random_range(0..30) },
                10 => dico! { "k" => "inv_split", "i" => case as i64, "n" => 1 },
                11 | 12 => dico! { "k" => "market_price", "id" => if h.random_range(0..5) == 0 { vise } else { sienne }, "prix" => h.random_range(0..3000), "unite" => h.random_range(0..4) > 0 },
                _ => continue,
            };
            m.obeir(Ordre::Commande(sien, o));
            if h.random_range(0..400) == 0 { m.obeir(Ordre::Sortir(sien)); coupures += 1 }
        }
        let quand = format!("pas {pas}");
        let mut ecrire = |base: &mut Base, faits: &mut HashMap<&str, usize>| while let Ok(d) = registre.try_recv() { if let Demande::Sauver(l, x) = d {
            for g in &l { for k in ["marche +objet", "marche -objet", "marche prix", "marche taxe rendue", "\"marche achat\",", "\"marche or\","] { *faits.entry(k).or_default() += g.journal.iter().map(|j| j.matches(k).count()).sum::<usize>() } }
            base.recevoir(l, x);
            let caisses = base.villes.values().map(|v| v.caisse).sum();
            assert_eq!(tout(base.persos.values(), base.lots.values(), caisses, &quand), avant, "{quand} : la base");
        } };
        ecrire(&mut base, &mut faits);
        m.avancer();
        for lu in &mut lus { while lu.try_recv().is_ok() {} }
        ecrire(&mut base, &mut faits);
        let partis: Vec<Perso> = base.persos.values().filter(|p| m.joueur_vu(&p.id).is_none()).cloned().collect();
        assert_eq!(tout(m.joueurs.iter().map(|j| &*j.perso).chain(&partis), m.etals.tous(), m.etals.caisses(), &quand), avant, "{quand} : le monde");
        assert!(m.joueurs.iter().all(|j| j.perso.or >= 0), "{quand} : de l'or en dessous de zéro");
        if let Some(j) = m.joueurs.iter().find(|j| j.au_marche.is_some()) {
            let v = m.vue_du_marche(j);
            assert_eq!(v.get("or").ent(), Some(m.etals.or_de(&j.perso.id)));
            vues += v.get("lots").liste().len();
        }
    }
    println!("1500 pas, {JOUEURS} joueurs, {coupures} coupures, {faits:?}, {vues} objets vus, {} or dans les caisses : rien de perdu, rien de copié", m.etals.caisses());
    assert!(faits["marche +objet"] > 200 && faits["\"marche achat\","] > 100 && faits["marche -objet"] > 40 && faits["marche prix"] > 100 && faits["marche taxe rendue"] > 60 && faits["\"marche or\","] > 40 && coupures > 20 && vues > 500 && parties > 500);
    assert!(base.villes.len() == 2 && base.villes.values().all(|v| v.caisse > 0));
}

/// Ce que voit un joueur : ses recherches, la taxe, et plus rien quand il s'éloigne.
#[test]
fn chercher_au_marche() {
    let s = socle();
    let r = &s.regles;
    let mut m = Monde::nouveau(s.clone(), tokio::sync::mpsc::unbounded_channel().0, Guildes::nouvelles(vec![], 1)).unwrap();
    let ici = r.place("marche_2").unwrap();
    let mut lus = vec![];
    for i in 0..2 {
        let mut p = Perso::nouveau(r, format!("p{i}"), "u1".into(), &format!("Joueur {i}"), "");
        (p.niveau, p.or) = (50, 10_000);
        p.inv.fill(None);
        for (case, (id, q)) in [("epee_1", 1), ("potion_vie_1", 40), ("arc_2", 1)].into_iter().enumerate() { let mut o = Objet::simple(id, q); (o.uid, p.uid) = (p.uid, p.uid + 1); p.inv[case] = Some(o) }
        let (sortie, lu) = tokio::sync::mpsc::channel(4000);
        lus.push(lu);
        m.entrer(Box::new(p), ["fr", "en"][i].into(), Lien { numero: i as u64, sortie, couper: Default::default() });
        m.joueurs[i].moi.pos = ici;
    }
    let ordre = |m: &mut Monde, qui: usize, o: V| { m.obeir(Ordre::Commande(qui as u64, o)); m.avancer() };
    let vue = |m: &Monde, qui: usize| m.vue_du_marche(&m.joueurs[qui]);
    let noms = |m: &Monde, qui: usize| -> Vec<String> { vue(m, qui).get("lots").liste().iter().map(|l| l.liste()[1].get("id").texte().to_owned()).collect() };
    for (case, prix) in [(0, 500), (1, 80), (2, 300)] {
        let uid = m.joueurs[0].perso.inv[case].as_ref().unwrap().uid;
        ordre(&mut m, 0, dico! { "k" => "market_put", "i" => case as i64, "u" => uid, "prix" => prix });
    }
    assert_eq!((m.joueurs[0].perso.or, m.etals.caisses()), (10_000 - 88, 88), "10 % du prix, dans la caisse");
    for (o, attendu) in [(dico! { "k" => "market_list" }, vec!["arc_2", "potion_vie_1", "epee_1"]), (dico! { "k" => "market_list", "tri" => "prix" }, vec!["potion_vie_1", "arc_2", "epee_1"]), (dico! { "k" => "market_list", "famille" => "arme", "tri" => "cher" }, vec!["epee_1", "arc_2"]),
        (dico! { "k" => "market_list", "degre" => 2 }, vec!["arc_2"]), (dico! { "k" => "market_list", "sceau" => 1 }, vec![]), (dico! { "k" => "market_list", "q" => "zzz" }, vec![])] {
        ordre(&mut m, 1, o.clone());
        assert_eq!(noms(&m, 1), attendu, "{o:?}");
    }
    // Chacun cherche dans sa langue, sans se soucier des accents.
    for (qui, lg) in [(0, "fr"), (1, "en")] {
        let mot = r.textes.lire(crate::regles::t(&r.objet("epee_1")["label"]), lg).to_uppercase();
        ordre(&mut m, qui, dico! { "k" => "market_list", "q" => &mot });
        assert_eq!(noms(&m, qui), ["epee_1"], "{mot}");
    }
    let epee = vue(&m, 1).get("lots").liste()[0].liste()[0].ent().unwrap();
    // Le vendeur change son prix : il paie la taxe qui manque, et la ville ne lui rend que la moitié de ce qui est en trop. Un autre ne peut pas y toucher.
    for (qui, prix, or, caisse) in [(0, 900, 10_000 - 128, 128), (0, 900, 10_000 - 128, 128), (1, 100, 10_000 - 128, 128), (0, 0, 10_000 - 128, 128), (0, 500, 10_000 - 108, 108)] {
        ordre(&mut m, qui, dico! { "k" => "market_price", "id" => epee, "prix" => prix });
        assert_eq!((m.joueurs[0].perso.or, m.etals.caisses()), (or, caisse), "{qui} demande {prix}");
    }
    // Il reprend l'arc : la moitié de la taxe revient avec.
    let arc = m.etals.tous().find(|l| l.objet.id == "arc_2").unwrap().id;
    ordre(&mut m, 0, dico! { "k" => "market_take", "id" => arc });
    assert_eq!((m.joueurs[0].perso.or, m.etals.caisses(), m.joueurs[0].perso.combien("arc_2")), (10_000 - 93, 93, 1));
    // Le prix a monté depuis que l'acheteur l'a vu : refusé.
    ordre(&mut m, 1, dico! { "k" => "market_buy", "id" => epee, "prix" => 499 });
    assert_eq!((noms(&m, 1).len(), m.joueurs[1].perso.or), (1, 10_000));
    // Il a baissé : accepté, au nouveau prix.
    ordre(&mut m, 1, dico! { "k" => "market_buy", "id" => epee, "prix" => 900 });
    assert!(noms(&m, 1).is_empty() && m.joueurs[1].perso.or == 9_500 && m.joueurs[1].perso.combien("epee_1") == 2);
    assert_eq!(vue(&m, 0).get("or").ent(), Some(500));
    ordre(&mut m, 0, dico! { "k" => "market_or" });
    assert_eq!((m.joueurs[0].perso.or, vue(&m, 0).get("miens").liste().len()), (10_000 - 93 + 500, 1));
    // 40 potions pour 80 or : il en prend 3, puis 2. Entre les deux, le vendeur ne veut plus les vendre qu'en lot.
    let potions = m.etals.tous().next().unwrap().id;
    for (qui, o, en_lot, or, reste) in [
        (1, dico! { "k" => "market_buy", "id" => potions, "n" => 3, "prix" => 6 }, 3, 9_494, (37, 74)),
        (1, dico! { "k" => "market_buy", "id" => potions, "n" => 38, "prix" => 500 }, 3, 9_494, (37, 74)),
        (0, dico! { "k" => "market_price", "id" => potions, "prix" => 74, "unite" => false }, 3, 9_494, (37, 74)),
        (1, dico! { "k" => "market_buy", "id" => potions, "n" => 2, "prix" => 4 }, 3, 9_494, (37, 74)),
        (0, dico! { "k" => "market_price", "id" => potions, "prix" => 74, "unite" => true }, 3, 9_494, (37, 74)),
        (1, dico! { "k" => "market_buy", "id" => potions, "n" => 2, "prix" => 3 }, 3, 9_494, (37, 74)),
        (1, dico! { "k" => "market_buy", "id" => potions, "n" => 2, "prix" => 4 }, 5, 9_490, (35, 70)),
    ] {
        ordre(&mut m, qui, o.clone());
        let l = m.etals.tous().find(|l| l.id == potions).unwrap();
        let vendus: Vec<i64> = m.etals.tous().filter(|l| l.de == potions).map(|l| l.objet.q).collect();
        assert_eq!((vendus, m.joueurs[1].perso.combien("potion_vie_1"), m.joueurs[1].perso.or, (l.objet.q, l.prix)), (vec![en_lot], 40 + en_lot, or, reste), "{o:?}");
    }
    ordre(&mut m, 0, dico! { "k" => "market_or" });
    assert_eq!((m.joueurs[0].perso.or, vue(&m, 0).get("miens").liste().len()), (10_000 - 93 + 510, 1));
    m.joueurs[1].moi.pos = ici.plus(Point::new(900.0, 0.0), 1.0);
    for _ in 0..6 { m.avancer() }
    assert!(m.joueurs[1].au_marche.is_none() && matches!(vue(&m, 1), V::Dico(d) if d.is_empty()));
}

/// Dans une vraie base (vide), si BASE_ESSAI en donne une : le marché revient tel qu'il était après un redémarrage.
#[tokio::test]
async fn marche_dans_la_base() {
    use crate::{etals::{Cite, Vente}, registre::{self, Garde, Rangee}};
    let Ok(adresse) = std::env::var("BASE_ESSAI") else { return eprintln!("BASE_ESSAI absent : base pas essayée") };
    let base = sqlx::PgPool::connect(&adresse).await.unwrap();
    sqlx::migrate!().run(&base).await.unwrap();
    let s = socle();
    let r = &s.regles;
    let (vers, fini) = registre::ouvrir(base.clone());
    for i in 0..2 {
        let (a, reponse) = tokio::sync::oneshot::channel();
        assert!(vers.send(Demande::Creer(Box::new(Perso::nouveau(r, format!("p{i}"), "u1".into(), "Moi", "")), a)).is_ok());
        assert!(reponse.await.unwrap().unwrap());
    }
    let lot = |id: i64, vendeur: &str, vendu| -> Lot { serde_json::from_value(serde_json::json!({ "id": id, "vendeur": vendeur, "nom": "Moi", "ville": "ville_1", "taxe": 5, "objet": Objet::simple("gelee", 3), "prix": 50, "quand": 1, "vendu": vendu })).unwrap() };
    let ecrit = |table, id: &str, v: serde_json::Value| Rangee { table, id: id.into(), donnees: Some(v.to_string()) };
    let vente = Some(Vente { a: "Lui".into(), perso: "p1".into(), quand: 2 });
    let mut p = Perso::nouveau(r, "p0".into(), "u1".into(), "Moi", "");
    (p.version, p.or) = (9, 77);
    let mut l: Vec<Rangee> = [lot(8, "p0", None), lot(9, "p0", vente), lot(10, "p0", None), lot(11, "parti", None)].iter().map(|x| ecrit("marche", &x.id.to_string(), serde_json::json!(x))).collect();
    l.push(ecrit("villes", "ville_1", serde_json::json!(Cite { caisse: 20, guilde: "g3".into(), taxe: Some(0.05) })));
    assert!(vers.send(Demande::Sauver(vec![Garde { perso: p, journal: Some("{\"faits\":[[\"marche or\",[9],50]]}".into()), cadeaux: vec![] }], l)).is_ok());
    assert!(vers.send(Demande::Sauver(vec![], vec![Rangee { table: "marche", id: "10".into(), donnees: None }, ecrit("villes", "ville_1", serde_json::json!(Cite { caisse: 25, ..Default::default() }))])).is_ok());
    assert!(vers.send(Demande::Fermer).is_ok());
    fini.await.unwrap();
    let e = registre::etals(&base, r).await.unwrap();
    // Celui d'un personnage qui n'existe plus n'est plus en vente.
    assert_eq!((e.tous().map(|l| (l.id, l.vendu.is_some())).collect::<Vec<_>>(), e.caisses(), e.or_de("p0"), e.prochain()), (vec![(8, false), (9, true)], 25, 50, 12));
    let or: f64 = sqlx::query_scalar("select (donnees->>'or')::float8 from personnages where id = 'p0'").fetch_one(&base).await.unwrap();
    assert_eq!(or, 77.0);
}
