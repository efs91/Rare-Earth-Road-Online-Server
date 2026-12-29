//! Les e-mails : confirmation d'un compte, nouveau mot de passe. Un seul à la fois, par le relais du VPS (réglages SMTP_*).
use anyhow::{Context, Result};
use commun::langue::Textes;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor, message::{Mailbox, header::ContentType}, transport::smtp::authentication::Credentials};
use std::env;
use tokio::sync::mpsc;
use tracing::{info, warn};

/// Un code à envoyer : à quelle adresse, dans quelle langue, depuis quel jeu, à qui et pourquoi.
pub struct Envoi<'a> { pub a: &'a str, pub lg: &'a str, pub jeu: &'a str, pub nom: &'a str, pub identifiant: &'a str, pub pour: &'a str, pub code: &'a str }

pub struct Courrier { file: Option<mpsc::Sender<Message>>, de: String }

pub fn nom_du_jeu(jeu: &str) -> &'static str { if jeu == "rc" { "Robot Combat" } else { "Rare Earth Road Online" } }

fn proteger(t: &str) -> String { t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }

impl Courrier {
    /// Sans SMTP_HOST (sur le PC), rien ne part : les codes sont écrits dans le journal, pour pouvoir essayer.
    pub fn ouvrir() -> Result<Self> {
        let lire = |nom: &str| env::var(nom).ok().filter(|v| !v.is_empty());
        let de = lire("MAIL_FROM").unwrap_or("contact@efs91.fr".into());
        let Some(hote) = lire("SMTP_HOST") else {
            warn!("Pas de relais d'e-mails : les codes seront écrits ici");
            return Ok(Self { file: None, de });
        };
        let mut relais = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(hote)
            .port(lire("SMTP_PORT").map_or(Ok(2525), |p| p.parse()).context("SMTP_PORT")?);
        if let Some(qui) = lire("SMTP_USER") { relais = relais.credentials(Credentials::new(qui, lire("SMTP_PASSWORD").unwrap_or_default())) }
        let relais = relais.build();
        let (file, mut recus) = mpsc::channel::<Message>(200);
        tokio::spawn(async move {
            while let Some(m) = recus.recv().await {
                match relais.send(m).await {
                    Ok(_) => info!("E-mail envoyé"),
                    Err(e) => warn!("E-mail pas envoyé : {e}"),
                }
            }
        });
        Ok(Self { file: Some(file), de })
    }

    /// Le code pour confirmer une adresse ou choisir un nouveau mot de passe, dans la langue du joueur.
    pub fn code(&self, textes: &Textes, e: &Envoi) {
        let Envoi { a, lg, jeu, nom, identifiant, pour, code } = *e;
        let Some(file) = &self.file else { info!("Code « {pour} » de {identifiant} : {code}"); return };
        let titre = nom_du_jeu(jeu);
        let t = |c: &str, v: &[&str]| textes.phrase(lg, c, v);
        let (sujet, lignes) = if pour == "reset" {
            (t("mail.sujet_mot_de_passe", &[titre, code]), [t("mail.code_mot_de_passe", &[]),
                t("mail.identifiant", &[&format!("<b>{}</b>", proteger(identifiant))]) + "</p><p>" + &t("mail.rien_demande", &[])])
        } else {
            (t("mail.sujet_confirmer", &[titre, code]), [t("mail.code_confirmer", &[]), t("mail.tape_le", &[])])
        };
        let html = format!("<div style=\"font-family:Arial,sans-serif;font-size:16px;max-width:520px\"><h2 style=\"color:#e76f51\">{titre}</h2><h3>{}</h3>\
            <p>{}</p><p style=\"font-size:32px;letter-spacing:6px;font-weight:bold\">{code}</p><p>{}</p></div>", t("mail.bonjour", &[&proteger(nom)]), lignes[0], lignes[1]);
        let boite = |nom: Option<String>, adresse: &str| adresse.parse().map(|a| Mailbox::new(nom, a));
        let m = boite(Some(titre.into()), &self.de).and_then(|de| Ok((de, boite(None, a)?))).map(|(de, a)|
            Message::builder().from(de).to(a).subject(sujet).header(ContentType::TEXT_HTML).body(html));
        match m {
            Ok(Ok(m)) => if file.try_send(m).is_err() { warn!("Trop d'e-mails en attente : un code n'est pas parti") },
            _ => warn!("Adresse d'e-mail refusée"),
        }
    }
}
