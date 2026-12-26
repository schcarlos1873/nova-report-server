//! Configuração por variáveis de ambiente (12-factor). Segredos nunca têm valor padrão.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;

use crate::engine::policy::ResourcePolicy;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("variável obrigatória ausente: {0}")]
    Missing(&'static str),
    #[error("valor inválido em {0}: {1}")]
    Invalid(&'static str, String),
}

#[derive(Clone, Debug)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub from: String,
    /// `starttls` (padrão), `tls` (implícito, 465) ou `none` (apenas desenvolvimento).
    pub security: String,
    /// Domínios de destino permitidos (vazio = qualquer). Reduz risco de exfiltração de dados.
    pub allowed_domains: Vec<String>,
}

#[derive(Clone)]
pub struct Config {
    pub bind_addr: SocketAddr,
    pub database_url: String,
    pub db_max_connections: u32,
    /// Chave HMAC do JWT (mínimo 32 bytes).
    pub jwt_secret: Vec<u8>,
    pub jwt_ttl: Duration,
    /// Chave mestra AES-256 para credenciais de fontes de dados (32 bytes, base64).
    pub master_key: [u8; 32],
    /// Usuário admin criado no primeiro start, se não houver usuários.
    pub bootstrap_admin: Option<(String, String)>,
    pub max_concurrent_renders: usize,
    pub render_timeout: Duration,
    pub max_body_bytes: usize,
    /// Grava os valores de parâmetros no log de execução (podem conter dados pessoais — LGPD).
    pub log_parameters: bool,
    /// Política de arquivos/URLs referenciados pelo .nrep (allowlists; tudo desativado por padrão).
    pub resources: ResourcePolicy,
    pub scheduler_enabled: bool,
    pub scheduler_interval: Duration,
    /// Raiz das entregas por arquivo. Sem ela, assinaturas de arquivo são recusadas.
    pub delivery_dir: Option<PathBuf>,
    pub smtp: Option<SmtpConfig>,
    /// Pastas extras de extensões (códigos de barras, fontes) do nova-report.
    pub extensions_dirs: Vec<PathBuf>,
    /// Carrega as fontes instaladas no sistema (padrão `true`, como o designer). Sem elas, fontes como
    /// Arial e Impact caem na fonte padrão do engine e o relatório não fica fiel ao design.
    pub system_fonts: bool,
    /// Pastas absolutas só de fontes (`NOVA_FONTS_DIRS`): basta copiar `.ttf`/`.otf`/`.ttc`/`.otc`
    /// (subpastas até 4 níveis) e reiniciar. Vazio = só embutidas, extensões e sistema.
    pub fonts_dirs: Vec<PathBuf>,
    /// `NOVA_CORS_ORIGINS`: origens que podem chamar `/api/v1` pelo navegador (componente embutido).
    /// Vazio = CORS desligado (só a mesma origem).
    pub cors_origins: Vec<String>,
    /// Pasta do build estático da aplicação web (`index.html` + `assets/`), servida na mesma
    /// origem da API. `None` = servidor sem UI. Só é preenchida se `<dir>/index.html` existir.
    pub web_dir: Option<PathBuf>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Nunca imprime segredos.
        f.debug_struct("Config")
            .field("bind_addr", &self.bind_addr)
            .field("db_max_connections", &self.db_max_connections)
            .field("jwt_ttl", &self.jwt_ttl)
            .field("max_concurrent_renders", &self.max_concurrent_renders)
            .field("render_timeout", &self.render_timeout)
            .field("log_parameters", &self.log_parameters)
            .field("resources", &self.resources)
            .field("scheduler_enabled", &self.scheduler_enabled)
            .field("delivery_dir", &self.delivery_dir)
            .field("smtp", &self.smtp.as_ref().map(|s| (&s.host, s.port)))
            .field("web_dir", &self.web_dir)
            .finish_non_exhaustive()
    }
}

