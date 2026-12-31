//! Un personnage : ce qui est gardé dans la base, ses objets et ses caractéristiques (RpgWorld : join, _derive, item_stats...).
use crate::{catalogue::entier, objets::options_pour, quetes::{Avancee, EtatQuete}, regles::{Regles, n, t}};
use commun::{dico, langue::brut, variant::V};
use indexmap::IndexMap;
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use serde_json::{Map, Value, json};

fn entiers<'de, D: Deserializer<'de>>(d: D) -> Result<IndexMap<String, i64>, D::Error> {
    IndexMap::<String, f64>::deserialize(d)?.into_iter()
        .map(|(k, x)| if x.fract() == 0.0 { Ok((k, x as i64)) } else { Err(D::Error::custom(format!("{k} : {x} n'est pas un nombre entier"))) }).collect()
}
fn peut_etre_entiers<'de, D: Deserializer<'de>>(d: D) -> Result<Option<IndexMap<String, i64>>, D::Error> { entiers(d).map(Some) }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Objet {
    pub id: String,
    #[serde(deserialize_with = "entier")] pub q: i64,
    #[serde(deserialize_with = "entier")] pub uid: i64,
    #[serde(deserialize_with = "entier", default)] pub plus: i64,
    #[serde(deserialize_with = "entier", default)] pub rar: i64,
    /// Solidité qui reste.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub dur: Option<f64>,
    /// Stats changées sur cet exemplaire, en %.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "peut_etre_entiers")] pub bs: Option<IndexMap<String, i64>>,
    /// Options magiques (en bleu).
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "peut_etre_entiers")] pub opt: Option<IndexMap<String, i64>>,
    #[serde(flatten)] pub autres: Map<String, Value>,
}
pub type Cases = Vec<Option<Objet>>;

fn pleine() -> f64 { -1.0 }
/// Le transport sorti, et ses caisses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Convoi {
    #[serde(rename = "type")] pub genre: String,
    /// -1 : en pleine forme.
    #[serde(default = "pleine")] pub vie: f64,
    #[serde(default, deserialize_with = "entiers")] pub cargo: IndexMap<String, i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Perso {
    pub id: String,
    pub compte: String,
    pub nom: String,
    #[serde(default)] pub couleur: String,
    #[serde(deserialize_with = "entier")] pub niveau: i64,
    #[serde(deserialize_with = "entier")] pub xp: i64,
    #[serde(deserialize_with = "entier")] pub sp: i64,
    #[serde(rename = "str", deserialize_with = "entier")] pub force: i64,
    #[serde(rename = "int", deserialize_with = "entier")] pub intelligence: i64,
    #[serde(deserialize_with = "entier")] pub points: i64,
    #[serde(rename = "or", deserialize_with = "entier")] pub or: i64,
    #[serde(deserialize_with = "entier")] pub uid: i64,
    #[serde(deserialize_with = "entier", default)] pub version: i64,
    #[serde(deserialize_with = "entiers")] pub maitrises: IndexMap<String, i64>,
    #[serde(deserialize_with = "entiers")] pub competences: IndexMap<String, i64>,
    pub eq: IndexMap<String, Objet>,
    pub inv: Cases,
    pub stock: Cases,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub stock_pages: Option<Vec<Cases>>,
    /// Le sac de ses familiers : le même pour tous.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub fam_sac: Option<Cases>,
    #[serde(default, skip_serializing_if = "Option::is_none")] pub transport: Option<Convoi>,
    /// Ce qu'il a payé pour les caisses qu'il transporte : pour calculer son bénéfice.
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "peut_etre_entiers")] pub achats: Option<IndexMap<String, i64>>,
    pub quetes: IndexMap<String, EtatQuete>,
    pub pos: Vec<f64>,
    pub ville_retour: String,
    pub vie: f64,
    pub mana: f64,
    /// Tout le reste (métier, familier, programmes, morphologie...), gardé tel quel.
    #[serde(flatten)] pub autres: Map<String, Value>,
}

