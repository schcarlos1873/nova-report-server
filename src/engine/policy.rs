//! Política de segurança do servidor para definições `.nrep`.
//!
//! No desktop o usuário só lê os próprios arquivos e variáveis. No servidor, o `.nrep`
//! vem de terceiros e roda com os privilégios do processo. Sem esta política:
//! - `connectionStringRef` leria QUALQUER variável de ambiente (ex.: `NOVA_MASTER_KEY`, `DATABASE_URL`);
//! - fontes inline com `path`/`url` leriam arquivos locais do servidor ou fariam SSRF;
//! - imagens `file`/`url` (e elementos imagem com caminho literal) teriam o mesmo efeito.
//!
//! Padrão (nada configurado): toda fonte usa `connectionRef` e as imagens são `embedded` ou `database`.
//!
//! Liberações controladas por allowlist (o administrador decide, o publicador não):
//! - `NOVA_LOCAL_RESOURCE_ROOTS`: pastas (locais ou compartilhamentos de rede montados) de onde
//!   fontes inline de arquivo (`sqlite`, `csv`, `json`) e imagens `file` podem ser lidas;
//! - `NOVA_IMAGE_URL_ALLOWED_HOSTS`: hosts de onde imagens `url` podem ser baixadas (ex.: o banco
//!   de imagens da empresa).
//!
//! Esta checagem é só léxica (sem I/O, roda na publicação). A resolução real (canonicalização,
//! links simbólicos, existência, tamanho e tipo do arquivo) acontece na execução, em `resources`.
//!
//! `NOVA_ALLOW_UNMANAGED_RESOURCES=true` desliga a política inteira (apenas ambientes isolados).

use std::path::{Component, Path, PathBuf};

use nova_domain::report::{IMAGE_REF_PREFIX, ProviderKind, ReportDefinition};
use serde_json::{Value, json};

/// Providers que podem ser declarados inline (sem `connectionRef`): só os baseados em arquivo.
/// Bancos de rede continuam exigindo fonte gerenciada (credencial cifrada, alvo aprovado pelo admin).
pub const INLINE_FILE_PROVIDERS: &[ProviderKind] = &[ProviderKind::Sqlite, ProviderKind::Csv, ProviderKind::Json];

/// Configuração de recursos externos ao `.nrep` (arquivos e URLs).
#[derive(Clone, Debug, Default)]
pub struct ResourcePolicy {
    /// Desliga a política inteira (comportamento do desktop).
    pub allow_unmanaged: bool,
    /// Pastas absolutas permitidas para arquivos (SQLite/CSV/JSON inline e imagens `file`).
    /// Vazio = recurso desativado.
    pub local_roots: Vec<PathBuf>,
    /// Hosts permitidos para imagens `url` (minúsculos; `*.empresa.com` aceita subdomínios).
    /// Vazio = recurso desativado.
    pub image_hosts: Vec<String>,
    /// Aceita `http://` além de `https://` nas imagens `url` (rede interna sem TLS).
    pub image_allow_http: bool,
    /// Tamanho máximo de cada imagem (arquivo ou URL), em bytes.
    pub image_max_bytes: u64,
}

impl ResourcePolicy {
    pub fn host_allowed(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        self.image_hosts.iter().any(|h| match h.strip_prefix("*.") {
            Some(suffix) => host.len() > suffix.len() && host.ends_with(suffix) && host[..host.len() - suffix.len()].ends_with('.'),
            None => *h == host,
        })
    }

