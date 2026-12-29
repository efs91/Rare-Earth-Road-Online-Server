//! La carte du monde, fabriquée par Godot (godot/exporter_carte.gd) et seulement relue ici.
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, io::Read, path::Path};

// Les sols qui comptent pour passer (T_... de rpg_world.gd).
pub const FORET: u8 = 1;
const EAU: u8 = 2;
pub const ROUTE: u8 = 3;
const MUR: u8 = 5;
const ROCHER: u8 = 10;

pub struct Carte {
    pub largeur: i32,
    pub hauteur: i32,
    /// Côté d'un secteur, en cases.
    pub secteur: i32,
    /// Le climat et les grands obstacles sont donnés par bloc de ce nombre de cases.
    pub bloc: i32,
    sol: Vec<u8>,
    villes: Vec<u8>,
    climat: Vec<u8>,
    obstacles: Vec<u8>,
    /// Le reste de carte.json : zones de monstres, PNJ, lieux...
    pub infos: Value,
}

impl Carte {
    /// Refuse une carte abîmée, incomplète ou qui ne va pas avec son carte.json.
    pub fn charger(dossier: &Path) -> Result<Self> {
        let texte = fs::read(dossier.join("carte.json")).with_context(|| format!("carte.json introuvable dans {}", dossier.display()))?;
        let infos: Value = serde_json::from_slice(&texte).context("carte.json illisible")?;
        let taille = |nom: &str| -> Result<i32> {
            let v = infos[nom].as_i64().with_context(|| format!("carte.json : « {nom} » manque"))?;
            ensure!((1..=65536).contains(&v), "carte.json : « {nom} » vaut {v}");
            Ok(v as i32)
        };
        let (largeur, hauteur, secteur, bloc) = (taille("largeur")?, taille("hauteur")?, taille("secteur")?, taille("saut_climat")?);

        let cases = largeur as usize * hauteur as usize;
        let blocs = (largeur / bloc) as usize * (hauteur / bloc) as usize;
        let mut sol = Vec::with_capacity((cases + blocs) * 2);
        let fichier = fs::File::open(dossier.join("terrain.bin.gz")).context("terrain.bin.gz introuvable")?;
        // Un octet de plus que prévu suffit pour voir qu'un fichier est trop grand.
        flate2::read::GzDecoder::new(fichier).take((cases + blocs) as u64 * 2 + 1).read_to_end(&mut sol).context("terrain.bin.gz illisible")?;
        ensure!(sol.len() == (cases + blocs) * 2, "terrain.bin.gz : {} octets au lieu de {}", sol.len(), (cases + blocs) * 2);
        let obstacles = sol.split_off(cases * 2 + blocs);
        let climat = sol.split_off(cases * 2);
        let villes = sol.split_off(cases);
        for (nom, octets) in [("sol", &sol), ("villes", &villes), ("climat", &climat), ("obstacles", &obstacles)] {
            ensure!(infos["verif"][nom] == empreinte(octets), "La carte a changé : « {nom} » ne correspond pas à carte.json");
        }
        Ok(Self { largeur, hauteur, secteur, bloc, sol, villes, climat, obstacles, infos })
    }

    fn index(&self, x: i32, y: i32) -> Option<usize> {
        ((0..self.largeur).contains(&x) && (0..self.hauteur).contains(&y)).then(|| y as usize * self.largeur as usize + x as usize)
    }

    /// Hors de la carte, c'est de la forêt.
    pub fn sol(&self, x: i32, y: i32) -> u8 {
        self.index(x, y).map_or(FORET, |i| self.sol[i])
    }

    pub fn en_ville(&self, x: i32, y: i32) -> bool {
        self.index(x, y).is_some_and(|i| self.villes[i] == 1)
    }

    pub fn climat(&self, x: i32, y: i32) -> Option<u8> {
        self.index(x, y)?;
        self.climat.get(self.index_bloc(x / self.bloc, y / self.bloc)).copied()
    }

    /// Nombre de blocs en largeur et en hauteur.
    pub fn blocs(&self) -> (i32, i32) { (self.largeur / self.bloc, self.hauteur / self.bloc) }
    fn index_bloc(&self, bx: i32, by: i32) -> usize { by as usize * (self.largeur / self.bloc) as usize + bx as usize }
    /// Montagne, lac ou forêt : un long trajet passe ailleurs.
    pub fn obstacle(&self, bx: i32, by: i32) -> bool {
        let (l, h) = self.blocs();
        !(0..l).contains(&bx) || !(0..h).contains(&by) || self.obstacles[self.index_bloc(bx, by)] == 1
    }