fn var(name: &'static str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

fn required(name: &'static str) -> Result<String, ConfigError> {
    var(name).ok_or(ConfigError::Missing(name))
}

fn parse<T: std::str::FromStr>(name: &'static str, default: T) -> Result<T, ConfigError>
where
    T::Err: std::fmt::Display,
{
    match var(name) {
        None => Ok(default),
        Some(v) => v.parse().map_err(|e: T::Err| ConfigError::Invalid(name, e.to_string())),
    }
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let jwt_secret = required("NOVA_JWT_SECRET")?.into_bytes();
        if jwt_secret.len() < 32 {
            return Err(ConfigError::Invalid("NOVA_JWT_SECRET", "mínimo de 32 bytes".into()));
        }
        let master_key = parse_master_key(&required("NOVA_MASTER_KEY")?)?;

        let bootstrap_admin = match (var("NOVA_ADMIN_USER"), var("NOVA_ADMIN_PASSWORD")) {
            (Some(u), Some(p)) => Some((u, p)),
            _ => None,
        };

        let smtp = match var("NOVA_SMTP_HOST") {
            None => None,
            Some(host) => Some(SmtpConfig {
                host,
                port: parse("NOVA_SMTP_PORT", 587u16)?,
                username: var("NOVA_SMTP_USER"),
                password: var("NOVA_SMTP_PASSWORD"),
                from: required("NOVA_SMTP_FROM")?,
                security: var("NOVA_SMTP_SECURITY").unwrap_or_else(|| "starttls".into()),
                allowed_domains: var("NOVA_SMTP_ALLOWED_DOMAINS")
                    .map(|v| v.split(',').map(|d| d.trim().to_ascii_lowercase()).filter(|d| !d.is_empty()).collect())
                    .unwrap_or_default(),
            }),
        };

        Ok(Self {
            bind_addr: parse("NOVA_BIND_ADDR", SocketAddr::from(([127, 0, 0, 1], 8080)))?,
            database_url: required("DATABASE_URL")?,
            db_max_connections: parse("NOVA_DB_MAX_CONNECTIONS", 10u32)?,
            jwt_secret,
            jwt_ttl: Duration::from_secs(parse("NOVA_JWT_TTL_MINUTES", 60u64)? * 60),
            master_key,
            bootstrap_admin,
            max_concurrent_renders: parse("NOVA_MAX_CONCURRENT_RENDERS", 4usize)?.max(1),
            render_timeout: Duration::from_secs(parse("NOVA_RENDER_TIMEOUT_SECS", 300u64)?),
            max_body_bytes: parse("NOVA_MAX_BODY_BYTES", 10 * 1024 * 1024usize)?,
            log_parameters: parse("NOVA_LOG_PARAMETERS", false)?,
            resources: resource_policy()?,
            scheduler_enabled: parse("NOVA_SCHEDULER_ENABLED", true)?,
            scheduler_interval: Duration::from_secs(parse("NOVA_SCHEDULER_INTERVAL_SECS", 30u64)?.max(5)),
            delivery_dir: var("NOVA_DELIVERY_DIR").map(PathBuf::from),
            smtp,
            extensions_dirs: var("NOVA_EXTENSIONS_DIRS")
                .map(|v| std::env::split_paths(&v).collect())
                .unwrap_or_default(),
            system_fonts: parse("NOVA_SYSTEM_FONTS", true)?,
            fonts_dirs: fonts_dirs(var("NOVA_FONTS_DIRS"))?,
            cors_origins: cors_origins(var("NOVA_CORS_ORIGINS"))?,
            web_dir: var("NOVA_WEB_DIR").map(PathBuf::from).and_then(validate_web_dir),
        })
    }
}

/// `NOVA_FONTS_DIRS`: lista de pastas absolutas (separador do SO). Pasta inexistente só gera aviso.
fn fonts_dirs(raw: Option<String>) -> Result<Vec<PathBuf>, ConfigError> {
    let dirs: Vec<PathBuf> = raw
        .map(|v| std::env::split_paths(&v).filter(|p| !p.as_os_str().is_empty()).collect())
        .unwrap_or_default();
    for d in &dirs {
        if !d.is_absolute() {
            return Err(ConfigError::Invalid("NOVA_FONTS_DIRS", format!("caminho não absoluto: {}", d.display())));
        }
        if !d.is_dir() {
            tracing::warn!(pasta = %d.display(), "NOVA_FONTS_DIRS: pasta inacessível no momento");
        }
    }
    Ok(dirs)
}

/// `NOVA_CORS_ORIGINS`: `http(s)://host[:porta]` separados por vírgula. Sem curinga, caminho, query ou
/// credenciais na URL: a origem precisa bater exatamente com a do navegador.
fn cors_origins(raw: Option<String>) -> Result<Vec<String>, ConfigError> {
    let mut out = Vec::new();
    for item in raw.unwrap_or_default().split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let bad = |why: &str| ConfigError::Invalid("NOVA_CORS_ORIGINS", format!("{item}: {why}"));
        let rest = item
            .strip_prefix("https://")
            .or_else(|| item.strip_prefix("http://"))
            .ok_or_else(|| bad("use http:// ou https://"))?;
        if item.contains('*') {
            return Err(bad("curinga não é permitido; liste cada origem"));
        }
        if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) {
            return Err(bad("informe só esquema, host e porta (sem caminho, ex.: https://erp.empresa.com)"));
        }
        let port = if rest.starts_with('[') { rest.rsplit_once("]:").map(|(_, p)| p) } else { rest.split_once(':').map(|(_, p)| p) };
        if port.is_some_and(|p| p.parse::<u16>().is_err()) {
            return Err(bad("porta inválida"));
        }
        let origin = item.to_ascii_lowercase();
        if !out.contains(&origin) {
            out.push(origin);
        }
    }
    Ok(out)
}

