//! Le marché des joueurs. Chacun y dépose ce qu'il veut vendre, avec son prix ; les autres l'achètent, même quand il n'est pas là.
//! Il n'y a qu'un marché : le stand de chaque ville montre les mêmes objets. Déposer coûte une part du prix, qui va dans la caisse de la ville.
//! Changer un prix ajuste cette part : on paie ce qui manque, mais la ville ne rend qu'une partie de ce qui est en trop. Pareil en reprenant l'objet.
//! Une pile se vend aussi à l'unité, si son vendeur le veut bien : ce qui part devient un lot vendu à part, et le reste garde le reste du prix.
//! L'or d'une vente attend au marché que le vendeur vienne le prendre. Les chiffres sont dans regles.json (« marche »).
//! Un objet, l'or et ceux qui se les passent sont toujours sauvegardés ensemble.
use crate::{catalogue::entier, groupes::refus, guildes::heure, joueur::Joueur, monde::Monde, objets::{Refus, sac_plein}, perso::Objet, quetes::est_objet_de_quete, registre::Rangee, regles::{Regles, n, t}};
use commun::{dico, langue::{LANGUES, brut, m}, liste, variant::V};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Vente { pub a: String, pub perso: String, pub quand: i64 }

/// Un objet déposé. Vendu, il ne reste que son or à prendre.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Lot {
    pub id: i64,
    pub vendeur: String,
    pub nom: String,
    /// La ville où il a été déposé, et la taxe payée pour le prix d'aujourd'hui.
    pub ville: String,
    #[serde(deserialize_with = "entier")] pub taxe: i64,
    pub objet: Objet,
    /// Pour toute la pile.
    #[serde(deserialize_with = "entier")] pub prix: i64,
    pub quand: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub vendu: Option<Vente>,
    /// Une pile : on peut n'en acheter qu'une partie. Sinon, tout le lot ou rien.
    #[serde(default = "oui")] pub unite: bool,
    /// Une partie vendue d'un autre lot : le numéro de celui-là.
    #[serde(default, skip_serializing_if = "est_nul")] pub de: i64,
    /// Son nom dans chaque langue, sans accents : pour chercher.
    #[serde(skip)] noms: Vec<String>,
}

/// Ce que garde une ville. Personne ne peut encore la prendre : « guilde » et « taxe » attendent les batailles de guildes.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cite {
    #[serde(default, deserialize_with = "entier")] pub caisse: i64,
    /// Le numéro de la guilde qui la tient, et la taxe qu'elle a choisie.
    #[serde(default)] pub guilde: String,
    #[serde(default)] pub taxe: Option<f64>,
}

#[derive(Default)]
pub struct Etals { lots: BTreeMap<i64, Lot>, villes: BTreeMap<String, Cite>, prochain: i64, a_ecrire: BTreeSet<i64>, villes_a_ecrire: BTreeSet<String>, /** Change à chaque mouvement. */ tour: u64 }

/// Ce qu'un joueur regarde au marché.
#[derive(Clone, Default)]
pub struct Visite { ville: String, texte: String, famille: String, degre: i64, sceau: i64, tri: String, page: usize, /** Le numéro de sa demande : son jeu reconnaît la réponse. */ n: i64, /** Le marché tel qu'il l'a vu en dernier. */ tour: u64 }

fn oui() -> bool { true }
fn est_nul(n: &i64) -> bool { *n == 0 }
fn regle(r: &Regles, k: &str) -> f64 { r.nombre("marche", k, 0.0) }

/// Sans majuscules ni accents : « epee » trouve « Épée ».
fn simple(t: &str) -> String {
    let mut s = String::new();
    for c in t.to_lowercase().chars() {
        match c {
            'à' | 'â' | 'ä' => s.push('a'), 'é' | 'è' | 'ê' | 'ë' => s.push('e'), 'î' | 'ï' => s.push('i'), 'ô' | 'ö' => s.push('o'), 'ù' | 'û' | 'ü' => s.push('u'), 'ç' => s.push('c'),
            'œ' => s.push_str("oe"), '’' => s.push('\''), c => s.push(c),
        }
    }
    s
}

/// Le rayon où se range cet objet (rpg_marche_ui.gd, FAMILLES).
fn famille(r: &Regles, id: &str) -> &'static str {
    match t(&r.objet(id)["type"]) {
        "arme" => "arme", "armure" => "armure", "bijou" => "bijou",
        "elixir" | "tablette" | "element" | "poudre" => "alchimie",
        "potion" | "pilule" | "parchemin" => "conso",
        "monture" | "transport" | "familier" => "compagnon",
        _ => "divers",
    }
}