pub const PERSOS_MAX: usize = 5;
/// Cases à part du sac : elles n'acceptent que leur objet.
pub const SACOCHE: [&str; 5] = ["elem_feu", "elem_eau", "elem_pierre", "elem_vent", "poudre_chance"];
const COULEURS: [&str; 8] = ["#4fc3f7", "#81c784", "#ffb74d", "#e57373", "#ba68c8", "#fff176", "#f06292", "#a1887f"];
const STATS_OBJET: [&str; 12] = ["degats", "magie", "renf_phys", "renf_mag", "taux_attaque", "critique", "def_phys", "def_mag", "parade", "taux_blocage", "abs_phys", "abs_mag"];
const ABSORPTION_MAX: f64 = 50.0;
const RESISTANCES: [&str; 5] = ["res_feu", "res_glace", "res_foudre", "res_poison", "res_terre"];
const CARTE: &str = "grandes_routes";
const BARRE: usize = 10;

impl Objet {
    fn neuf(r: &Regles, id: &str, q: i64, uid: i64) -> Self {
        Self { id: id.into(), q, uid, plus: 0, rar: 0, dur: Some(n(&r.objet(id)["durabilite"], 0.0)), bs: None, opt: None, autres: Map::new() }
    }
    pub fn casse(&self, r: &Regles) -> f64 { if self.dur.unwrap_or(1.0) <= 0.0 && r.objet(&self.id).get("durabilite").is_some() { 0.3 } else { 1.0 } }
    fn tirage(&self, k: &str) -> f64 { 1.0 + self.bs.as_ref().and_then(|b| b.get(k)).copied().unwrap_or(0) as f64 / 100.0 }
    fn option(&self, k: &str) -> f64 { self.opt.as_ref().and_then(|o| o.get(k)).copied().unwrap_or(0) as f64 }
    /// Ce que le +N, le sceau et l'usure font aux valeurs.
    fn bonus(&self, r: &Regles) -> f64 {
        (1.0 + n(&r.section("alchimie")["bonus_par_niveau"], 0.08) * self.plus as f64 + n(&r.rarete(self.rar)["bonus"], 0.0)) * self.casse(r)
    }
    /// Les stats de combat de cet exemplaire, sans ses options.
    pub fn stats(&self, r: &Regles) -> Vec<(&'static str, f64)> {
        let d = r.objet(&self.id);
        STATS_OBJET.iter().filter(|k| d.get(**k).is_some()).map(|k| {
            let mult = self.tirage(k) * if matches!(*k, "critique" | "taux_blocage") { self.casse(r) } else { self.bonus(r) };
            (*k, n(&d[*k], 0.0) * mult)
        }).collect()
    }
    pub fn solidite_max(&self, r: &Regles) -> f64 {
        (n(&r.objet(&self.id)["durabilite"], 0.0) * self.tirage("dur") * (1.0 + self.option("durabilite") / 100.0)
            * (1.0 - n(self.autres.get("abime").unwrap_or(&Value::Null), 0.0) / 100.0)).round()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    pub arme: String,
    pub coup_magique: bool,
    /// Le reste, dans l'ordre et avec les noms que le jeu connaît.
    pub v: IndexMap<&'static str, f64>,
}
impl Stats {
    pub fn vue(&self) -> V {
        let V::Dico(mut d) = dico!("arme" => &self.arme, "coup_magique" => self.coup_magique) else { unreachable!() };
        d.extend(self.v.iter().map(|(k, x)| (V::from(*k), V::from(*x))));
        V::Dico(d)
    }
}

/// Ce que les caractéristiques donnent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Force { pub vie_max: f64, pub mana_max: f64, pub vitesse: f64, pub stats: Stats }

impl Perso {
    pub fn nouveau(r: &Regles, id: String, compte: String, nom: &str, couleur: &str) -> Self {
        let st = r.section("stats");
        let mut p = Perso {
            id, compte, nom: brut(nom).trim().chars().take(16).collect(),
            couleur: COULEURS.iter().find(|c| **c == couleur).unwrap_or(&COULEURS[0]).to_string(),
            niveau: 1, xp: 0, sp: 0, force: n(&st["str_depart"], 10.0) as i64, intelligence: n(&st["int_depart"], 10.0) as i64, points: 0, or: 50, uid: 1, version: 0,
            maitrises: IndexMap::new(), competences: IndexMap::new(), eq: IndexMap::new(), inv: vec![None; r.places_du_sac() + SACOCHE.len()], stock: vec![],
            stock_pages: None, fam_sac: None, transport: None, achats: None, quetes: IndexMap::new(), pos: vec![], ville_retour: t(&r.section("monde")["ville_depart"]).into(), vie: -1.0, mana: -1.0,
            autres: Map::new(),
        };
        p.autres.extend([("apparence".to_owned(), json!({})), ("programmes".into(), json!({})), ("stats".into(), json!({"monstres": 0, "morts": 0})), ("briques".into(), json!(false)), ("barre_v".into(), json!(2))]);
        for (i, (id, q)) in [("epee_1", 1), ("potion_vie_1", 5)].into_iter().enumerate() {
            p.inv[i] = Some(Objet::neuf(r, id, q, p.uid));
            p.uid += 1;
        }
        p
    }