    /// Valida uma URL de imagem (esquema e host). Devolve a mensagem de erro, se houver.
    pub fn check_image_url(&self, raw: &str) -> Result<reqwest::Url, String> {
        if self.image_hosts.is_empty() {
            return Err("imagens por URL estão desativadas no servidor (configure NOVA_IMAGE_URL_ALLOWED_HOSTS)".into());
        }
        let url = reqwest::Url::parse(raw.trim()).map_err(|e| format!("URL inválida: {e}"))?;
        match url.scheme() {
            "https" => {}
            "http" if self.image_allow_http => {}
            "http" => return Err("apenas https:// é permitido para imagens (NOVA_IMAGE_URL_ALLOW_HTTP desativado)".into()),
            s => return Err(format!("esquema '{s}' não permitido para imagens")),
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("URL de imagem não pode conter usuário/senha".into());
        }
        let host = url.host_str().unwrap_or("");
        if !self.host_allowed(host) {
            return Err(format!("host '{host}' não está na lista de hosts de imagem permitidos"));
        }
        Ok(url)
    }

    /// Caminho de arquivo de uma fonte de dados CADASTRADA (gerenciada pelo administrador, permissão
    /// `datasources.write`): qualquer caminho completo é aceito, local ou de rede (`/mnt/dados/x.db`,
    /// `\\srv\share\x.db`), sem depender de `NOVA_LOCAL_RESOURCE_ROOTS`. Só exige caminho absoluto
    /// (o diretório de trabalho do processo não é referência estável) e recusa URIs.
    pub fn check_managed_file_path(raw: &str) -> Result<(), String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("informe o caminho do arquivo (campo path)".into());
        }
        if raw.contains("://") || raw.to_ascii_lowercase().starts_with("file:") {
            return Err("informe um caminho de arquivo, não uma URI".into());
        }
        if !Path::new(raw).is_absolute() {
            return Err("informe o caminho completo do arquivo (ex.: /srv/relatorios/dados/vendas.db)".into());
        }
        Ok(())
    }

    /// Checagem léxica de um caminho local (sem acessar o disco).
    pub fn check_local_path(&self, raw: &str) -> Result<(), String> {
        if self.local_roots.is_empty() {
            return Err("arquivos locais estão desativados no servidor (configure NOVA_LOCAL_RESOURCE_ROOTS)".into());
        }
        let raw = raw.trim();
        if raw.is_empty() {
            return Err("caminho vazio".into());
        }
        // Evita que o SQLite interprete o caminho como URI (`file:...?mode=...`) e esquemas em geral.
        if raw.contains("://") || raw.to_ascii_lowercase().starts_with("file:") {
            return Err("informe um caminho de arquivo, não uma URI".into());
        }
        let p = Path::new(raw);
        if p.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err("caminho com '..' não é permitido".into());
        }
        if p.is_absolute() && !self.local_roots.iter().any(|r| p.starts_with(r)) {
            return Err("caminho fora das pastas permitidas (NOVA_LOCAL_RESOURCE_ROOTS)".into());
        }
        Ok(())
    }
}

/// Comando SQL que abre outro arquivo de banco (`ATTACH`): escaparia das pastas permitidas.
fn sqlite_attaches(sql: &str) -> bool {
    sql.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|t| t.eq_ignore_ascii_case("attach"))
}

/// Elemento imagem com origem literal (não `image:` nem `data:`) = caminho de arquivo lido pelo engine.
pub fn literal_image_path(source: &str) -> Option<&str> {
    let s = source.trim();
    (!s.is_empty() && !s.starts_with(IMAGE_REF_PREFIX) && !s.starts_with("data:")).then_some(s)
}