impl Cite {
    /// La part du prix à payer pour déposer un objet ici.
    pub fn part(&self, r: &Regles) -> f64 {
        let (min, max) = (regle(r, "taxe_min"), regle(r, "taxe_max"));
        match self.taxe.filter(|_| !self.guilde.is_empty()) { Some(x) => x.clamp(min, max.max(min)), None => regle(r, "taxe").max(0.0) }
    }
}
/// Arrondi au-dessus, sans les poussières des virgules : 10 % de 70, c'est 7. Pareil dans le jeu : rpg_marche_ui.gd, taxe.
fn taxe(part: f64, prix: i64) -> i64 { (prix as f64 * part - 1e-6).ceil().max(0.0) as i64 }
/// Le prix baisse, ou l'objet est repris (nouveau : 0) : la taxe payée en trop, et ce que la ville en rend. Pareil dans le jeu : rpg_marche_ui.gd, rendu.
fn rendu(r: &Regles, taxe: i64, ancien: i64, nouveau: i64) -> (i64, i64) {
    let trop = (taxe as i128 * (ancien - nouveau) as i128 / ancien.max(1) as i128) as i64;
    (trop, (trop as f64 * regle(r, "remboursement").clamp(0.0, 1.0) + 1e-6).floor() as i64)
}
/// Ce que coûtent n objets d'une pile, arrondi au-dessus. Le reste de la pile garde le reste du prix : vendue petit à petit, elle rapporte
/// exactement son prix, et l'unité ne devient jamais plus chère. Pareil dans le jeu : rpg_marche_ui.gd, cout.
pub fn cout(prix: i64, q: i64, n: i64) -> i64 { let q = q.max(1) as i128; ((prix as i128 * n as i128 + q - 1) / q) as i64 }
fn prix_permis(r: &Regles, prix: i64) -> Refus {
    let max = regle(r, "prix_max") as i64;
    if (1..=max).contains(&prix) { Ok(()) } else { Err(m("jeu.marche_prix", &[&max.to_string()])) }
}

impl Etals {
    pub fn nouveaux(r: &Regles, lots: Vec<Lot>, villes: BTreeMap<String, Cite>, prochain: i64) -> Self {
        let mut e = Self { villes, prochain, tour: 1, ..Default::default() };
        for mut l in lots { l.nommer(r); e.lots.insert(l.id, l); }
        e
    }
    #[cfg(test)]
    pub fn tous(&self) -> impl Iterator<Item = &Lot> { self.lots.values() }
    #[cfg(test)]
    pub fn prochain(&self) -> i64 { self.prochain }
    #[cfg(test)]
    pub fn caisses(&self) -> i64 { self.villes.values().map(|v| v.caisse).sum() }

    fn part(&self, r: &Regles, ville: &str) -> f64 { self.villes.get(ville).cloned().unwrap_or_default().part(r) }
    fn change(&mut self, id: i64) { self.a_ecrire.insert(id); self.tour += 1 }
    fn numero(&mut self) -> i64 { let id = self.prochain.max(1); self.prochain = id + 1; id }
    /// Une partie d'un lot est vendue. Le même acheteur qui revient : une seule ligne pour le vendeur.
    fn vendre_une_partie(&mut self, mut v: Lot) {
        let acheteur = |l: &Lot| l.vendu.as_ref().map(|x| x.perso.clone());
        let id = if let Some(l) = self.lots.values_mut().find(|l| l.de == v.de && l.vendu.is_some() && acheteur(l) == acheteur(&v)) {
            (l.objet.q, l.prix, l.vendu) = (l.objet.q + v.objet.q, l.prix + v.prix, v.vendu);
            l.id
        } else {
            v.id = self.numero();
            let id = v.id;
            self.lots.insert(id, v);
            id
        };
        self.change(id);
    }
    /// Une taxe entre dans la caisse d'une ville, ou en ressort.
    fn verser(&mut self, ville: &str, combien: i64) {
        if combien == 0 { return }
        let caisse = &mut self.villes.entry(ville.into()).or_default().caisse;
        *caisse = (*caisse + combien).max(0);
        self.villes_a_ecrire.insert(ville.into());
    }
    fn de<'a>(&'a self, perso: &'a str) -> impl Iterator<Item = &'a Lot> { self.lots.values().filter(move |l| l.vendeur == perso) }
    /// L'or de ses ventes, qui l'attend.
    pub fn or_de(&self, perso: &str) -> i64 { self.de(perso).filter(|l| l.vendu.is_some()).map(|l| l.prix).sum() }