    /// Tous ses objets, où qu'ils soient.
    pub fn objets(&self) -> impl Iterator<Item = &Objet> {
        self.inv.iter().chain(&self.stock).chain(self.fam_sac.iter().flatten()).chain(self.stock_pages.iter().flatten().flatten()).flatten().chain(self.eq.values())
    }

    pub fn texte(&self, k: &str) -> &str { self.autres.get(k).and_then(Value::as_str).unwrap_or("") }

    /// À l'entrée dans le monde : un personnage d'avant un changement du jeu est remis à jour (fix_bag, fix_items, fix_tirage, rendre_rangs).
    pub fn mettre_a_jour(&mut self, r: &Regles) {
        self.ranger_la_sacoche(r);
        if self.autres.get("objets_v").and_then(Value::as_f64).unwrap_or(1.0) < 2.0 {
            self.autres.insert("objets_v".into(), 2.into());
            // Les pages en plus du coffre et le sac du familier sont venus après ce changement : leurs objets sont déjà bons.
            for o in self.inv.iter_mut().chain(&mut self.stock).flatten().chain(self.eq.values_mut()) { ancien_objet(o, r) }
        }
        let butin = r.section("butin");
        if butin["sceau_anciens"] == true && let Some(tirages) = butin["sceau_tirage"].as_array() {
            for o in self.inv.iter_mut().chain(&mut self.stock).chain(self.fam_sac.iter_mut().flatten()).chain(self.stock_pages.iter_mut().flatten().flatten()).flatten().chain(self.eq.values_mut()) {
                let Some(bs) = &mut o.bs else { continue };
                let rar = o.rar.clamp(0, 4) as usize;
                let (bas, haut) = (n(&tirages[rar][0], 0.0) as i64, n(&tirages[rar][1], 0.0) as i64);
                if rar > 0 && butin["sceau_tout"] == true {
                    for k in stats_de_base(r.objet(&o.id)) { bs.entry(k.into()).or_insert(bas); }
                }
                for v in bs.values_mut() { *v = (*v).clamp(bas, haut) }
            }
        }
        for (id, rang) in &mut self.competences {
            let d = r.competence(id);
            while d.is_object() && *rang > n(&d["rangs"], 1.0) as i64 {
                self.sp += (n(&d["sp"], 0.0) * (1.0 + 0.5 * (*rang - 1) as f64)).round() as i64;
                *rang -= 1;
            }
        }
        self.ouvrir_le_sac_du_familier(r);
        let niveau = self.niveau;
        self.autres.entry("briques").or_insert_with(|| (niveau >= 5).into());
        if self.texte("carte") != CARTE {
            self.autres.insert("carte".into(), CARTE.into());
            self.pos.clear();
        }
    }