fn resource_policy() -> Result<ResourcePolicy, ConfigError> {
    let local_roots: Vec<PathBuf> = var("NOVA_LOCAL_RESOURCE_ROOTS")
        .map(|v| std::env::split_paths(&v).filter(|p| !p.as_os_str().is_empty()).collect())
        .unwrap_or_default();
    for root in &local_roots {
        if !root.is_absolute() {
            return Err(ConfigError::Invalid("NOVA_LOCAL_RESOURCE_ROOTS", format!("caminho não absoluto: {}", root.display())));
        }
        if root.parent().is_none() {
            return Err(ConfigError::Invalid("NOVA_LOCAL_RESOURCE_ROOTS", "a raiz do sistema de arquivos não é permitida".into()));
        }
        // Compartilhamento ainda não montado não impede a subida: falha só na execução que o usar.
        if !root.is_dir() {
            tracing::warn!(root = %root.display(), "NOVA_LOCAL_RESOURCE_ROOTS: pasta inacessível no momento");
        }
    }
    let image_hosts: Vec<String> = var("NOVA_IMAGE_URL_ALLOWED_HOSTS")
        .map(|v| v.split(',').map(|h| h.trim().trim_end_matches('.').to_ascii_lowercase()).filter(|h| !h.is_empty()).collect())
        .unwrap_or_default();
    if let Some(bad) = image_hosts.iter().find(|h| *h == "*" || h.contains('/') || h.contains(':') || h.trim_start_matches("*.").contains('*')) {
        return Err(ConfigError::Invalid(
            "NOVA_IMAGE_URL_ALLOWED_HOSTS",
            format!("'{bad}': use nomes de host (ex.: imagens.empresa.com.br ou *.cdn.empresa.com.br)"),
        ));
    }
    Ok(ResourcePolicy {
        allow_unmanaged: parse("NOVA_ALLOW_UNMANAGED_RESOURCES", false)?,
        local_roots,
        image_hosts,
        image_allow_http: parse("NOVA_IMAGE_URL_ALLOW_HTTP", false)?,
        image_max_bytes: parse("NOVA_IMAGE_MAX_BYTES", 5 * 1024 * 1024u64)?,
    })
}

/// UI ausente/incompleta não derruba o servidor: a API continua disponível, só sem a aplicação web.
pub fn validate_web_dir(dir: PathBuf) -> Option<PathBuf> {
    if dir.join("index.html").is_file() {
        Some(dir)
    } else {
        tracing::warn!(
            web_dir = %dir.display(),
            "NOVA_WEB_DIR sem index.html; aplicação web desativada (API segue disponível)"
        );
        None
    }
}

pub fn parse_master_key(text: &str) -> Result<[u8; 32], ConfigError> {
    let bytes = B64
        .decode(text.trim())
        .map_err(|e| ConfigError::Invalid("NOVA_MASTER_KEY", format!("base64 inválido: {e}")))?;
    bytes
        .try_into()
        .map_err(|_| ConfigError::Invalid("NOVA_MASTER_KEY", "deve ter exatamente 32 bytes (base64)".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cors_origins_are_exact_origins() {
        assert!(cors_origins(None).unwrap().is_empty());
        assert_eq!(
            cors_origins(Some(" https://ERP.empresa.com , http://localhost:4200,http://localhost:4200".into())).unwrap(),
            vec!["https://erp.empresa.com", "http://localhost:4200"]
        );
        for bad in ["*", "https://*.empresa.com", "erp.empresa.com", "https://erp.empresa.com/", "https://a.com/x",
                    "http://localhost:porta", "https://user@a.com"] {
            assert!(matches!(cors_origins(Some(bad.into())), Err(ConfigError::Invalid("NOVA_CORS_ORIGINS", _))), "{bad}");
        }
    }

    #[test]
    fn fonts_dirs_must_be_absolute() {
        assert!(fonts_dirs(None).unwrap().is_empty());
        assert!(matches!(fonts_dirs(Some("fontes".into())), Err(ConfigError::Invalid("NOVA_FONTS_DIRS", _))));
        let abs = std::env::temp_dir();
        assert_eq!(fonts_dirs(Some(abs.to_string_lossy().into_owned())).unwrap(), vec![abs]);
    }
}