    /// Ce qui a bougé depuis la dernière sauvegarde.
    pub fn a_garder(&mut self) -> Vec<Rangee> {
        let lots = std::mem::take(&mut self.a_ecrire).into_iter().map(|id| Rangee { table: "marche", id: id.to_string(), donnees: self.lots.get(&id).map(|l| json!(l).to_string()) });
        let villes = std::mem::take(&mut self.villes_a_ecrire).into_iter().map(|id| Rangee { table: "villes", donnees: Some(json!(self.villes[&id]).to_string()), id });
        lots.chain(villes).collect()
    }

    /// Un personnage supprimé n'a plus rien au marché.
    pub fn oublier(&mut self, perso: &str) {
        let l: Vec<i64> = self.de(perso).map(|l| l.id).collect();
        for id in l { self.lots.remove(&id); self.change(id) }
    }

    /// Ce que ce joueur cherche, dans l'ordre qu'il a choisi.
    fn chercher(&self, r: &Regles, v: &Visite, langue: &str) -> Vec<&Lot> {
        let lg = LANGUES.iter().position(|l| *l == langue).unwrap_or(0);
        let mut l: Vec<&Lot> = self.lots.values().rev().filter(|l| {
            let d = r.objet(&l.objet.id);
            l.vendu.is_none() && (v.famille.is_empty() || v.famille == famille(r, &l.objet.id)) && (v.degre == 0 || v.degre == n(&d["degre"], 0.0) as i64)
                && (v.sceau < 0 || v.sceau == l.objet.rar) && l.noms.get(lg).is_none_or(|x| x.contains(&v.texte))
        }).collect();
        let unite = |l: &Lot| l.prix as f64 / l.objet.q.max(1) as f64;
        let niveau = |l: &Lot| (n(&r.objet(&l.objet.id)["niveau"], 0.0) as i64, l.objet.plus);
        match v.tri.as_str() {   // sinon, les derniers déposés d'abord
            "prix" => l.sort_by(|a, b| unite(a).total_cmp(&unite(b))),
            "cher" => l.sort_by(|a, b| unite(b).total_cmp(&unite(a))),
            "niveau" => l.sort_by_key(|l| std::cmp::Reverse(niveau(l))),
            _ => {}
        }
        l
    }
}

impl Lot {
    fn nommer(&mut self, r: &Regles) { self.noms = LANGUES.iter().map(|lg| simple(&r.textes.lire(&self.objet.nom(r), lg))).collect() }
    /// Il faut au moins une pièce d'or par objet : sinon, le lot entier.
    pub fn divisible(&self) -> bool { self.unite && self.objet.q > 1 && self.prix >= self.objet.q }
    fn quoi(&self, r: &Regles) -> String { let nom = self.objet.nom(r); if self.objet.q > 1 { format!("{nom} ×{}", self.objet.q) } else { nom } }
}

impl Monde {
    pub fn ordre_du_marche(&mut self, i: usize, k: &str, c: &V) -> Refus {
        if k == "market_close" { self.joueurs[i].quitter_le_marche(); return Ok(()) }
        let Some(ville) = self.pnjs.a_cote(&self.s.carte, self.joueurs[i].moi.pos, |p| p.marche).map(|p| p.ville.clone()) else { return refus("jeu.marche_pas_pres") };
        let id = c.get("id").ent().unwrap_or(0);
        let fait = match k {
            "market_list" => {
                let e = |k: &str, defaut: i64| c.get(k).ent().unwrap_or(defaut);
                self.joueurs[i].au_marche = Some(Box::new(Visite { ville, texte: simple(brut(c.get("q").texte()).trim()).chars().take(40).collect(), famille: c.get("famille").texte().into(), degre: e("degre", 0), sceau: e("sceau", -1),
                    tri: c.get("tri").texte().into(), page: e("page", 0).max(0) as usize, n: e("n", 0), tour: 0 }));
                Ok(())
            }
            "market_put" => self.deposer(i, &ville, c),
            "market_buy" => self.acheter_au_marche(i, id, c),
            "market_price" => self.changer_le_prix(i, id, c),
            "market_take" => self.reprendre_du_marche(i, id),
            "market_or" => self.encaisser(i),
            _ => Ok(()),
        };
        // Même refusé : ce qu'il voyait n'était peut-être plus vrai.
        self.joueurs[i].marche_a_montrer = true;
        fait
    }