    fn ranger_la_sacoche(&mut self, r: &Regles) {
        let places = r.places_du_sac();
        if self.inv.len() < places { self.inv.resize(places, None) }
        let mut en_trop = vec![];
        for i in places..self.inv.len() {
            if self.inv[i].as_ref().is_some_and(|o| SACOCHE.get(i - places) != Some(&o.id.as_str())) { en_trop.extend(self.inv[i].take()) }
        }
        if self.inv.len() < places + SACOCHE.len() { self.inv.resize(places + SACOCHE.len(), None) }
        for (k, id) in SACOCHE.iter().enumerate() {
            for i in 0..places {
                let Some(q) = self.inv[i].as_ref().filter(|o| o.id == *id).map(|o| o.q) else { continue };
                match &mut self.inv[places + k] {
                    None => self.inv.swap(i, places + k),
                    Some(p) if p.q + q <= r.pile(id) => { p.q += q; self.inv[i] = None }
                    _ => {}
                }
            }
        }
        for o in en_trop {
            // Sac plein : l'objet reste au bout du sac plutôt que d'être perdu.
            match self.inv[..places].iter().position(Option::is_none) { Some(i) => self.inv[i] = Some(o), None => self.inv.push(Some(o)) }
        }
    }

    pub fn calculer(&self, r: &Regles) -> Force {
        let st = r.de_la_carte("stats");
        let s = |k: &str, defaut: f64| n(&st[k], defaut);
        let niv = self.niveau as f64;
        let mut opt: IndexMap<&str, f64> = IndexMap::new();
        for o in self.eq.values() {
            for (k, v) in o.opt.iter().flatten() { *opt.entry(k).or_default() += *v as f64 }
        }
        let o = |k: &str| opt.get(k).copied().unwrap_or(0.0);
        let (force, intel) = (self.force as f64 + o("str"), self.intelligence as f64 + o("int"));
        // À mains nues ; une arme remplace ces deux valeurs.
        let mut tot: IndexMap<&str, f64> = IndexMap::from([("degats", 3.0), ("renf_phys", 6.0)]);
        let (mut arm_phys, mut arm_mag) = (0.0, 0.0);
        let (mut arme, mut genre, mut portee) = (String::new(), &Value::Null, None);
        let mut vitesse = s("vitesse", 110.0);
        for objet in self.eq.values() {
            let d = r.objet(&objet.id);
            let mut v = objet.stats(r);
            for (k, x) in &mut v {
                if matches!(*k, "taux_attaque" | "parade" | "renf_phys" | "renf_mag") { *x *= 1.0 + objet.option(k) / 100.0 }
            }
            if d["type"] == "arme" {
                arme = t(&d["arme"]).into();
                genre = &r.section("armes")[&arme];
                portee = Some(n(&genre["portee"], 40.0) * objet.tirage("portee"));
                for k in ["degats", "magie", "renf_phys", "renf_mag", "taux_attaque", "critique"] {
                    tot.insert(k, v.iter().find(|(a, _)| *a == k).map_or(0.0, |(_, x)| *x));
                }
                continue;
            }
            for (k, x) in v {
                match k { "renf_phys" => arm_phys += x, "renf_mag" => arm_mag += x, _ => *tot.entry(k).or_default() += x }
            }
            if let Some(a) = d["armure"].as_str() { vitesse = vitesse.min(s("vitesse", 110.0) * n(&r.section("armures")[a]["vitesse"], 1.0)) }
        }
        let tt = |k: &str, defaut: f64| tot.get(k).copied().unwrap_or(defaut);
        let taux = s("taux_base", 10.0) + niv;
        let maitrise = self.maitrises.get(t(&genre["arbre"])).copied().unwrap_or(0) as f64;
        let mut v: IndexMap<&'static str, f64> = IndexMap::from([
            ("str", force), ("int", intel),
            ("phys", (tt("degats", 0.0) + force * tt("renf_phys", 0.0) / 100.0) * (1.0 + r.nombre("progression", "maitrise_arme", 0.01) * maitrise)),
            ("mag", tt("magie", 0.0) + intel * tt("renf_mag", 0.0) / 100.0),
            ("def_phys", tt("def_phys", 0.0) + force * arm_phys / 100.0), ("def_mag", tt("def_mag", 0.0) + intel * arm_mag / 100.0),
            ("abs_phys", tt("abs_phys", 0.0).min(ABSORPTION_MAX)), ("abs_mag", tt("abs_mag", 0.0).min(ABSORPTION_MAX)),
            ("portee", portee.unwrap_or(40.0)), ("cadence", n(&genre["cadence"], 1.2)),
            ("taux_attaque", taux + tt("taux_attaque", 0.0)), ("parade", taux + tt("parade", 0.0)),
            ("critique", s("critique", 0.01) + (tt("critique", 4.0) + o("critique")) / 100.0),
            ("esquive", s("esquive", 0.06)), ("blocage", tt("taux_blocage", 0.0) / 100.0), ("crit_parade", o("crit_parade").min(s("crit_parade_max", 80.0))),
        ]);
        for k in RESISTANCES { v.insert(k, o(k).min(s("resistance_max", 75.0))); }
        for (id, rang) in &self.competences {
            let d = r.competence(id);
            if d["type"] == "passif" && let Some(x) = v.get_mut(t(&d["stat"])) {
                *x += n(&d["bonus"], 0.0) * (1.0 + r.nombre("progression", "rang_effet", 0.1) * (*rang as f64 - 1.0).max(0.0));
            }
        }
        Force {
            vie_max: s("vie_base", 0.0) + s("vie_niveau", 0.0) * niv + s("vie_str", 0.0) * force + o("vie"),
            mana_max: s("mana_base", 0.0) + s("mana_niveau", 0.0) * niv + s("mana_int", 0.0) * intel + o("mana"),
            vitesse, stats: Stats { arme, coup_magique: genre["coup_magique"] == true, v },
        }
    }

    /// L'équipement que les autres voient ; à la fin, la rareté de chaque pièce, pour les reflets.
    pub fn allure(&self) -> V {
        let mut raretes = String::new();
        let mut l: Vec<V> = ["arme", "casque", "torse", "secondaire", "bottes", "pantalon", "epaules", "gants"].iter().map(|s| {
            let o = self.eq.get(*s);
            raretes += &o.map_or(0, |o| o.rar.clamp(0, 9)).to_string();
            V::from(o.map_or("", |o| o.id.as_str()))
        }).collect();
        l.push(raretes.into());
        V::Liste(l)
    }

    /// Barre de raccourcis : la sienne, ou celle de départ (potions, compétences). Un personnage d'avant le 31/12/2026 (sans « barre_v »)
    /// garde la case du parchemin de retour, qu'on lui donnait au départ.
    pub fn barre(&self, r: &Regles) -> V {
        if let Some(Value::Array(b)) = self.autres.get("barre") && b.len() == BARRE { return V::from(&Value::Array(b.clone())) }
        let ancien = self.autres.get("barre_v").is_none_or(|v| n(v, 1.0) < 2.0);
        let mut l: Vec<V> = ["potion_vie_1", "potion_mana_1", "parchemin_retour"][..if ancien { 3 } else { 2 }].iter().map(|id| dico! { "t" => "item", "id" => *id }).collect();
        for (id, d) in r.section("competences").as_object().into_iter().flatten() {
            if self.competences.contains_key(id) && d["type"] != "passif" && l.len() < 9 { l.push(dico! { "t" => "skill", "id" => id }) }
        }
        l.resize(BARRE, V::Dico(vec![]));
        V::Liste(l)
    }

    pub fn changer_la_barre(&mut self, b: &V) -> bool {
        let V::Liste(b) = b else { return false };
        if b.len() > BARRE { return false }
        let mut l: Vec<Value> = b.iter().map(|c| {
            let (genre, id) = (c.get("t").texte(), c.get("id").texte());
            if matches!(genre, "item" | "skill") && id.chars().count() <= 40 { json!({"t": genre, "id": id}) } else { json!({}) }
        }).collect();
        l.resize(BARRE, json!({}));
        self.autres.insert("barre".into(), l.into());
        true
    }

    /// La morphologie 3D choisie par le joueur, nettoyée (RpgWorld._set_body).
    pub fn changer_le_corps(&mut self, b: &V) {
        let borne = |v: &V, bas: f64, haut: f64| v.reel().map(|x| x.clamp(bas, haut));
        let mut corps = Map::new();
        for (part, bas, haut, combien, long) in [("macros", 0.0, 1.0, 32, 32), ("reglages", -1.0, 1.0, 400, 64)] {
            let V::Dico(d) = b.get(part) else { corps.insert(part.into(), json!({})); continue };
            let l: Map<String, Value> = d.iter().filter(|(k, _)| k.texte().chars().count() <= long)
                .filter_map(|(k, v)| Some((k.texte().to_owned(), borne(v, bas, haut)?.into()))).take(combien).collect();
            corps.insert(part.into(), l.into());
        }
        corps.insert("visage".into(), borne(b.get("visage"), 0.0, 1.0).unwrap_or(0.0).into());
        for (k, long) in [("peau", 32), ("coupe", 32), ("couleur_cheveux", 9)] {
            if let V::Texte(x) = b.get(k) { corps.insert(k.into(), x.chars().take(long).collect::<String>().into()); }
        }
        self.autres.insert("corps".into(), corps.into());
    }

    pub fn corps(&self) -> Option<&Map<String, Value>> { self.autres.get("corps").and_then(Value::as_object).filter(|c| !c.is_empty()) }

    /// Un numéro pour cette morphologie (0 : aucune) : les jeux ne la reçoivent qu'une fois.
    pub fn numero_du_corps(&self) -> i64 {
        let Some(c) = self.corps() else { return 0 };
        let h = serde_json::to_vec(c).unwrap_or_default().iter().fold(0xcbf2_9ce4_8422_2325u64, |h, o| (h ^ *o as u64).wrapping_mul(0x100_0000_01b3));
        ((h ^ (h >> 32)) & 0x3fff_ffff) as i64 | 1
    }

    pub fn niveau_vu(&self) -> i64 { self.niveau + self.autres.get("niveaux_plus").map_or(0, |v| n(v, 0.0) as i64) }

    /// SP que vaut cette XP : ils suivent la barre d'XP. Un niveau gagné en chassant donne ses « sp_niveau » (calculés par
    /// gen_rpg.py), quel que soit le monstre ; plusieurs niveaux d'un coup comptent chacun leur part.
    pub fn sp_pour(&self, r: &Regles, xp: f64) -> f64 { self.sp_depuis(r, self.xp as f64, xp) }
    /// SP pour 1 XP, au début de son niveau.
    pub fn sp_pour_1_xp(&self, r: &Regles) -> f64 { self.sp_depuis(r, 0.0, 1.0) }
    fn sp_depuis(&self, r: &Regles, mut avance: f64, mut xp: f64) -> f64 {
        let p = &r.c.progression;
        let Some(dernier) = p.sp_niveau.last() else { return 0.0 };
        let (fin, mut sp) = (p.sp_niveau.len() as i64, 0.0);
        for n in self.niveau.clamp(1, fin)..fin {
            if xp <= 0.0 { break }
            let besoin = (xp_du_niveau(r, n) as f64).max(1.0);
            let pris = xp.min((besoin - avance).max(0.0));
            sp += p.sp_niveau[n as usize - 1] * pris / besoin;
            (xp, avance) = (xp - pris, 0.0);
        }
        sp + dernier * xp.max(0.0) / (xp_du_niveau(r, fin) as f64).max(1.0)
    }

    /// Ce que l'écran de choix du personnage affiche.
    pub fn resume(&self) -> V {
        let autre = |k: &str| self.autres.get(k).map(V::from);
        dico! { "id" => &self.id, "nom" => &self.nom, "niveau" => self.niveau_vu(), "or" => self.or, "couleur" => &self.couleur, "xp" => self.xp,
            "corps" => autre("corps").unwrap_or(V::Dico(vec![])), "look" => self.allure(), "metier" => self.texte("metier"), "tenue" => autre("tenue").unwrap_or(false.into()) }
    }

    pub fn prix_reparation(&self, r: &Regles) -> i64 {
        self.eq.values().filter(|o| r.objet(&o.id).get("durabilite").is_some()).map(|o| {
            let max = o.solidite_max(r);
            (max - o.dur.unwrap_or(0.0)).max(0.0) / max.max(1.0) * n(&r.objet(&o.id)["prix"], 0.0) * 0.1
        }).sum::<f64>().ceil() as i64
    }

    /// Combien de lots de briques sont débloqués (BlockDefs.palier).
    pub fn briques(&self) -> i64 {
        const QUETES: [&str; 3] = ["q_premier_programme", "q_potion_auto", "q_combo"];
        if self.autres.get("briques") == Some(&Value::Bool(true)) { return 3 }
        for (i, q) in QUETES.iter().enumerate().rev() {
            match self.quetes.get(*q).map(|q| q.etat) { Some(Avancee::Finie) => return i as i64 + 1, Some(Avancee::EnCours) => return i as i64, None => {} }
        }
        0
    }
}