pub fn check(def: &ReportDefinition, policy: &ResourcePolicy) -> Vec<Value> {
    if policy.allow_unmanaged {
        return Vec::new();
    }
    let mut issues = Vec::new();
    let mut push = |path: String, message: String| {
        issues.push(json!({ "severity": "error", "path": path, "message": message, "code": "server_policy" }))
    };
    for ds in &def.data_sources {
        let base = format!("dataSources[{}]", ds.id);
        if ds.connection_string_ref.is_some() {
            push(
                format!("{base}.connectionStringRef"),
                "connectionStringRef não é permitido no servidor; use connectionRef para uma fonte de dados gerenciada".into(),
            );
        }
        if ds.provider == ProviderKind::Sqlite {
            for q in ds.queries.iter().filter(|q| sqlite_attaches(&q.sql)) {
                push(format!("{base}.queries[{}]", q.name), "ATTACH não é permitido em consultas SQLite no servidor".into());
            }
        }
        if ds.connection_ref.is_some() || ds.connection_string_ref.is_some() {
            continue;
        }
        if !INLINE_FILE_PROVIDERS.contains(&ds.provider) {
            push(
                base,
                format!(
                    "fonte inline do provider '{}' não é permitida; inline só para sqlite, csv e json (demais: use connectionRef)",
                    ds.provider.id()
                ),
            );
            continue;
        }
        match ds.options.get("path") {
            None => push(format!("{base}.options.path"), "fonte inline de arquivo exige options.path".into()),
            Some(p) => {
                if let Err(m) = policy.check_local_path(p) {
                    push(format!("{base}.options.path"), m);
                }
            }
        }
        if ds.options.contains_key("url") {
            push(format!("{base}.options.url"), "options.url não é permitido em fonte inline; use options.path".into());
        }
    }
    issues
}

/// No servidor TODA fonte do relatório é uma fonte associada, qualquer que seja o banco: fonte sem
/// `connectionRef` (inline com `options` ou `connectionStringRef`) passa a usar `connectionRef = id`.
/// Assim ela aparece em "Fontes de dados" do relatório, pode ser associada a qualquer fonte cadastrada
/// e a publicação cadastra um esboço com as `options` do `.nrep` (ex.: `path` do SQLite).
/// O conteúdo publicado não é alterado: a conversão é feita a cada leitura.
pub fn require_managed_sources(def: &mut ReportDefinition) {
    for ds in def.data_sources.iter_mut() {
        if ds.connection_ref.as_deref().is_none_or(|r| r.trim().is_empty()) {
            ds.connection_ref = Some(ds.id.clone());
            ds.connection_string_ref = None;
        }
    }
}