    fn deposer(&mut self, i: usize, ville: &str, c: &V) -> Refus {
        let s = self.s.clone();
        let (r, j, e) = (&s.regles, &mut self.joueurs[i], &mut self.etals);
        let case = j.perso.case_ou_refus(c.get("i").ent().unwrap_or(-1))?;
        let o = j.perso.inv[case].as_ref().expect("case pleine");
        let q = c.get("n").ent().unwrap_or(o.q);
        // Son sac a pu bouger depuis son image : on ne vend jamais autre chose que ce qu'il a choisi.
        if c.get("u").ent() != Some(o.uid) || !(1..=o.q).contains(&q) { return refus("jeu.marche_objet_bouge") }
        if est_objet_de_quete(r, &o.id) { return refus("jeu.objet_de_quete") }
        let (prix, lots_max) = (c.get("prix").ent().unwrap_or(0), regle(r, "lots_max") as usize);
        prix_permis(r, prix)?;
        if e.de(&j.perso.id).filter(|l| l.vendu.is_none()).count() >= lots_max { return Err(m("jeu.marche_plein", &[&lots_max.to_string()])) }
        let taxe = taxe(e.part(r, ville), prix);
        if j.perso.or < taxe { return Err(m("jeu.marche_taxe_trop_chere", &[&taxe.to_string()])) }

        let objet = Objet { q, ..o.clone() };
        j.perso.inv[case] = (o.q > q).then(|| Objet { q: o.q - q, ..o.clone() });
        if taxe > 0 { j.payer(-taxe, "marche taxe") }
        e.verser(ville, taxe);
        let id = e.numero();
        j.journal.fait(json!(["marche +objet", id, objet, prix]));
        (j.change, j.a_sauver, j.urgent) = (true, true, true);
        let mut lot = Lot { id, vendeur: j.perso.id.clone(), nom: j.perso.nom.clone(), ville: ville.into(), taxe, objet, prix, quand: heure() as i64, vendu: None, unite: c.get("unite").vrai(true), de: 0, noms: vec![] };
        lot.nommer(r);
        let quoi = lot.quoi(r);
        e.lots.insert(id, lot);
        e.change(id);
        self.dire(i, "jeu.marche_depose", &[&quoi, &prix.to_string(), &taxe.to_string()], "ok");
        Ok(())
    }

    /// « n » : combien il en veut (sinon, tout). « prix » : ce qu'il croit payer ; le vendeur a pu changer son prix entre-temps.
    fn acheter_au_marche(&mut self, i: usize, id: i64, c: &V) -> Refus {
        let s = self.s.clone();
        let (r, j) = (&s.regles, &mut self.joueurs[i]);
        let Some(lot) = self.etals.lots.get_mut(&id).filter(|l| l.vendu.is_none()) else { return refus("jeu.marche_parti") };
        if lot.vendeur == j.perso.id { return refus("jeu.marche_le_mien") }
        let reste = lot.objet.q;
        let q = c.get("n").ent().unwrap_or(reste).max(1);
        if q > reste { return Err(m("jeu.marche_reste", &[&reste.to_string()])) }
        if q < reste && !lot.divisible() { return refus("jeu.marche_en_lot") }
        let prix = cout(lot.prix, reste, q);
        if prix > c.get("prix").ent().unwrap_or(0) { return refus("jeu.marche_prix_change") }
        if j.perso.or < prix { return Err(m("jeu.marche_trop_cher", &[&prix.to_string()])) }
        let objet = Objet { q, ..lot.objet.clone() };
        if j.perso.reprendre_un_objet(r, objet.clone(), true).is_some() { return Err(sac_plein()) }
        j.payer(-prix, "marche achat");
        j.journal.fait(json!(["marche achat", id, objet, prix, lot.vendeur]));
        j.urgent = true;
        let moi = j.perso.nom.clone();
        let (vendeur, vendu) = (lot.vendeur.clone(), Some(Vente { a: moi.clone(), perso: j.perso.id.clone(), quand: heure() as i64 }));
        let quoi = if q == reste {
            lot.vendu = vendu;
            lot.quoi(r)
        } else {
            let part = Lot { objet, prix, taxe: 0, vendu, de: id, ..lot.clone() };
            // La taxe de ce qui est vendu reste à la ville : elle ne sera plus jamais rendue.
            lot.taxe -= (lot.taxe as i128 * prix as i128 / lot.prix as i128) as i64;
            (lot.prix, lot.objet.q) = (lot.prix - prix, reste - q);
            let quoi = part.quoi(r);
            self.etals.vendre_une_partie(part);
            quoi
        };
        let prix = prix.to_string();
        self.etals.change(id);
        self.dire(i, "jeu.marche_achete", &[&quoi, &prix], "ok");
        if let Some(k) = self.joueurs.iter().position(|j| j.perso.id == vendeur) { self.dire(k, "jeu.marche_vendu", &[&moi, &quoi, &prix], "ok") }
        Ok(())
    }