/// XP pour passer du niveau n au suivant.
pub fn xp_du_niveau(r: &Regles, niveau: i64) -> i64 {
    let p = r.section("progression");
    let fin = n(&p["xp_debut_niv"], 0.0) as i64;
    let debut = if niveau >= fin || fin < 3 { 1.0 } else {
        let (a, b) = (n(&p["xp_debut"], 1.0), n(&p["xp_debut_fin"], 1.0));
        a + (b - a) * ((niveau - 1) as f64 / (fin - 2) as f64).powi(2)
    };
    (n(&p["xp_base"], 0.0) * (niveau as f64).powf(n(&p["xp_exp"], 1.0)) * debut).round() as i64
}

pub fn stats_de_base(d: &Value) -> Vec<&'static str> {
    let mut l: Vec<_> = STATS_OBJET.into_iter().filter(|k| d.get(*k).is_some()).collect();
    if d["type"] == "arme" { l.push("portee") }
    if d.get("durabilite").is_some() { l.push("dur") }
    l
}

/// Objet d'avant les stats façon Silkroad (_fix_item) : même puissance, options retirées remplacées.
fn ancien_objet(o: &mut Objet, r: &Regles) {
    if let Some(id) = match o.id.as_str() { "tablette_degats" => Some("tablette_taux_attaque"), "tablette_esquive" => Some("tablette_parade"), "tablette_protection" => Some("tablette_durabilite"), _ => None } {
        o.id = id.into();
    }
    if let Some(bs) = &mut o.bs {
        for (k, vers) in [("degats", "renf_phys"), ("magie", "renf_mag"), ("def_phys", "renf_phys"), ("def_mag", "renf_mag")] {
            if let Some(v) = bs.get(k).copied() { bs.insert(vers.into(), v); }
        }
        for (k, vers) in [("cadence", "taux_attaque"), ("blocage", "taux_blocage")] {
            if let Some(v) = bs.shift_remove(k) { bs.insert(vers.into(), v); }
        }
    }
    if o.opt.is_none() { return }
    o.autres.shift_remove("optn");
    let d = r.objet(&o.id);
    let genre = if d["blocage"] == true { "bouclier" } else { t(&d["type"]) };
    let permises = options_pour(r, d);
    for k in o.opt.iter().flatten().map(|(k, _)| k.clone()).filter(|k| !permises.contains(&k.as_str())).collect::<Vec<_>>() {
        if let Some(opt) = &mut o.opt { opt.shift_remove(&k); }
        let vers = match (genre, k.as_str()) {
            ("arme", "degats") => "taux_attaque",
            ("armure", "esquive") => "parade",
            ("armure" | "bouclier", "protection") => "durabilite",
            ("bouclier", "vie") => "crit_parade",
            ("bouclier", "mana") => "chance",
            ("bouclier", "esquive") => "stable",
            ("bijou", "vie") => "res_feu",
            ("bijou", "mana") => "res_glace",
            ("bijou", "esquive") => "res_poison",
            _ => continue,
        };
        if o.charges(vers) == 0 { o.poser_option(r, vers, 22) }
    }
}

