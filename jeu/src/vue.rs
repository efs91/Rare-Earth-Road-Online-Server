//! L'envoi léger : pour chaque secteur regardé, un seul message par pas, le même pour tous ceux qui le voient.
//! Le jeu (scripts/net/lien_rust.gd) garde tout ce qu'il a reçu et refait la vue complète d'avant.
use crate::chemin::Point;
use bytes::Bytes;
use commun::{liste, lien::message, variant::V};
use std::collections::HashMap;

pub type Id = i32;

// Colonnes d'une ligne (RpgWorld.view). Les heures (action, coup, chute) sont celles du monde, pas des durées.
const X: usize = 3;
const Y: usize = 4;
const FACE: usize = 9;
const DIRECTION: usize = 17;
const CORPS: usize = 26;

/// Ce qu'on voit d'un personnage ou d'un PNJ à ce pas. « corps » : son numéro de morphologie, et la morphologie.
#[derive(Clone)]
pub struct Ligne { pub id: Id, pub v: Vec<V>, pub corps: Option<(V, V)> }

pub fn dixieme(x: f64) -> V { V::Reel((x * 10.0).round() / 10.0) }

/// Ce qui s'affiche un instant au-dessus d'un personnage : dégâts, soin, compétence. Envoyé une seule fois.
#[derive(Clone, Debug)]
pub struct Effet {
    pub pos: Point, pub texte: String, pub genre: &'static str,
    pub fleche: bool,
    /// Donné au moment où le geste touche : l'écran sait qui frappe qui, et n'attend rien.
    pub cale: bool, pub qui: Option<(Id, Id)>,
    pub sort: Option<Sort>,
}
/// « sid » : la compétence, pour son bruit ; elle partage parfois son dessin avec une autre.
#[derive(Clone, Debug)]
pub struct Sort { dessin: String, pub sid: String, de: Point, vers: Point, suit: Id, pub liens: Vec<Point> }