    /// Plus cher : il paie la taxe qui manque. Moins cher : la ville lui rend une partie de ce qu'il a payé en trop.
    /// Il peut aussi changer d'avis sur la vente à l'unité.
    fn changer_le_prix(&mut self, i: usize, id: i64, c: &V) -> Refus {
        let s = self.s.clone();
        let (r, j, e) = (&s.regles, &mut self.joueurs[i], &mut self.etals);
        let Some(lot) = e.lots.get(&id).filter(|l| l.vendu.is_none() && l.vendeur == j.perso.id) else { return refus("jeu.marche_parti") };
        let (prix, unite, changee) = (c.get("prix").ent().unwrap_or(0), c.get("unite").vrai(lot.unite), c.get("unite").vrai(lot.unite) != lot.unite);
        prix_permis(r, prix)?;
        let (ancien, ville, quoi, part) = (lot.prix, lot.ville.clone(), lot.quoi(r), e.part(r, &lot.ville));
        if prix == ancien {
            if !changee { return Ok(()) }
            e.lots.get_mut(&id).expect("vu juste avant").unite = unite;
            e.change(id);
            (j.a_sauver, j.urgent) = (true, true);
            self.dire(i, if unite { "jeu.marche_a_l_unite" } else { "jeu.marche_lot_seul" }, &[&quoi], "ok");
            return Ok(())
        }
        // Ce qui entre dans son or (moins : il paie), et la taxe qui compte désormais pour cet objet.
        let (or, payee) = if prix > ancien {
            let plus = taxe(part, prix) - taxe(part, ancien);
            (-plus, lot.taxe + plus)
        } else {
            let (trop, rendu) = rendu(r, lot.taxe, ancien, prix);
            (rendu, lot.taxe - trop)
        };
        if j.perso.or < -or { return Err(m("jeu.marche_taxe_trop_chere", &[&(-or).to_string()])) }
        if or != 0 { j.payer(or, if or < 0 { "marche taxe" } else { "marche taxe rendue" }) }
        e.verser(&ville, -or);
        j.journal.fait(json!(["marche prix", id, ancien, prix, or]));
        (j.change, j.a_sauver, j.urgent) = (true, true, true);
        let lot = e.lots.get_mut(&id).expect("vu juste avant");
        (lot.prix, lot.taxe, lot.unite) = (prix, payee, unite);
        e.change(id);
        self.dire(i, if prix > ancien { "jeu.marche_prix_monte" } else { "jeu.marche_prix_baisse" }, &[&quoi, &prix.to_string(), &or.abs().to_string()], "ok");
        Ok(())
    }

    fn reprendre_du_marche(&mut self, i: usize, id: i64) -> Refus {
        let s = self.s.clone();
        let (r, j) = (&s.regles, &mut self.joueurs[i]);
        let Some(lot) = self.etals.lots.get(&id).filter(|l| l.vendu.is_none() && l.vendeur == j.perso.id) else { return refus("jeu.marche_parti") };
        if j.perso.reprendre_un_objet(r, lot.objet.clone(), true).is_some() { return Err(sac_plein()) }
        let (quoi, ville, or) = (lot.quoi(r), lot.ville.clone(), rendu(r, lot.taxe, lot.prix, 0).1);
        if or > 0 { j.payer(or, "marche taxe rendue") }
        j.journal.fait(json!(["marche -objet", id, lot.objet, or]));
        (j.change, j.a_sauver, j.urgent) = (true, true, true);
        self.etals.verser(&ville, -or);
        self.etals.lots.remove(&id);
        self.etals.change(id);
        self.dire(i, "jeu.marche_repris", &[&quoi, &or.to_string()], "ok");
        Ok(())
    }

