//! Entrega do resultado de uma assinatura: arquivo (pasta compartilhada) ou e-mail (SMTP).
//!
//! Configurações (`delivery_config`):
//! - `file`:  `{ "path": "financeiro/mensal" }` — relativo a `NOVA_DELIVERY_DIR`, sem `..`.
//! - `email`: `{ "to": ["a@empresa.com"], "subject": "opcional" }` — até 50 destinatários.

use std::path::{Component, Path, PathBuf};

use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::Deserialize;

use crate::config::{Config, SmtpConfig};
use crate::engine::OutputFormat;

const MAX_RECIPIENTS: usize = 50;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileDelivery {
    #[serde(default)]
    path: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EmailDelivery {
    to: Vec<String>,
    #[serde(default)]
    subject: Option<String>,
}

/// Valida a configuração no cadastro da assinatura (falha cedo, não às 3h da manhã).
pub fn validate(kind: &str, config: &serde_json::Value, cfg: &Config) -> Result<(), String> {
    match kind {
        "file" => {
            if cfg.delivery_dir.is_none() {
                return Err("entrega por arquivo desabilitada: NOVA_DELIVERY_DIR não configurado".into());
            }
            let f: FileDelivery = serde_json::from_value(config.clone()).map_err(|e| format!("delivery_config: {e}"))?;
            safe_relative(&f.path).map(|_| ())
        }
        "email" => {
            let smtp = cfg.smtp.as_ref().ok_or("entrega por e-mail desabilitada: SMTP não configurado")?;
            let e: EmailDelivery = serde_json::from_value(config.clone()).map_err(|e| format!("delivery_config: {e}"))?;
            if e.to.is_empty() || e.to.len() > MAX_RECIPIENTS {
                return Err(format!("informe de 1 a {MAX_RECIPIENTS} destinatários"));
            }
            for addr in &e.to {
                let mb: Mailbox = addr.parse().map_err(|_| format!("e-mail inválido: {addr}"))?;
                if !smtp.allowed_domains.is_empty() {
                    let domain = mb.email.domain().to_ascii_lowercase();
                    if !smtp.allowed_domains.contains(&domain) {
                        return Err(format!("domínio não permitido para entrega: {domain}"));
                    }
                }
            }
            Ok(())
        }
        other => Err(format!("tipo de entrega desconhecido: {other}")),
    }
}

/// Caminho relativo sem `..`, raiz ou prefixo de unidade (impede escrita fora da pasta de entrega).
pub fn safe_relative(p: &str) -> Result<PathBuf, String> {
    let path = Path::new(p);
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::Normal(s) => out.push(s),
            Component::CurDir => {}
            _ => return Err(format!("caminho de entrega inválido: {p}")),
        }
    }
    Ok(out)
}

/// Nome de arquivo seguro a partir do nome do relatório.
pub fn file_name(report: &str, format: OutputFormat, at: chrono::DateTime<chrono::Utc>) -> String {
    let base: String = report
        .chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(80)
        .collect();
    let base = if base.trim_matches('_').is_empty() { "relatorio".to_string() } else { base };
    format!("{base}_{}.{}", at.format("%Y%m%d_%H%M%S"), format.extension())
}

pub async fn deliver(
    kind: &str,
    config: &serde_json::Value,
    cfg: &Config,
    report: &str,
    format: OutputFormat,
    bytes: Vec<u8>,
) -> Result<String, String> {
    let name = file_name(report, format, chrono::Utc::now());
    match kind {
        "file" => {
            let root = cfg.delivery_dir.as_ref().ok_or("NOVA_DELIVERY_DIR não configurado")?;
            let f: FileDelivery = serde_json::from_value(config.clone()).map_err(|e| e.to_string())?;
            let dir = root.join(safe_relative(&f.path)?);
            tokio::fs::create_dir_all(&dir).await.map_err(|e| format!("{}: {e}", dir.display()))?;
            let target = dir.join(&name);
            let tmp = dir.join(format!(".{name}.tmp"));
            tokio::fs::write(&tmp, &bytes).await.map_err(|e| format!("{}: {e}", tmp.display()))?;
            tokio::fs::rename(&tmp, &target).await.map_err(|e| format!("{}: {e}", target.display()))?;
            Ok(target.display().to_string())
        }
        "email" => {
            let smtp = cfg.smtp.as_ref().ok_or("SMTP não configurado")?;
            let e: EmailDelivery = serde_json::from_value(config.clone()).map_err(|e| e.to_string())?;
            send_email(smtp, &e, report, &name, format, bytes).await?;
            Ok(format!("{} destinatário(s)", e.to.len()))
        }
        other => Err(format!("tipo de entrega desconhecido: {other}")),
    }
}

async fn send_email(
    smtp: &SmtpConfig,
    e: &EmailDelivery,
    report: &str,
    file: &str,
    format: OutputFormat,
    bytes: Vec<u8>,
) -> Result<(), String> {
    let from: Mailbox = smtp.from.parse().map_err(|_| "NOVA_SMTP_FROM inválido".to_string())?;
    let mut builder = Message::builder()
        .from(from)
        .subject(e.subject.clone().unwrap_or_else(|| format!("Relatório: {report}")));
    for to in &e.to {
        builder = builder.to(to.parse().map_err(|_| format!("e-mail inválido: {to}"))?);
    }
    let content_type = ContentType::parse(format.mime()).map_err(|e| e.to_string())?;
    let body = MultiPart::mixed()
        .singlepart(SinglePart::plain(format!(
            "Segue em anexo o relatório \"{report}\", gerado automaticamente pelo NovaReport Server."
        )))
        .singlepart(Attachment::new(file.to_string()).body(bytes, content_type));
    let message = builder.multipart(body).map_err(|e| e.to_string())?;

    let transport = match smtp.security.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(&smtp.host),
        "none" => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&smtp.host)),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&smtp.host),
    }
    .map_err(|e| e.to_string())?
    .port(smtp.port);
    let transport = match (&smtp.username, &smtp.password) {
        (Some(u), Some(p)) => transport.credentials(Credentials::new(u.clone(), p.clone())),
        _ => transport,
    }
    .build();
    transport.send(message).await.map(|_| ()).map_err(|e| format!("falha no envio SMTP: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal() {
        assert!(safe_relative("financeiro/mensal").is_ok());
        assert!(safe_relative("").is_ok());
        assert!(safe_relative("../etc").is_err());
        assert!(safe_relative("a/../../b").is_err());
        assert!(safe_relative("/etc/cron.d").is_err());
    }

    #[test]
    fn sanitizes_file_name() {
        let at = chrono::DateTime::parse_from_rfc3339("2026-12-20T10:30:00Z").unwrap().with_timezone(&chrono::Utc);
        assert_eq!(file_name("Vendas/Região 2026", OutputFormat::Pdf, at), "Vendas_Região_2026_20261220_103000.pdf");
        assert_eq!(file_name("../..", OutputFormat::Csv, at), "relatorio_20261220_103000.csv");
    }
}
