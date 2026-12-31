//! Les comptes dans la base de données.
use crate::secret;
use anyhow::Result;
use commun::{dico, langue::brut, liste, ticket::{hasard, maintenant}, variant::V};
use sqlx::{FromRow, PgPool};

const CODE_DUREE: i64 = 30 * 60;
const CODE_ESSAIS: i32 = 10;
pub const CODE_ATTENTE: i64 = 60;
const JETONS_MAX: i64 = 8;

#[derive(Clone, FromRow)]
pub struct Compte {
    pub id: String,
    pub nom: String,
    pub identifiant: String,
    pub email: Option<String>,
    pub email_attente: Option<String>,
    pub mdp: String,
    pub admin: bool,
    pub confirme: bool,
    pub code_envoye: i64,
    pub bloque_jusqua: i64,
}

const COLONNES: &str = "id, nom, identifiant, email, email_attente, mdp, admin, confirme, code_envoye, bloque_jusqua";

pub fn ici() -> i64 { maintenant() as i64 }

impl Compte {
    /// Ce que le jeu reçoit de son compte (les classes sont restées sur l'ancien serveur).
    pub fn vue(&self) -> V {
        dico! { "id" => &self.id, "name" => &self.nom, "login" => &self.identifiant, "email" => self.email.as_deref().unwrap_or(""),
            "pending_email" => self.email_attente.as_deref().unwrap_or(""), "admin" => self.admin, "classes" => liste![], "messages" => liste![] }
    }
}

async fn chercher(base: &PgPool, colonne: &str, valeur: &str) -> Result<Option<Compte>> {
    let q = format!("select {COLONNES} from comptes where {colonne} = $1");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(q)).bind(valeur).fetch_optional(base).await?)
}
pub async fn par_id(base: &PgPool, id: &str) -> Result<Option<Compte>> { chercher(base, "id", id).await }
pub async fn par_email(base: &PgPool, email: &str) -> Result<Option<Compte>> { chercher(base, "email", email).await }
pub async fn par_identifiant(base: &PgPool, l: &str) -> Result<Option<Compte>> { chercher(base, "identifiant", l).await }
/// Identifiant ou e-mail.
pub async fn par_les_deux(base: &PgPool, t: &str) -> Result<Option<Compte>> {
    let t = propre(t);
    if t.contains('@') { par_email(base, &t).await } else { par_identifiant(base, &t).await }
}

pub fn propre(t: &str) -> String { t.trim().to_lowercase() }

/// Sans e-mail : l'élève d'un professeur, qui n'a rien à confirmer.
pub async fn creer(base: &PgPool, nom: &str, identifiant: &str, email: Option<&str>, mdp: &str, langue: &str) -> Result<Compte> {
    let q = format!("insert into comptes (id, nom, identifiant, email, mdp, langue, cree, confirme) values ('u' || nextval('comptes_numero'), $1, $2, $3, $4, $5, $6, $3::text is null) returning {COLONNES}");
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(q)).bind(brut(nom)).bind(identifiant).bind(email).bind(secret::chiffrer(mdp).await?).bind(langue).bind(ici()).fetch_one(base).await?)
}

/// Un compte jamais confirmé est remis à jour par une nouvelle inscription avec le même e-mail.
pub async fn refaire(base: &PgPool, c: &Compte, nom: &str, identifiant: &str, mdp: &str) -> Result<()> {
    sqlx::query("update comptes set nom = $2, identifiant = $3 where id = $1").bind(&c.id).bind(brut(nom)).bind(identifiant).execute(base).await?;
    changer_mdp(base, &c.id, mdp).await
}

/// Nouveau mot de passe : tous les appareils sont déconnectés.
pub async fn changer_mdp(base: &PgPool, id: &str, mdp: &str) -> Result<()> {
    let garde = secret::chiffrer(mdp).await?;
    let mut t = base.begin().await?;
    sqlx::query("update comptes set mdp = $2 where id = $1").bind(id).bind(garde).execute(&mut *t).await?;
    sqlx::query("delete from jetons where compte = $1").bind(id).execute(&mut *t).await?;
    Ok(t.commit().await?)
}

/// Bon mot de passe ? Un compte importé passe alors à la protection d'aujourd'hui, sans rien demander au joueur.
pub async fn mdp_bon(base: &PgPool, c: &Compte, mdp: &str) -> Result<bool> {
    let bon = secret::verifier(mdp, &c.mdp).await?;
    if bon && c.mdp.starts_with("ancien$") {
        sqlx::query("update comptes set mdp = $2 where id = $1 and mdp = $3").bind(&c.id).bind(secret::chiffrer(mdp).await?).bind(&c.mdp).execute(base).await?;
    }
    Ok(bon)
}

/// Un essai raté : cinq de suite, et le compte attend une minute.
pub async fn rate(base: &PgPool, id: &str) -> Result<()> {
    sqlx::query("update comptes set echecs = case when echecs >= 4 then 0 else echecs + 1 end,
        bloque_jusqua = case when echecs >= 4 then $2 else bloque_jusqua end where id = $1").bind(id).bind(ici() + 60).execute(base).await?;
    Ok(())
}

pub async fn nouveau_code(base: &PgPool, id: &str, pour: &str) -> Result<String> {
    let code = format!("{:06}", rand_code());
    sqlx::query("update comptes set code = $2, code_pour = $3, code_fin = $4, code_envoye = $5, code_essais = 0 where id = $1")
        .bind(id).bind(&code).bind(pour).bind(ici() + CODE_DUREE).bind(ici()).execute(base).await?;
    Ok(code)
}

fn rand_code() -> u32 { u32::from_str_radix(&hasard(4), 16).unwrap_or(0) % 1_000_000 }

/// Le code reçu par e-mail : il sert une fois, et dix essais ratés l'annulent.
pub async fn code_bon(base: &PgPool, id: &str, pour: &str, code: &str) -> Result<bool> {
    let bon = sqlx::query("update comptes set code = null where id = $1 and code = $2 and code_pour = $3 and code_fin > $4 and code_essais < $5")
        .bind(id).bind(code.trim()).bind(pour).bind(ici()).bind(CODE_ESSAIS).execute(base).await?.rows_affected() == 1;
    if !bon { sqlx::query("update comptes set code_essais = code_essais + 1 where id = $1").bind(id).execute(base).await?; }
    Ok(bon)
}

pub async fn nouveau_jeton(base: &PgPool, id: &str) -> Result<String> {
    let jeton = hasard(24);
    sqlx::query("insert into jetons (empreinte, compte) values ($1, $2)").bind(secret::empreinte(&jeton)).bind(id).execute(base).await?;
    sqlx::query("delete from jetons where compte = $1 and empreinte not in (select empreinte from jetons where compte = $1 order by vu desc limit $2)")
        .bind(id).bind(JETONS_MAX).execute(base).await?;
    Ok(jeton)
}

/// Un jeton pas utilisé depuis six mois ne marche plus.
pub async fn par_jeton(base: &PgPool, jeton: &str) -> Result<Option<Compte>> {
    let id: Option<String> = sqlx::query_scalar("update jetons set vu = now() where empreinte = $1 and vu > now() - interval '180 days' returning compte")
        .bind(secret::empreinte(jeton)).fetch_optional(base).await?;
    match id { Some(id) => par_id(base, &id).await, None => Ok(None) }
}

pub async fn oublier_jeton(base: &PgPool, jeton: &str) -> Result<()> {
    sqlx::query("delete from jetons where empreinte = $1").bind(secret::empreinte(jeton)).execute(base).await?;
    Ok(())
}