    /// Peut-on marcher sur cette case ? Les monstres n'entrent pas en ville.
    pub fn passable(&self, x: i32, y: i32, monstre: bool) -> bool {
        self.index(x, y).is_some_and(|i| !matches!(self.sol[i], FORET | EAU | MUR | ROCHER) && !(monstre && self.villes[i] == 1))
    }

    /// Nombre de secteurs en largeur et en hauteur ; ceux du bord peuvent dépasser de la carte.
    pub fn secteurs(&self) -> (i32, i32) { ((self.largeur + self.secteur - 1) / self.secteur, (self.hauteur + self.secteur - 1) / self.secteur) }

    /// Le secteur s et ceux qui l'entourent, jusqu'à n secteurs.
    pub fn secteurs_autour(&self, s: u32, n: i32) -> impl Iterator<Item = u32> + use<> {
        let (l, h) = self.secteurs();
        let (x, y) = (s as i32 % l, s as i32 / l);
        ((y - n).max(0)..=(y + n).min(h - 1)).flat_map(move |y| ((x - n).max(0)..=(x + n).min(l - 1)).map(move |x| (y * l + x) as u32))
    }

    /// Le sol d'un secteur, tel qu'il est envoyé aux jeux.
    pub fn sol_du_secteur(&self, sx: i32, sy: i32) -> Vec<u8> {
        let n = self.secteur;
        (0..n * n).map(|i| self.sol(sx * n + i % n, sy * n + i / n)).collect()
    }
}

pub fn empreinte(octets: &[u8]) -> String {
    Sha256::digest(octets).iter().map(|o| format!("{o:02x}")).collect()
}

#[cfg(test)]
mod essais {
    use super::*;
    use std::path::PathBuf;

    fn dossier() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../carte")
    }

    /// Mêmes questions qu'à Godot (_verif dans exporter_carte.gd), mêmes réponses attendues.
    #[test]
    fn la_carte_est_celle_de_godot() {
        let c = Carte::charger(&dossier()).unwrap();   // compare déjà toutes les cases
        assert_eq!((c.largeur, c.hauteur, c.secteur), (4800, 4480, 32));

        let mut secteurs = Vec::new();
        for sy in 0..(c.hauteur + c.secteur - 1) / c.secteur {
            for sx in 0..(c.largeur + c.secteur - 1) / c.secteur {
                secteurs.extend(c.sol_du_secteur(sx, sy));
            }
        }
        assert_eq!(c.infos["verif"]["secteurs"], empreinte(&secteurs));

        let passages: Vec<u8> = (0..300_000i64)
            .map(|i| {
                let x = ((i * 7919 + 13) % (c.largeur as i64 + 40) - 20) as i32;
                let y = ((i * 104729 + 7) % (c.hauteur as i64 + 40) - 20) as i32;
                c.passable(x, y, false) as u8 | (c.passable(x, y, true) as u8) << 1
            })
            .collect();
        assert_eq!(c.infos["verif"]["passages"], empreinte(&passages));
    }

    #[test]
    fn hors_de_la_carte() {
        let c = Carte::charger(&dossier()).unwrap();
        for (x, y) in [(-1, 0), (0, -1), (c.largeur, 0), (0, c.hauteur), (i32::MIN, i32::MAX)] {
            assert_eq!(c.sol(x, y), FORET);
            assert!(!c.passable(x, y, false) && !c.en_ville(x, y) && c.climat(x, y).is_none());
        }
    }

    /// Une seule case changée, ou un fichier coupé : le serveur refuse de démarrer.
    #[test]
    fn une_carte_abimee_est_refusee() {
        let tmp = std::env::temp_dir().join(format!("rero_carte_{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        fs::copy(dossier().join("carte.json"), tmp.join("carte.json")).unwrap();
        let mut terrain = Vec::new();
        flate2::read::GzDecoder::new(fs::File::open(dossier().join("terrain.bin.gz")).unwrap()).read_to_end(&mut terrain).unwrap();
        let ecrire = |octets: &[u8]| {
            let mut gz = flate2::write::GzEncoder::new(fs::File::create(tmp.join("terrain.bin.gz")).unwrap(), flate2::Compression::fast());
            std::io::Write::write_all(&mut gz, octets).unwrap();
            gz.finish().unwrap();
        };
        ecrire(&terrain);
        assert!(Carte::charger(&tmp).is_ok());
        ecrire(&terrain[..terrain.len() - 1]);
        assert!(Carte::charger(&tmp).is_err());
        terrain[12_345_678] ^= 1;
        ecrire(&terrain);
        assert!(Carte::charger(&tmp).is_err());
        fs::remove_dir_all(&tmp).unwrap();
    }
}
