//! Outgoing e-mail over SMTP: `SMTP_HOST`, `SMTP_PORT` (465 = TLS, else STARTTLS),
//! `SMTP_USER`, `SMTP_PASSWORD` and `MAIL_FROM` (default `SMTP_USER`).

use lettre::message::{header::ContentType, Mailbox};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

pub struct Mailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

pub(crate) fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

impl Mailer {
    /// None when no mail account is set up.
    pub fn from_env() -> Result<Option<Self>, String> {
        let Some(host) = env("SMTP_HOST") else {
            return Ok(None);
        };
        let port = env("SMTP_PORT").and_then(|p| p.parse().ok()).unwrap_or(465);
        let user = env("SMTP_USER");
        let from = env("MAIL_FROM")
            .or_else(|| user.clone())
            .ok_or("MAIL_FROM or SMTP_USER is needed")?;
        let from = if from.contains('<') {
            from
        } else {
            format!("Rustling Chains <{from}>")
        };
        type Smtp = AsyncSmtpTransport<Tokio1Executor>;
        let mut builder = if matches!(host.as_str(), "localhost" | "127.0.0.1") {
            // A mail server on this machine speaks without TLS
            Smtp::builder_dangerous(&host)
        } else if port == 465 {
            Smtp::relay(&host).map_err(|e| e.to_string())?
        } else {
            Smtp::starttls_relay(&host).map_err(|e| e.to_string())?
        }
        .port(port);
        if let Some(user) = user {
            builder = builder.credentials(Credentials::new(user, env("SMTP_PASSWORD").unwrap_or_default()));
        }
        Ok(Some(Self {
            transport: builder.build(),
            from: from.parse().map_err(|e| format!("MAIL_FROM: {e}"))?,
        }))
    }

    pub async fn send(&self, to: &str, subject: &str, text: String) -> Result<(), String> {
        let message = Message::builder()
            .from(self.from.clone())
            .to(to.parse().map_err(|e| format!("the address: {e}"))?)
            .subject(subject)
            .header(ContentType::TEXT_PLAIN)
            .body(text)
            .map_err(|e| e.to_string())?;
        self.transport.send(message).await.map_err(|e| e.to_string())?;
        Ok(())
    }
}
