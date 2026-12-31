//! Les personnages dans la base. Un seul gardien pour tout : ce qu'on lit tient toujours compte de ce qui reste à écrire.
use crate::{etals::Etals, guildes::{Guilde, Guildes}, perso::{PERSOS_MAX, Perso}, regles::Regles, suivi::Cadeau};
use anyhow::{Context, Result};
use sqlx::PgPool;
use std::{collections::{HashMap, HashSet}, sync::atomic::{AtomicBool, Ordering}, time::{Duration, Instant}};
use tokio::{sync::{mpsc, oneshot}, time::sleep};
use tracing::{error, info, warn};

const MENAGE: Duration = Duration::from_secs(3600);

/// La dernière écriture a raté : le site de suivi le dit.
pub static EN_PANNE: AtomicBool = AtomicBool::new(false);

type Reponse<T> = oneshot::Sender<Result<T>>;

/// Un personnage à écrire, avec ce qu'il a fait de son or et de ses objets depuis la dernière fois (journal, en JSON), et les cadeaux qu'il vient de recevoir.
pub struct Garde { pub perso: Perso, pub journal: Option<String>, pub cadeaux: Vec<Cadeau> }

/// Une guilde, un objet du marché ou une ville ; None : ça n'existe plus.
pub struct Rangee { pub table: &'static str, pub id: String, pub donnees: Option<String> }

pub enum Demande {
    /// Des personnages, et ce avec quoi ils ont échangé, tous ensemble ou aucun.
    Sauver(Vec<Garde>, Vec<Rangee>),
    Lister(String, Reponse<Vec<Perso>>),
    Charger { compte: String, id: String, a: Reponse<Option<Perso>> },
    /// Refusé (false) si le joueur a déjà tous ses personnages.
    Creer(Box<Perso>, Reponse<bool>),
    Supprimer { compte: String, id: String, a: Reponse<()> },
    NouveauNumero(Reponse<String>),
    /// Fin du programme : tout écrire, puis s'arrêter.
    Fermer,
}

pub struct Registre { base: PgPool, a_ecrire: HashMap<String, Perso>, rangees: HashMap<(&'static str, String), Option<String>>, journal: Vec<(String, String)>, cadeaux: HashMap<String, Cadeau>, menage: Option<Instant> }

pub fn ouvrir(base: PgPool) -> (mpsc::UnboundedSender<Demande>, tokio::task::JoinHandle<()>) {
    let (envoi, recus) = mpsc::unbounded_channel();
    (envoi, tokio::spawn(Registre { base, a_ecrire: HashMap::new(), rangees: HashMap::new(), journal: vec![], cadeaux: HashMap::new(), menage: None }.travailler(recus)))
}

fn lire(donnees: &str) -> Result<Perso> { serde_json::from_str(donnees).context("personnage illisible") }

impl Registre {
    async fn travailler(mut self, mut recus: mpsc::UnboundedReceiver<Demande>) {
        while let Some(d) = recus.recv().await {
            match d {
                Demande::Sauver(l, rangees) => {
                    for g in l {
                        self.journal.extend(g.journal.map(|j| (g.perso.id.clone(), j)));
                        self.cadeaux.extend(g.cadeaux.into_iter().map(|c| (c.id.clone(), c)));
                        self.a_ecrire.insert(g.perso.id.clone(), g.perso);
                    }
                    self.rangees.extend(rangees.into_iter().map(|x| ((x.table, x.id), x.donnees)));
                }
                Demande::Fermer => break,
                d => { self.ecrire_tout().await; self.repondre(d).await }
            }
            if recus.is_empty() { self.ecrire_tout().await }   // sinon, tout ce qui attend sera écrit d'un coup
        }
        self.ecrire_tout().await;
        info!("Tous les personnages sont sauvegardés");
    }

    /// Insiste jusqu'à ce que ce soit écrit : une panne de la base ne fait rien perdre tant que le serveur tourne.
    async fn ecrire_tout(&mut self) {
        while !(self.a_ecrire.is_empty() && self.rangees.is_empty()) {
            match self.ecrire().await {
                Ok(()) => { self.a_ecrire.clear(); self.rangees.clear(); self.journal.clear(); self.cadeaux.clear(); EN_PANNE.store(false, Ordering::Relaxed) }
                Err(e) => { error!("Sauvegarde ratée, nouvel essai dans 2 s : {e:#}"); EN_PANNE.store(true, Ordering::Relaxed); sleep(Duration::from_secs(2)).await }
            }
        }
        if self.menage.is_none_or(|m| m.elapsed() > MENAGE) {
            self.menage = Some(Instant::now());
            for vieux in ["delete from journal where quand < now() - interval '30 days'", "delete from marche where supprime < now() - interval '30 days'"] {
                if let Err(e) = sqlx::query(vieux).execute(&self.base).await { warn!("Vieilles lignes pas effacées : {e:#}") }
            }
        }
    }

    /// Tous ensemble ou aucun : un objet passé d'un joueur à l'autre n'est jamais chez les deux, ni chez personne.
    async fn ecrire(&self) -> Result<()> {
        let (mut ids, mut versions, mut donnees) = (vec![], vec![], vec![]);
        for p in self.a_ecrire.values() {
            ids.push(p.id.clone());
            versions.push(p.version);
            donnees.push(serde_json::to_string(p)?);
        }
        let (qui, quoi): (Vec<_>, Vec<_>) = self.journal.iter().cloned().unzip();
        let mut tout = self.base.begin().await?;
        sqlx::query("update personnages p set version = n.version, donnees = n.donnees::json, vu = now()
            from unnest($1::text[], $2::bigint[], $3::text[]) as n(id, version, donnees) where p.id = n.id and p.version < n.version")
            .bind(ids).bind(versions).bind(donnees).execute(&mut *tout).await?;
        sqlx::query("insert into journal (perso, faits) select perso, faits::json from unnest($1::text[], $2::text[]) as n(perso, faits)").bind(qui).bind(quoi).execute(&mut *tout).await?;
        for c in self.cadeaux.values() {
            sqlx::query("update cadeaux set donne = $2, etat = $3, fin = $4 where id = $1").bind(&c.id).bind(c.donne).bind(&c.etat).bind(c.fin).execute(&mut *tout).await?;
        }
        macro_rules! ranger { ($table:literal) => {
            let siennes = || self.rangees.iter().filter(|((table, _), _)| *table == $table);
            let (ids, donnees): (Vec<_>, Vec<_>) = siennes().filter_map(|((_, id), d)| Some((id.clone(), d.clone()?))).unzip();
            let disparues: Vec<_> = siennes().filter(|(_, d)| d.is_none()).map(|((_, id), _)| id.clone()).collect();
            if !ids.is_empty() {
                sqlx::query(concat!("insert into ", $table, " (id, donnees) select id, donnees::json from unnest($1::text[], $2::text[]) as n(id, donnees) on conflict (id) do update set donnees = excluded.donnees"))
                    .bind(ids).bind(donnees).execute(&mut *tout).await?;
            }
            if !disparues.is_empty() { sqlx::query(concat!("update ", $table, " set supprime = now() where id = any($1)")).bind(disparues).execute(&mut *tout).await?; }
        } }
        ranger!("guildes");
        ranger!("marche");
        ranger!("villes");   // une ville ne disparaît jamais
        Ok(tout.commit().await?)
    }

    async fn repondre(&self, d: Demande) {
        match d {
            Demande::Sauver(..) | Demande::Fermer => {},
            Demande::Lister(compte, a) => { let _ = a.send(self.lister(&compte).await); }
            Demande::Charger { compte, id, a } => { let _ = a.send(self.charger(&compte, &id).await); }
            Demande::Creer(p, a) => { let _ = a.send(self.creer(&p).await); }
            Demande::Supprimer { compte, id, a } => {
                // Les cadeaux qui l'attendaient ne partiront plus.
                let r = sqlx::query("with p as (update personnages set supprime = now() where id = $1 and compte = $2 returning id)
                    update cadeaux set etat = 'refuse', fin = extract(epoch from now())::bigint where perso in (select id from p) and etat in ('attente', 'partiel')").bind(id).bind(compte).execute(&self.base).await;
                let _ = a.send(r.map(|_| ()).map_err(Into::into));
            }
            Demande::NouveauNumero(a) => {
                let r = sqlx::query_scalar("select 'p' || nextval('personnages_numero')").fetch_one(&self.base).await;
                let _ = a.send(r.map_err(Into::into));
            }
        }
    }

    async fn lister(&self, compte: &str) -> Result<Vec<Perso>> {
        let l: Vec<String> = sqlx::query_scalar("select donnees::text from personnages where compte = $1 and supprime is null order by place").bind(compte).fetch_all(&self.base).await?;
        l.iter().map(|d| lire(d)).collect()
    }

    async fn charger(&self, compte: &str, id: &str) -> Result<Option<Perso>> {
        let d: Option<String> = sqlx::query_scalar("select donnees::text from personnages where id = $1 and compte = $2 and supprime is null").bind(id).bind(compte).fetch_optional(&self.base).await?;
        d.map(|d| lire(&d)).transpose()
    }

    async fn creer(&self, p: &Perso) -> Result<bool> {
        let n = sqlx::query("insert into personnages (id, compte, place, version, donnees, vu)
            select $1, $2, coalesce(max(place), 0) + 1, $3, $4::text::json, now() from personnages where compte = $2 having count(*) filter (where supprime is null) < $5")
            .bind(&p.id).bind(&p.compte).bind(p.version).bind(serde_json::to_string(p)?).bind(PERSOS_MAX as i64).execute(&self.base).await?.rows_affected();
        Ok(n == 1)
    }
}

/// Toutes les guildes. Un personnage supprimé n'est plus dans la sienne.
pub async fn guildes(base: &PgPool) -> Result<Guildes> {
    let l: Vec<String> = sqlx::query_scalar("select donnees::text from guildes where supprime is null order by length(id), id").fetch_all(base).await?;
    let l = l.iter().map(|g| serde_json::from_str::<Guilde>(g).context("guilde illisible")).collect::<Result<Vec<_>>>()?;
    // Un numéro ne sert jamais deux fois, même celui d'une guilde disparue.
    let prochain: i64 = sqlx::query_scalar("select greatest((select case when is_called then last_value + 1 else last_value end from guildes_numero),
        (select coalesce(max(substr(id, 2)::bigint), 0) + 1 from guildes where id ~ '^g[0-9]+$'))").fetch_one(base).await?;
    let connus: HashSet<String> = sqlx::query_scalar("select id from personnages where supprime is null").fetch_all(base).await?.into_iter().collect();
    let partis: Vec<String> = l.iter().flat_map(|g| g.membres.keys()).filter(|p| !connus.contains(*p)).cloned().collect();
    let mut guildes = Guildes::nouvelles(l, prochain);
    for p in partis { guildes.oublier(&p); }
    Ok(guildes)
}

/// Tout ce qui est au marché, et les caisses des villes.
pub async fn etals(base: &PgPool, r: &Regles) -> Result<Etals> {
    let l: Vec<String> = sqlx::query_scalar("select donnees::text from marche where supprime is null").fetch_all(base).await?;
    let l = l.iter().map(|x| serde_json::from_str(x).context("objet du marché illisible")).collect::<Result<Vec<_>>>()?;
    let villes: Vec<(String, String)> = sqlx::query_as("select id, donnees::text from villes").fetch_all(base).await?;
    let villes = villes.into_iter().map(|(id, v)| Ok((id, serde_json::from_str(&v).context("ville illisible")?))).collect::<Result<_>>()?;
    let prochain: i64 = sqlx::query_scalar("select coalesce(max(id::bigint), 0) + 1 from marche").fetch_one(base).await?;
    let partis: Vec<String> = sqlx::query_scalar("select distinct m.donnees->>'vendeur' from marche m where m.supprime is null and not exists (select from personnages p where p.id = m.donnees->>'vendeur' and p.supprime is null)").fetch_all(base).await?;
    let mut etals = Etals::nouveaux(r, l, villes, prochain);
    for p in partis { etals.oublier(&p) }
    Ok(etals)
}