/// Aliases (`connectionRef`) referenciados pelo relatório, sem repetição.
pub fn referenced_sources(def: &ReportDefinition) -> Vec<String> {
    let mut v: Vec<String> = def.data_sources.iter().filter_map(|d| d.connection_ref.clone()).collect();
    v.sort();
    v.dedup();
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn def(ds: serde_json::Value, images: serde_json::Value) -> ReportDefinition {
        def_with_bands(ds, images, json!([]))
    }

    fn def_with_bands(ds: serde_json::Value, images: serde_json::Value, bands: serde_json::Value) -> ReportDefinition {
        let text = json!({
            "$schema": "https://novareport.dev/schema/nrep-1.json",
            "schemaVersion": "1.0",
            "meta": { "title": "t" },
            "dataSources": ds,
            "images": images,
            "bands": bands
        });
        ReportDefinition::from_json(&text.to_string()).expect("nrep de teste válido")
    }

    fn root() -> PathBuf {
        if cfg!(windows) { PathBuf::from(r"C:\dados") } else { PathBuf::from("/srv/dados") }
    }

    fn allowed() -> ResourcePolicy {
        ResourcePolicy {
            local_roots: vec![root()],
            image_hosts: vec!["imagens.empresa.com.br".into(), "*.cdn.empresa.com.br".into()],
            image_max_bytes: 1024,
            ..Default::default()
        }
    }

    fn inside(rel: &str) -> String {
        root().join(rel).to_string_lossy().into_owned()
    }

    #[test]
    fn managed_source_is_allowed() {
        let d = def(json!([{ "id": "main", "provider": "postgres", "connectionRef": "ERP" }]), json!([]));
        assert!(check(&d, &ResourcePolicy::default()).is_empty());
        assert_eq!(referenced_sources(&d), vec!["ERP".to_string()]);
    }

    #[test]
    fn default_policy_rejects_inline_env_and_file_resources() {
        let d = def(
            json!([
                { "id": "a", "provider": "sqlite", "options": { "path": "/etc/passwd" } },
                { "id": "b", "provider": "postgres", "connectionStringRef": "NOVA_MASTER_KEY" }
            ]),
            json!([{ "name": "logo", "kind": "file", "value": "/etc/hosts" }]),
        );
        let issues = check(&d, &ResourcePolicy::default());
        // a: arquivos desativados; b: env ref (imagens não entram: viram marcador + aviso na execução)
        assert_eq!(issues.len(), 2, "{issues:?}");
        assert!(check(&d, &ResourcePolicy { allow_unmanaged: true, ..Default::default() }).is_empty());
    }

    #[test]
    fn inline_file_sources_inside_roots_are_allowed() {
        let d = def(
            json!([
                { "id": "a", "provider": "sqlite", "options": { "path": inside("vendas.db") } },
                { "id": "b", "provider": "csv", "options": { "path": "sub/clientes.csv" } },
                { "id": "c", "provider": "json", "options": { "path": inside("x/itens.json") } }
            ]),
            json!([]),
        );
        assert!(check(&d, &allowed()).is_empty(), "{:?}", check(&d, &allowed()));
    }

    #[test]
    fn inline_paths_outside_roots_or_traversal_are_rejected() {
        let outside = if cfg!(windows) { r"C:\Windows\x.db" } else { "/etc/x.db" };
        let d = def(
            json!([
                { "id": "a", "provider": "sqlite", "options": { "path": outside } },
                { "id": "b", "provider": "sqlite", "options": { "path": "../fora.db" } },
                { "id": "c", "provider": "sqlite", "options": { "path": "file:/srv/dados/x.db?mode=rw" } },
                { "id": "d", "provider": "sqlite", "options": {} },
                { "id": "e", "provider": "postgres", "options": { "host": "10.0.0.5" } },
                { "id": "f", "provider": "json", "options": { "path": "a.json", "url": "http://169.254.169.254/" } }
            ]),
            json!([]),
        );
        let issues = check(&d, &allowed());
        assert_eq!(issues.len(), 6, "{issues:?}");
    }

    #[test]
    fn every_source_becomes_managed_with_its_id_as_alias() {
        let mut d = def(
            json!([
                { "id": "vendas", "provider": "sqlite", "options": { "path": "dados/vendas.db" } },
                { "id": "erp", "provider": "postgres", "connectionStringRef": "ERP_CS" },
                { "id": "x", "provider": "mssql", "connectionRef": "Producao" },
                { "id": "y", "provider": "mssql", "connectionRef": "  " }
            ]),
            json!([]),
        );
        require_managed_sources(&mut d);
        let refs: Vec<_> = d.data_sources.iter().map(|s| s.connection_ref.as_deref().unwrap()).collect();
        assert_eq!(refs, ["vendas", "erp", "Producao", "y"]);
        assert!(d.data_sources.iter().all(|s| s.connection_string_ref.is_none()));
        // o caminho do .nrep segue nas options (vira o esboço da fonte na publicação)
        assert_eq!(d.data_sources[0].options.get("path").map(String::as_str), Some("dados/vendas.db"));
        // nada inline sobra para a política de pastas, mesmo sem NOVA_LOCAL_RESOURCE_ROOTS
        assert!(check(&d, &ResourcePolicy::default()).is_empty(), "{:?}", check(&d, &ResourcePolicy::default()));
        assert_eq!(referenced_sources(&d), vec!["Producao", "erp", "vendas", "y"]);
    }

    #[test]
    fn sqlite_attach_is_rejected_even_on_managed_sources() {
        let d = def(
            json!([{ "id": "a", "provider": "sqlite", "connectionRef": "LOCAL",
                     "queries": [{ "name": "q", "sql": "ATTACH DATABASE '/etc/x.db' AS x; SELECT 1" }] }]),
            json!([]),
        );
        assert_eq!(check(&d, &allowed()).len(), 1);
        assert!(!sqlite_attaches("SELECT attachment FROM t"));
    }
}