impl Effet {
    pub fn new(pos: Point, texte: String, genre: &'static str) -> Self { Self { pos, texte, genre, fleche: false, cale: false, qui: None, sort: None } }
    pub fn sort(dessin: &str, nom: String, de: Point, vers: Point, suit: Id) -> Self {
        Self { sort: Some(Sort { dessin: dessin.into(), sid: String::new(), de, vers, suit, liens: vec![] }), ..Self::new(de.plus(Point::new(0.0, -40.0), 1.0), nom, "skill") }
    }
    /// [x, y, texte, genre, drapeaux (1 : flèche, 2 : calé), qui frappe, qui est touché, compétence], sans la fin quand elle est vide.
    pub fn vue(&self) -> V {
        let (drapeaux, (a, v)) = (self.fleche as i32 | (self.cale as i32) << 1, self.qui.unwrap_or_default());
        let mut l = vec![V::from(self.pos.x.round() as i32), V::from(self.pos.y.round() as i32), self.texte.as_str().into(), self.genre.into()];
        if drapeaux != 0 || self.sort.is_some() { l.push(drapeaux.into()) }
        if a != 0 || self.sort.is_some() { l.extend([a.into(), v.into()]) }
        if let Some(s) = &self.sort {
            l.push(liste![s.dessin.as_str(), s.sid.as_str(), V::Vec2(s.de.x, s.de.y), V::Vec2(s.vers.x, s.vers.y), s.suit, V::Points(s.liens.iter().map(|p| (p.x, p.y)).collect())]);
        }
        V::Liste(l)
    }
}

/// Un secteur regardé par au moins un joueur.
#[derive(Default)]
pub struct Secteur {
    /// Monte à chaque message : un joueur à qui il en manque un redemande tout.
    numero: i64,
    connues: HashMap<Id, Vec<V>>,
    /// Des joueurs le regardaient déjà ; d'autres viennent d'arriver.
    pub anciens: bool,
    pub nouveaux: bool,
    /// Pour les premiers : ce qui a changé (None : rien). Pour les seconds : tout.
    pub suite: Option<Bytes>,
    pub entier: Option<Bytes>,
}

impl Secteur {
    pub fn preparer(&mut self, secteur: u32, lignes: Vec<Ligne>, effets: &[V]) {
        let mut avant = std::mem::take(&mut self.connues);
        let (mut neuves, mut mouvements, mut changements, mut corps, mut tous) = (vec![], vec![], vec![], vec![], vec![]);
        for l in lignes {
            if self.nouveaux { tous.extend(l.corps.clone()) }
            match avant.remove(&l.id) {
                Some(a) if a.len() == l.v.len() => {
                    let deplace = l.v.len() > DIRECTION && [X, Y, FACE, DIRECTION].iter().any(|&i| a[i] != l.v[i]);
                    if deplace { mouvements.extend(mouvement(l.id, &l.v)) }
                    let mut change = vec![V::from(l.id)];
                    for (i, (x, y)) in a.iter().zip(&l.v).enumerate() {
                        if x == y || (deplace && matches!(i, X | Y | FACE | DIRECTION)) { continue }
                        change.extend([V::from(i), y.clone()]);
                        if i == CORPS { corps.extend(l.corps.clone()) }
                    }
                    if change.len() > 1 { changements.push(V::Liste(change)) }
                }
                _ => {
                    corps.extend(l.corps);
                    neuves.push(V::Liste(l.v.clone()));
                }
            }
            self.connues.insert(l.id, l.v);
        }
        let partis: Vec<i32> = avant.into_keys().collect();
        self.suite = None;
        if !(neuves.is_empty() && mouvements.is_empty() && changements.is_empty() && partis.is_empty() && effets.is_empty()) {
            self.numero += 1;
            if self.anciens {
                self.suite = Some(message("s", [secteur.into(), self.numero.into(), false.into(), neuves.into(), V::Ents(mouvements), changements.into(), V::Ents(partis), V::Dico(corps), effets.to_vec().into()]));
            }
        }
        self.entier = self.nouveaux.then(|| {
            let toutes: Vec<V> = self.connues.values().cloned().map(V::Liste).collect();
            message("s", [secteur.into(), self.numero.into(), true.into(), toutes.into(), V::Ents(vec![]), V::Liste(vec![]), V::Ents(vec![]), V::Dico(tous), effets.to_vec().into()])
        });
    }
}

/// Un déplacement en quatre nombres : qui, x et y en dixièmes de pixel, puis l'angle et le côté regardé.
fn mouvement(id: Id, v: &[V]) -> [i32; 4] {
    let dixiemes = |i: usize| (v[i].reel().unwrap_or(0.0) * 10.0).round() as i32;
    let V::Vec2(dx, dy) = v[DIRECTION] else { return [id, dixiemes(X), dixiemes(Y), 1] };
    [id, dixiemes(X), dixiemes(Y), ((dy.atan2(dx) * 10_000.0).round() as i32) << 1 | (v[FACE].reel() > Some(0.0)) as i32]
}

/// La fiche du joueur (« c » dans RpgWorld.view) : seules les valeurs qui changent partent.
#[derive(Default)]
pub struct Fiche(HashMap<&'static str, V>);

impl Fiche {
    pub fn changements(&mut self, valeurs: Vec<(&'static str, V)>) -> V {
        let mut d = vec![];
        for (k, v) in valeurs {
            if self.0.get(k) != Some(&v) { d.push((V::from(k), v.clone())); self.0.insert(k, v); }
        }
        V::Dico(d)
    }
    /// Le joueur a tout perdu (nouvelle connexion) : tout repartira.
    pub fn oublier(&mut self) { self.0.clear() }
}

#[cfg(test)]
mod essais {
    use super::*;

    fn ligne(id: Id, x: f64, vie: i32) -> Ligne {
        let mut v = vec![V::Ent(0); 30];
        (v[0], v[X], v[Y], v[5], v[FACE], v[DIRECTION], v[CORPS]) = (id.into(), x.into(), 20.0.into(), vie.into(), 1.0.into(), V::Vec2(0.0, -1.0), 77.into());
        Ligne { id, v, corps: Some((77.into(), "corps".into())) }
    }
    fn lire(b: &Option<Bytes>) -> Vec<V> {
        let b = b.as_ref().unwrap();
        let brut = if b[0] == 0 { b[1..].to_vec() } else { zstd::bulk::decompress(&b[5..], u32::from_le_bytes(b[1..5].try_into().unwrap()) as usize).unwrap() };
        V::lire(&brut).unwrap().liste().to_vec()
    }

    #[test]
    fn seulement_ce_qui_change() {
        let mut s = Secteur { nouveaux: true, ..Default::default() };
        s.preparer(5, vec![ligne(1, 10.0, 100), ligne(2, 11.0, 100)], &[]);
        let m = lire(&s.entier);
        assert!(s.suite.is_none());
        assert_eq!((m[1].ent(), m[2].ent(), m[3].vrai(false), m[4].liste().len()), (Some(5), Some(1), true, 2));
        assert_eq!(m[8].get("").liste().len(), 0);
        (s.nouveaux, s.anciens) = (false, true);
        s.preparer(5, vec![ligne(1, 10.0, 100), ligne(2, 11.0, 100)], &[]);
        assert!(s.suite.is_none() && s.entier.is_none(), "rien n'a changé");
        s.preparer(5, vec![ligne(1, 12.5, 90), ligne(3, 0.0, 1)], &[]);
        let m = lire(&s.suite);
        assert_eq!(m[2], V::Ent(2));
        assert_eq!(m[4].liste().len(), 1, "le 3 arrive");
        assert_eq!(m[5], V::Ents(vec![1, 125, 200, (-15708 << 1) | 1]));
        assert_eq!(m[6], liste![liste![1, 5, 90]]);
        assert_eq!(m[7], V::Ents(vec![2]), "le 2 est parti");
        let mut e = Effet::new(Point::new(10.4, 19.6), "5".into(), "hit");
        s.preparer(5, vec![ligne(1, 12.5, 90), ligne(3, 0.0, 1)], &[e.vue()]);
        assert_eq!(lire(&s.suite)[9], liste![liste![10, 20, "5", "hit"]], "un effet part même si rien d'autre ne change");
        (e.cale, e.qui) = (true, Some((7, 8)));
        assert_eq!(e.vue(), liste![10, 20, "5", "hit", 2, 7, 8]);
        s.preparer(5, vec![ligne(1, 12.5, 90), ligne(3, 0.0, 1)], &[]);
        assert!(s.suite.is_none(), "et une seule fois");
    }

    #[test]
    fn fiche() {
        let mut f = Fiche::default();
        assert_eq!(f.changements(vec![("or", 5.into()), ("vie", 1.into())]), commun::dico! { "or" => 5, "vie" => 1 });
        assert_eq!(f.changements(vec![("or", 5.into()), ("vie", 2.into())]), commun::dico! { "vie" => 2 });
        f.oublier();
        assert_eq!(f.changements(vec![("or", 5.into())]), commun::dico! { "or" => 5 });
    }
}