#[cfg(test)]
mod essais {
    use super::*;
    use commun::{carte::Carte, langue::Textes};
    use std::path::Path;

    fn pareil(a: f64, b: &Value, quoi: &str) { let b = n(b, f64::NAN); assert!((a - b).abs() <= 1e-9 * b.abs().max(1.0), "{quoi} : {a} au lieu de {b}") }

    /// Les vrais personnages, entrés dans le monde de Godot (godot/verifier.gd) puis ici : mêmes objets, mêmes caractéristiques.
    #[test]
    fn memes_personnages_que_godot() {
        let ici = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let Ok(t) = std::fs::read(ici.join("target/verif.json")) else { return eprintln!("target/verif.json absent : lancer verifier.bat") };
        let v: Value = serde_json::from_slice(&t).unwrap();
        let carte = Carte::charger(&ici.join("carte")).unwrap();
        let r = Regles::charger(&ici.join("regles"), &carte, &Textes::charger(&ici.join("regles")).unwrap()).unwrap();
        assert_eq!(r.version, v["version"], "pas les mêmes règles que le jeu");
        for (i, xp) in v["xp_need"].as_array().unwrap().iter().enumerate() { assert_eq!(xp_du_niveau(&r, i as i64 + 1), n(xp, 0.0) as i64, "XP du niveau {}", i + 1) }
        let l = v["persos"].as_array().unwrap();
        assert!(!l.is_empty());
        for g in l {
            let mut p: Perso = serde_json::from_value(g["avant"].clone()).unwrap();
            let id = p.id.clone();
            p.mettre_a_jour(&r);
            let apres: Perso = serde_json::from_value(g["apres"].clone()).unwrap();
            for (quoi, a, b) in [("eq", serde_json::to_value(&p.eq), serde_json::to_value(&apres.eq)), ("inv", serde_json::to_value(&p.inv), serde_json::to_value(&apres.inv)),
                ("stock", serde_json::to_value(&p.stock), serde_json::to_value(&apres.stock)), ("pages", serde_json::to_value(&p.stock_pages), serde_json::to_value(&apres.stock_pages)),
                ("familier", serde_json::to_value(&p.fam_sac), serde_json::to_value(&apres.fam_sac)), ("competences", serde_json::to_value(&p.competences), serde_json::to_value(&apres.competences))] {
                assert_eq!(a.unwrap(), b.unwrap(), "{id} : {quoi}");
            }
            assert_eq!((p.sp, p.or, p.uid, p.pos.is_empty()), (apres.sp, apres.or, apres.uid, g["sans_place"] == true), "{id}");
            let f = p.calculer(&r);
            pareil(f.vie_max, &g["vie_max"], &format!("{id} vie"));
            pareil(f.mana_max, &g["mana_max"], &format!("{id} mana"));
            pareil(f.vitesse, &g["vitesse"], &format!("{id} vitesse"));
            let st = g["st"].as_object().unwrap();
            assert_eq!(st.len(), f.stats.v.len() + 2, "{id} : {:?}", st.keys());
            assert_eq!((st["arme"].as_str().unwrap(), st["coup_magique"] == true), (f.stats.arme.as_str(), f.stats.coup_magique), "{id}");
            for (k, x) in &f.stats.v { pareil(*x, &st[*k], &format!("{id} {k}")) }
            assert_eq!(p.allure().json(), g["look"], "{id} look");
            assert_eq!(p.barre(&r).json(), g["barre"], "{id} barre");
            assert_eq!((p.prix_reparation(&r), p.briques(), p.niveau_vu()), (n(&g["reparation"], -1.0) as i64, n(&g["briques"], -1.0) as i64, n(&g["niveau_vu"], -1.0) as i64), "{id}");
        }
        println!("{} personnages identiques", l.len());
    }
}