    /// Tout l'or de ses ventes, d'un coup.
    fn encaisser(&mut self, i: usize) -> Refus {
        let j = &mut self.joueurs[i];
        let (or, vendus) = (self.etals.or_de(&j.perso.id), self.etals.de(&j.perso.id).filter(|l| l.vendu.is_some()).map(|l| l.id).collect::<Vec<_>>());
        if vendus.is_empty() { return refus("jeu.marche_pas_d_or") }
        j.payer(or, "marche vente");
        j.journal.fait(json!(["marche or", vendus, or]));
        j.urgent = true;
        for id in vendus { self.etals.lots.remove(&id); self.etals.change(id) }
        self.dire(i, "jeu.marche_or", &[&or.to_string()], "ok");
        Ok(())
    }

    /// Une fois par seconde : ceux qui regardent le marché voient ce qui a changé.
    pub fn rafraichir_le_marche(&mut self) {
        let tour = self.etals.tour;
        for j in &mut self.joueurs { if let Some(v) = &mut j.au_marche && v.tour != tour { (v.tour, j.marche_a_montrer) = (tour, true) } }
    }

    /// Vide : il n'est pas au marché.
    pub fn vue_du_marche(&self, j: &Joueur) -> V {
        let (r, e) = (&self.s.regles, &self.etals);
        let Some(v) = &j.au_marche else { return V::Dico(vec![]) };
        let (l, par_page) = (e.chercher(r, v, &j.langue), (regle(r, "par_page") as usize).max(1));
        let pages = l.len().div_ceil(par_page).max(1);
        let page = v.page.min(pages - 1);
        let lots: Vec<V> = l.iter().skip(page * par_page).take(par_page).map(|l| liste![l.id, V::from(&json!(l.objet)), l.prix, &l.nom, l.vendeur == j.perso.id, l.divisible()]).collect();
        let miens: Vec<V> = e.de(&j.perso.id).map(|l| liste![l.id, V::from(&json!(l.objet)), l.prix, l.vendu.as_ref().map_or("", |x| &x.a), l.taxe, e.part(r, &l.ville), l.unite]).collect();
        dico! { "n" => v.n, "ville" => &v.ville, "taxe" => e.part(r, &v.ville), "caisse" => e.villes.get(&v.ville).map_or(0, |x| x.caisse), "lots" => lots, "total" => l.len(), "page" => page, "pages" => pages, "miens" => miens, "or" => e.or_de(&j.perso.id) }
    }
}

impl Joueur {
    pub fn quitter_le_marche(&mut self) { if self.au_marche.take().is_some() { self.marche_a_montrer = true } }
}

#[cfg(test)]
mod essais {
    use super::*;
    #[test]
    fn taxe_des_villes() {
        let s = crate::essais::socle();
        let r = &s.regles;
        let (defaut, max) = (regle(r, "taxe"), regle(r, "taxe_max"));
        let cite = |guilde: &str, taxe| Cite { caisse: 0, guilde: guilde.into(), taxe }.part(r);
        assert_eq!([cite("", None), cite("", Some(0.05)), cite("g1", None), cite("g1", Some(0.05)), cite("g1", Some(0.9))], [defaut, defaut, defaut, 0.05, max]);
        assert_eq!([(0.1, 70), (0.1, 1), (0.1, 0), (0.0, 500), (0.07, 100), (0.1, 1_000_000_000), (0.15, 33)].map(|(p, x)| taxe(p, x)), [7, 1, 0, 0, 7, 100_000_000, 5]);
        assert_eq!([(100, 1000, 500), (100, 1000, 0), (7, 70, 50), (7, 70, 69), (0, 500, 0), (200_000_000, 1_000_000_000, 1)].map(|(t, a, n)| rendu(r, t, a, n)), [(50, 25), (100, 50), (2, 1), (0, 0), (0, 0), (199_999_999, 99_999_999)]);
        // Vendue une par une, une pile rapporte exactement son prix, sans jamais renchérir.
        for (prix, q) in [(100, 3), (40, 40), (41, 40), (999_999_999, 97), (7, 2)] {
            let (mut p, mut total, mut avant) = (prix, 0, i64::MAX);
            for reste in (1..=q).rev() { let c = cout(p, reste, 1); assert!(c >= 1 && c <= avant, "{prix} pour {q}"); (p, total, avant) = (p - c, total + c, c) }
            assert_eq!((p, total), (0, prix));
        }
        assert_eq!(simple("Épée à Deux Mains d’Œuvre"), "epee a deux mains d'oeuvre");
    }
}
