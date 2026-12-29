//! Trier les objets, pour les briques et le familier : sorte, sceau, niveau, et lequel est le meilleur (RpgWorld.tri_ok, mieux, place_de).
use crate::{joueur::Joueur, objets::est_une_piece, perso::Objet, regles::{Regles, n, t}};

impl Regles {
    /// Le niveau d'un objet : celui qu'il faut pour le porter ; un élixir, celui des équipements de son degré ; 0 : il n'en a pas.
    pub fn niveau_de(&self, id: &str) -> i64 { let d = self.objet(id); if d["type"] == "elixir" { 10 * n(&d["degre"], 0.0) as i64 - 9 } else { n(&d["niveau"], 0.0) as i64 } }

    pub fn tri(&self, o: &Objet, sorte: &str, sceau: &str, niveau: &str, le_mien: i64) -> bool { self.de_cette_sorte(&o.id, o.rar, sorte) && de_ce_sceau(o, sceau) && self.de_ce_niveau(&o.id, niveau, le_mien) }

    fn de_ce_niveau(&self, id: &str, quoi: &str, le_mien: i64) -> bool {
        let x = self.niveau_de(id);
        let lu = |t: &str| t.parse::<i64>().unwrap_or(0);
        match quoi {
            "tout" | "" => true,
            "porte" => x <= le_mien && est_une_piece(self.objet(id)),
            q => if let Some(q) = q.strip_prefix("max") { x > 0 && x <= lu(q) } else if let Some(q) = q.strip_prefix("min") { x >= lu(q) } else { x == lu(q.trim_start_matches('n')) },
        }
    }

    fn de_cette_sorte(&self, id: &str, rar: i64, sorte: &str) -> bool {
        let d = self.objet(id);
        let (genre, bouclier) = (t(&d["type"]), d["slot"] == "secondaire");
        match sorte {
            "tout" | "" => true,
            "or" => id == "or",
            "marchandises" => genre == "marchandise",
            "potions" => genre == "potion",
            "soins" => matches!(genre, "potion" | "pilule"),
            "alchimie" => matches!(genre, "element" | "poudre" | "elixir" | "tablette"),
            "tablettes" | "elements" | "elixirs" | "pilules" => Some(genre) == sorte.strip_suffix('s'),
            "poudre" | "arme" | "bijou" | "butin" => genre == sorte,
            "pot_vie" | "pot_mana" => genre == "potion" && Some(t(&d["effet"])) == sorte.strip_prefix("pot_"),
            "rare" => rar >= 1,
            "equipement" => est_une_piece(d),
            "armure" => genre == "armure" && !bouclier,
            "bouclier" => genre == "armure" && bouclier,
            _ => {
                if let Some(s) = sorte.strip_prefix("s_") { return d["slot"] == s }   // « s_casque » : par emplacement
                let k = sorte.strip_prefix("pas_");   // « pas_arc » : une arme, mais pas un arc
                let (non, k) = (k.is_some(), k.unwrap_or(sorte));
                if self.section("armes").get(k).is_some() { return genre == "arme" && (d["arme"] == k) != non }
                self.section("armures").get(k).is_some() && genre == "armure" && !bouclier && (d["armure"] == k) != non
            }
        }
    }

    /// Cet objet se casse-t-il en éléments ?
    pub fn se_casse(&self, id: &str) -> bool { let d = self.objet(id); est_une_piece(d) || d["type"] == "butin" && d["tresor"] != true }

    /// Lequel est le meilleur (dégâts ou défense, sans les options) ? Au-dessus de 0 : a ; en dessous : b.
    fn comparer(&self, a: &Objet, b: &Objet) -> f64 {
        let sb = b.stats(self);
        a.stats(self).iter().filter_map(|(k, x)| { let y = sb.iter().find(|(q, _)| q == k)?.1; (*x > 0.0 && y > 0.0).then(|| (x / y).ln()) }).sum()
    }
}

fn de_ce_sceau(o: &Objet, sceau: &str) -> bool {
    let r = o.rar;   // 0 : aucun, 1 Star, 2 Moon, 3 et plus Sun
    match sceau { "avec" => r >= 1, "sans" => r == 0, "simple" => r == 0 && o.plus == 0, "star" => r == 1, "moon" => r == 2, "sun" => r >= 3, "des_moon" => r >= 2, "sous_moon" => r < 2, "sous_sun" => r < 3, _ => true }
}

impl Joueur {
    /// Là où irait cet objet. Un anneau : la place libre, sinon à la place du moins bon des deux.
    pub fn place_de(&self, r: &Regles, o: &Objet) -> &'static str {
        let (d, eq) = (r.objet(&o.id), &self.perso.eq);
        if d["type"] == "arme" { return "arme" }
        if d["slot"] != "anneau" { return ["secondaire", "casque", "torse", "gants", "pantalon", "bottes", "epaules", "collier", "boucles"].into_iter().find(|s| d["slot"] == *s).unwrap_or("") }
        match (eq.get("anneau1"), eq.get("anneau2")) { (Some(a), Some(b)) if r.comparer(b, a) < 0.0 => "anneau2", (Some(_), None) => "anneau2", _ => "anneau1" }
    }

    /// Cet objet est-il mieux que celui que je porte ? Je dois pouvoir le porter, et on ne compare que la même sorte (du lourd avec du lourd).
    pub fn mieux(&self, r: &Regles, o: &Objet) -> bool {
        let (d, eq) = (r.objet(&o.id), &self.perso.eq);
        if !est_une_piece(d) || n(&d["niveau"], 1.0) as i64 > self.perso.niveau { return false }
        let place = self.place_de(r, o);
        if place == "secondaire" && eq.get("arme").is_some_and(|a| r.section("armes")[t(&r.objet(&a.id)["arme"])]["deux_mains"] == true) { return false }
        let Some(p) = eq.get(place) else { return true };
        let dp = r.objet(&p.id);
        t(&dp["arme"]) == t(&d["arme"]) && t(&dp["armure"]) == t(&d["armure"]) && r.comparer(o, p) > 0.001
    }

    /// Le programme laisse-t-il le familier ramasser cet objet ? L'or, toujours.
    pub fn le_programme_veut(&self, r: &Regles, o: &Objet) -> bool {
        let l = &self.atelier.tri;
        l.is_empty() || o.id == "or" || l.iter().any(|[a, b, c]| r.tri(o, a, b, c, self.perso.niveau))
    }
}
