//! Integração com o `nova-engine` (mesma composição do `nova-cli`, sem SO/arquivos do usuário).
//!
//! Fluxo de uma execução:
//! 1. `.nrep` (texto do banco) → `ReportDefinition::from_json` + validação + política do servidor;
//! 2. fontes `connectionRef` carregadas do banco e decifradas → repositório e cofre EM MEMÓRIA
//!    (as portas do domínio são síncronas; não bloqueamos o runtime consultando o banco nelas);
//! 3. `RenderService::export` roda numa thread de bloqueio (Typst/Polars são CPU-bound),
//!    limitado por semáforo e timeout.

pub mod policy;
pub mod resources;

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use nova_application::connection_resolver::ConnectionResolver;
use nova_application::{DocumentService, ExportFormat, ParameterValues, PreviewResult, RenderService};
use nova_application::ConnectionService;
use nova_application::ports::ConnectorGateway;
use nova_connectors::ConnectorRegistry;
use nova_connectors::store::FsReportRepository;
use nova_connectors::vault::MemoryVault;
use nova_domain::connection::{ConnectionConfig, ConnectionProfile};
use nova_domain::ports::{BarcodeEncoder, ConnectionProfileRepository, CredentialVault};
use nova_domain::report::{ReportDefinition, Severity};
use nova_domain::{DomainError, DomainResult};
use nova_engine::render::{ExtraFont, FontLibrary, ReportCompiler};
use nova_extensions::EnvironmentOptions;
use serde_json::{Value, json};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::error::AppError;

/// Formatos de saída do servidor. `Typst` (código intermediário) só é aceito sob demanda em
/// `POST /reports/{id}/render`: assinaturas usam [`OutputFormat::parse`] (pdf/xlsx/csv).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Pdf,
    Xlsx,
    Csv,
    Typst,
}

impl OutputFormat {
    /// Formatos permitidos em assinaturas/agendador (a tabela `subscriptions` só admite estes).
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "pdf" => Some(Self::Pdf),
            "xlsx" => Some(Self::Xlsx),
            "csv" => Some(Self::Csv),
            _ => None,
        }
    }
    /// Formatos permitidos na execução sob demanda: os de [`parse`](Self::parse) + `typst`/`typ`.
    pub fn parse_on_demand(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "typst" | "typ" => Some(Self::Typst),
            other => Self::parse(other),
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Xlsx => "xlsx",
            Self::Csv => "csv",
            Self::Typst => "typst",
        }
    }
    /// Extensão do arquivo gerado.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Typst => "typ",
            other => other.as_str(),
        }
    }
    pub fn mime(self) -> &'static str {
        match self {
            Self::Pdf => "application/pdf",
            Self::Xlsx => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            Self::Csv => "text/csv; charset=utf-8",
            Self::Typst => "text/plain; charset=utf-8",
        }
    }
    fn engine(self) -> ExportFormat {
        match self {
            Self::Pdf => ExportFormat::Pdf,
            Self::Xlsx => ExportFormat::Xlsx,
            Self::Csv => ExportFormat::Csv,
            Self::Typst => ExportFormat::Typst,
        }
    }
}

/// Teto do teste de conexão (o timeout do executor vale se for menor).
pub const CONNECTION_TEST_MAX: Duration = Duration::from_secs(30);

/// Resultado de um teste de conexão (HTTP 200 mesmo quando falha).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionTestOutcome {
    pub ok: bool,
    pub elapsed_ms: u64,
    pub message: String,
    /// Latência do round-trip medida pelo driver, em ms (só em caso de sucesso).
    pub detail: Option<u64>,
}

/// Parte léxica da validação de fontes de arquivo cadastradas (sem I/O): `Ok(Some(caminho))` = falta
/// conferir no disco; `Ok(None)` = não se aplica (provider de rede ou política desligada); `Err` = recusado.
/// Fontes cadastradas aceitam qualquer caminho completo (local ou de rede), sem `NOVA_LOCAL_RESOURCE_ROOTS`.
fn file_target_to_resolve(policy: &policy::ResourcePolicy, profile: &ConnectionProfile) -> Result<Option<String>, String> {
    if policy.allow_unmanaged || !policy::INLINE_FILE_PROVIDERS.contains(&profile.provider) {
        return Ok(None);
    }
    let raw = profile.path.as_deref().map(str::trim).unwrap_or("");
    policy::ResourcePolicy::check_managed_file_path(raw)?;
    Ok(Some(raw.to_string()))
}

/// Origem exibida para fontes de `NOVA_FONTS_DIRS`.
pub const FONTS_DIR_ORIGIN: &str = "pasta de fontes";

/// Lê as fontes das pastas de `NOVA_FONTS_DIRS` (reusa a descoberta do `nova-extensions`).
/// Falta de LICENSE é comum em fontes do sistema copiadas: só em debug; demais avisos em warn.
fn folder_fonts(dirs: &[std::path::PathBuf]) -> Vec<ExtraFont> {
    use nova_extensions::{Origin, SearchRoot};
    let roots: Vec<SearchRoot> = dirs.iter().map(|d| SearchRoot { dir: d.clone(), origin: Origin::Explicit }).collect();
    let (files, warnings) = nova_extensions::fonts::discover(&roots);
    for w in warnings {
        if w.contains("licença não informada") {
            tracing::debug!("fontes: {w}");
        } else {
            tracing::warn!("fontes: {w}");
        }
    }
    if !dirs.is_empty() {
        tracing::info!(arquivos = files.len(), "fontes de NOVA_FONTS_DIRS");
    }
    files.into_iter().map(|f| ExtraFont { origin: FONTS_DIR_ORIGIN.into(), name: f.name, data: f.data }).collect()
}

/// Mensagem de fonte ausente (publicação e pré-visualização).
pub fn font_message(family: &str) -> String {
    format!(
        "a fonte '{family}' não está instalada no servidor; o texto usa a fonte padrão e o resultado difere do design \
         (instale a fonte no sistema ou copie o arquivo .ttf/.otf para uma pasta de NOVA_FONTS_DIRS e reinicie o servidor)"
    )
}

/// Famílias citadas em `fontFamily` (elementos, estilos, legenda de código de barras...) ausentes de
/// `available` (minúsculas). Na ordem em que aparecem, sem repetição.
fn missing_fonts(def: &ReportDefinition, available: &std::collections::HashSet<String>) -> Vec<String> {
    fn walk(v: &Value, out: &mut Vec<String>) {
        match v {
            Value::Object(m) => {
                for (k, v) in m {
                    if k == "fontFamily" {
                        if let Some(f) = v.as_str().map(str::trim).filter(|f| !f.is_empty()) {
                            out.push(f.to_string());
                        }
                    } else {
                        walk(v, out);
                    }
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut used = Vec::new();
    if let Ok(v) = serde_json::to_value(def) {
        walk(&v, &mut used);
    }
    let mut seen = std::collections::HashSet::new();
    used.into_iter().filter(|f| !available.contains(&f.to_lowercase()) && seen.insert(f.to_lowercase())).collect()
}

/// Limite padrão e máximo de itens de uma lista de valores de parâmetro.
pub const PARAM_VALUES_DEFAULT_LIMIT: usize = 1000;
pub const PARAM_VALUES_MAX_LIMIT: usize = 1000;

/// Aplica o padrão (1000) e o teto (1000) ao `limit` pedido; mínimo 1.
pub fn clamp_values_limit(requested: Option<i64>) -> usize {
    requested.map_or(PARAM_VALUES_DEFAULT_LIMIT, |n| n.clamp(1, PARAM_VALUES_MAX_LIMIT as i64) as usize)
}

/// Fonte de dados já resolvida (perfil + segredo decifrado), válida só durante uma execução.
pub struct ResolvedSource {
    pub profile: ConnectionProfile,
    pub secret: Option<String>,
}

/// Repositório de perfis somente leitura, em memória, por execução.
struct MemoryProfiles(RwLock<Vec<ConnectionProfile>>);

impl ConnectionProfileRepository for MemoryProfiles {
    fn list(&self) -> DomainResult<Vec<ConnectionProfile>> {
        Ok(self.0.read().map_err(|e| DomainError::Repository(e.to_string()))?.clone())
    }
    fn get(&self, alias: &str) -> DomainResult<Option<ConnectionProfile>> {
        Ok(self.list()?.into_iter().find(|p| p.alias == alias))
    }
    fn save(&self, _: ConnectionProfile) -> DomainResult<()> {
        Err(DomainError::Repository("perfis somente leitura durante a execução".into()))
    }
    fn delete(&self, _: &str) -> DomainResult<()> {
        Err(DomainError::Repository("perfis somente leitura durante a execução".into()))
    }
}

pub struct ReportExecutor {
    gateway: Arc<ConnectorRegistry>,
    fonts: Arc<FontLibrary>,
    /// Famílias disponíveis (minúsculas), para avisar sobre fontes ausentes.
    font_families: std::collections::HashSet<String>,
    barcodes: Arc<dyn BarcodeEncoder>,
    documents: DocumentService,
    permits: Arc<Semaphore>,
    timeout: Duration,
    resources: policy::ResourcePolicy,
    image_client: reqwest::Client,
}

pub struct ExecutorOptions {
    pub max_concurrent: usize,
    pub timeout: Duration,
    pub extensions_dirs: Vec<std::path::PathBuf>,
    pub system_fonts: bool,
    /// Pastas só de fontes (`NOVA_FONTS_DIRS`), carregadas antes das fontes de extensões.
    pub fonts_dirs: Vec<std::path::PathBuf>,
    pub resources: policy::ResourcePolicy,
}

impl ReportExecutor {
    /// Carrega fontes e extensões uma vez (caro) e compartilha entre execuções.
    pub fn new(opts: ExecutorOptions) -> Self {
        let ext = EnvironmentOptions { explicit_dirs: opts.extensions_dirs, project_dir: None, include_user: false };
        let env = nova_extensions::load_environment(&ext, env!("CARGO_PKG_VERSION"));
        // Precedência: embutidas → NOVA_FONTS_DIRS → extensões → sistema (a primeira ocorrência vence).
        let mut extra = folder_fonts(&opts.fonts_dirs);
        extra.extend(env.fonts.into_iter().map(|f| ExtraFont { origin: f.origin, name: f.name, data: f.data }));
        let fonts = Arc::new(FontLibrary::load_with(opts.system_fonts, extra));
        for w in env.warnings.iter().chain(fonts.warnings()) {
            tracing::warn!("engine: {w}");
        }
        let font_families = fonts.families().iter().map(|f| f.to_lowercase()).collect();
        let from_dirs: Vec<&str> =
            fonts.catalog().iter().filter(|e| e.origin == FONTS_DIR_ORIGIN).map(|e| e.family.as_str()).collect();
        tracing::info!(
            familias = fonts.families().len(), sistema = opts.system_fonts, pastas = ?from_dirs, "fontes carregadas"
        );
        let barcodes: Arc<dyn BarcodeEncoder> = Arc::new(env.registry);
        let documents = DocumentService::new(Arc::new(FsReportRepository)).with_barcodes(barcodes.clone());
        Self {
            gateway: Arc::new(ConnectorRegistry::with_builtin_drivers()),
            fonts,
            font_families,
            barcodes,
            documents,
            permits: Arc::new(Semaphore::new(opts.max_concurrent)),
            timeout: opts.timeout,
            image_client: resources::image_client(&opts.resources),
            resources: opts.resources,
        }
    }

    /// Lê e valida um `.nrep` (regras do domínio + expressões + política do servidor).
    /// Erros bloqueiam a publicação; avisos são devolvidos ao cliente.
    pub fn parse(&self, content: &str) -> Result<(ReportDefinition, Vec<Value>), AppError> {
        let mut def = ReportDefinition::from_json(content).map_err(|e| {
            AppError::InvalidReport(vec![json!({ "severity": "error", "path": "", "message": e.to_string() })])
        })?;
        policy::require_managed_sources(&mut def);
        let mut issues: Vec<Value> = self
            .documents
            .validate(&def)
            .into_iter()
            .map(|i| {
                json!({
                    "severity": if i.severity == Severity::Error { "error" } else { "warning" },
                    "path": i.path,
                    "message": i.message,
                })
            })
            .collect();
        issues.extend(policy::check(&def, &self.resources));
        if issues.iter().any(|i| i["severity"] == "error") {
            return Err(AppError::InvalidReport(issues));
        }
        Ok((def, issues))
    }

    /// Resolve arquivos e baixa imagens permitidos pela política (ver `resources`). Devolve também os
    /// avisos das imagens substituídas por marcador (imagem indisponível não derruba a execução).
    pub async fn materialize(&self, def: ReportDefinition) -> Result<(ReportDefinition, Vec<String>), AppError> {
        resources::materialize(def, &self.resources, &self.image_client).await
    }

    /// Fontes usadas pelo relatório que não existem no servidor (o texto sairia na fonte padrão).
    pub fn missing_fonts(&self, def: &ReportDefinition) -> Vec<String> {
        missing_fonts(def, &self.font_families)
    }

    /// Avisos (formato dos de `parse`) de fontes ausentes; não bloqueiam.
    pub fn font_warnings(&self, def: &ReportDefinition) -> Vec<Value> {
        self.missing_fonts(def)
            .into_iter()
            .map(|f| json!({ "severity": "warning", "path": "fonts", "message": font_message(&f), "code": "font_unavailable" }))
            .collect()
    }

    /// Avisos (formato dos de `parse`) de imagens que não serão resolvidas no servidor; não bloqueiam.
    pub async fn image_warnings(&self, def: &ReportDefinition) -> Vec<Value> {
        resources::image_warnings(def, &self.resources, &self.image_client)
            .await
            .into_iter()
            .map(|m| json!({ "severity": "warning", "path": "images", "message": m, "code": "image_unavailable" }))
            .collect()
    }

    /// Espera curta por vaga: sob carga, 503 é melhor que fila ilimitada.
    async fn acquire(&self) -> Result<OwnedSemaphorePermit, AppError> {
        tokio::time::timeout(Duration::from_secs(30), self.permits.clone().acquire_owned())
            .await
            .map_err(|_| AppError::Busy)?
            .map_err(AppError::internal)
    }

    /// Resolvedor de conexões EM MEMÓRIA só com as fontes desta execução (perfis + segredos decifrados).
    fn resolver(&self, sources: Vec<ResolvedSource>) -> Result<ConnectionResolver, AppError> {
        let vault = Arc::new(MemoryVault::default());
        let mut profiles = Vec::with_capacity(sources.len());
        for s in sources {
            if let Some(secret) = &s.secret {
                vault.store(&s.profile.alias, secret).map_err(AppError::internal)?;
            }
            profiles.push(s.profile);
        }
        Ok(ConnectionResolver::new(Arc::new(MemoryProfiles(RwLock::new(profiles))), vault))
    }

    /// Serviço novo por execução: o cache de dados interno do RenderService não vaza entre usuários.
    fn render_service(&self, resolver: ConnectionResolver) -> RenderService {
        RenderService::new(self.gateway.clone(), resolver, ReportCompiler::new(self.fonts.clone()))
            .with_barcodes(self.barcodes.clone())
    }

    /// Roda `job` numa thread de bloqueio (CPU-bound), segurando a vaga do semáforo até terminar,
    /// com o timeout do executor. `map_err` traduz erros do engine para a API.
    async fn run_guarded<T, Fut>(
        &self,
        permit: OwnedSemaphorePermit,
        job: Fut,
        map_err: fn(nova_application::AppError) -> AppError,
    ) -> Result<T, AppError>
    where
        T: Send + 'static,
        Fut: std::future::Future<Output = nova_application::AppResult<T>> + Send + 'static,
    {
        let handle = tokio::runtime::Handle::current();
        let task = tokio::task::spawn_blocking(move || {
            let _permit = permit; // liberado só quando o trabalho realmente termina
            handle.block_on(job)
        });
        match tokio::time::timeout(self.timeout, task).await {
            Err(_) => Err(AppError::Timeout),
            Ok(Err(join)) => Err(AppError::internal(format!("tarefa de renderização falhou: {join}"))),
            Ok(Ok(Err(e))) => Err(map_err(e)),
            Ok(Ok(Ok(v))) => Ok(v),
        }
    }

    pub async fn render(
        &self,
        def: ReportDefinition,
        sources: Vec<ResolvedSource>,
        params: HashMap<String, Value>,
        format: OutputFormat,
    ) -> Result<Vec<u8>, AppError> {
        let permit = self.acquire().await?;
        let service = self.render_service(self.resolver(sources)?);
        let job = async move { service.export(&def, &params, None, format.engine()).await };
        self.run_guarded(permit, job, |e| AppError::Render(e.user_message())).await
    }

    /// Pré-visualização em SVG (mesmo pipeline do PreviewPane do designer; sempre dados atualizados).
    pub async fn preview(
        &self,
        def: ReportDefinition,
        sources: Vec<ResolvedSource>,
        params: HashMap<String, Value>,
    ) -> Result<PreviewResult, AppError> {
        let permit = self.acquire().await?;
        let service = self.render_service(self.resolver(sources)?);
        let job = async move { service.preview(&def, &params, None, true).await };
        self.run_guarded(permit, job, |e| AppError::Render(e.user_message())).await
    }

    /// Testa uma conexão (fonte salva ou valores de formulário) sob o semáforo e o timeout do executor
    /// (no máximo [`CONNECTION_TEST_MAX`]). Falha de conexão NÃO é erro: vira `ok = false` com a
    /// mensagem do engine. Providers de arquivo exigem caminho completo de um arquivo existente;
    /// caso contrário devolve `ok = false`. Só `Busy`/erro interno saem como `Err`.
    pub async fn test_connection(
        &self,
        mut profile: ConnectionProfile,
        secret: Option<String>,
    ) -> Result<ConnectionTestOutcome, AppError> {
        let permit = self.acquire().await?;
        let started = std::time::Instant::now();
        let elapsed = || started.elapsed().as_millis() as u64;
        let limit = self.timeout.min(CONNECTION_TEST_MAX);

        if let Err(message) = self.apply_file_policy(&mut profile, limit).await {
            return Ok(ConnectionTestOutcome { ok: false, elapsed_ms: elapsed(), message, detail: None });
        }
        let config = ConnectionConfig::new(profile, secret);
        let gateway = self.gateway.clone();
        // `spawn` + permit dentro da tarefa: se o timeout vencer, a vaga só é liberada quando o
        // driver realmente terminar (sem acumular testes pendurados além do limite de concorrência).
        let task = tokio::spawn(async move {
            let _permit = permit;
            gateway.test_connection(&config).await
        });
        let outcome = match tokio::time::timeout(limit, task).await {
            Err(_) => ConnectionTestOutcome {
                ok: false,
                elapsed_ms: elapsed(),
                message: format!("Tempo limite excedido ({} s)", limit.as_secs()),
                detail: None,
            },
            Ok(Err(join)) => return Err(AppError::internal(format!("teste de conexão falhou: {join}"))),
            Ok(Ok(Ok(ms))) => ConnectionTestOutcome {
                ok: true,
                elapsed_ms: elapsed(),
                message: "Conexão bem-sucedida".into(),
                detail: Some(ms),
            },
            Ok(Ok(Err(e))) => {
                ConnectionTestOutcome { ok: false, elapsed_ms: elapsed(), message: e.user_message(), detail: None }
            }
        };
        Ok(outcome)
    }

    /// Fontes de arquivo: `path` completo de um arquivo existente (qualquer pasta local ou de rede).
    /// `database`/`connectionString` são zerados para que o driver SQLite não os use como caminho
    /// alternativo.
    pub async fn apply_file_policy(&self, profile: &mut ConnectionProfile, limit: Duration) -> Result<(), String> {
        let Some(raw) = file_target_to_resolve(&self.resources, profile)? else { return Ok(()) };
        let resolved = tokio::time::timeout(limit, resources::resolve_managed_file(&raw))
            .await
            .map_err(|_| "tempo limite ao resolver o caminho do arquivo".to_string())??;
        profile.path = Some(resolved.to_string_lossy().into_owned());
        profile.database = None;
        profile.connection_string = None;
        Ok(())
    }

    /// Opções de um parâmetro com `availableValues` (consulta SQL na fonte; usa o semáforo de execução).
    pub async fn parameter_values(
        &self,
        def: ReportDefinition,
        sources: Vec<ResolvedSource>,
        name: String,
        params: HashMap<String, Value>,
        limit: usize,
    ) -> Result<ParameterValues, AppError> {
        let permit = self.acquire().await?;
        let service = ConnectionService::new(self.gateway.clone(), self.resolver(sources)?);
        let job = async move { service.parameter_values(&def, &name, &params, None, limit).await };
        self.run_guarded(permit, job, |e| match e {
            nova_application::AppError::Invalid(m) => AppError::BadRequest(m),
            other => AppError::Render(other.user_message()),
        })
        .await
    }
}

/// Converte parâmetros JSON recebidos (objeto) no formato aceito pela engine.
pub fn params_from_json(v: &Value) -> Result<HashMap<String, Value>, AppError> {
    match v {
        Value::Null => Ok(HashMap::new()),
        Value::Object(m) => Ok(m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()),
        _ => Err(AppError::BadRequest("parameters deve ser um objeto JSON".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typst_only_on_demand() {
        assert_eq!(OutputFormat::parse_on_demand("typst"), Some(OutputFormat::Typst));
        assert_eq!(OutputFormat::parse_on_demand("TYP"), Some(OutputFormat::Typst));
        assert_eq!(OutputFormat::parse_on_demand("pdf"), Some(OutputFormat::Pdf));
        assert_eq!(OutputFormat::parse("typst"), None, "assinaturas não aceitam typst");
        assert_eq!(OutputFormat::parse("typ"), None);
        assert_eq!(OutputFormat::parse_on_demand("docx"), None);
        assert_eq!(OutputFormat::Typst.extension(), "typ");
        assert_eq!(OutputFormat::Typst.mime(), "text/plain; charset=utf-8");
        assert_eq!(OutputFormat::Pdf.extension(), "pdf");
    }

    fn file_profile(provider: &str, path: Option<&str>) -> ConnectionProfile {
        serde_json::from_value(json!({ "alias": "x", "provider": provider, "path": path })).unwrap()
    }

    #[test]
    fn managed_file_sources_accept_any_full_path_without_config() {
        // sem NOVA_LOCAL_RESOURCE_ROOTS: qualquer caminho completo é aceito
        let none = policy::ResourcePolicy::default();
        let abs = if cfg!(windows) { r"C:\relatorios\vendas.db" } else { "/Users/x/reports/datasources/vendas.db" };
        assert_eq!(file_target_to_resolve(&none, &file_profile("sqlite", Some(abs))), Ok(Some(abs.into())));
        if cfg!(windows) {
            let unc = r"\\srv\share\vendas.db";
            assert_eq!(file_target_to_resolve(&none, &file_profile("csv", Some(unc))), Ok(Some(unc.into())));
        }
        // bancos de rede não passam pela validação de arquivo
        assert_eq!(file_target_to_resolve(&none, &file_profile("postgres", None)), Ok(None));
        // sem path, relativo e URI são recusados
        assert!(file_target_to_resolve(&none, &file_profile("csv", None)).is_err());
        assert!(file_target_to_resolve(&none, &file_profile("csv", Some("  "))).is_err());
        assert!(file_target_to_resolve(&none, &file_profile("sqlite", Some("dados/a.db"))).is_err());
        assert!(file_target_to_resolve(&none, &file_profile("sqlite", Some("file:/x.db?mode=rw"))).is_err());
        // política desligada = comportamento do desktop
        let open = policy::ResourcePolicy { allow_unmanaged: true, ..Default::default() };
        assert_eq!(file_target_to_resolve(&open, &file_profile("sqlite", Some("a.db"))), Ok(None));
    }

    #[tokio::test]
    async fn managed_file_is_resolved_outside_any_root() {
        let dir = std::env::temp_dir().join(format!("nova-managed-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("vendas.db");
        std::fs::write(&file, b"x").unwrap();
        let ok = resources::resolve_managed_file(&file.to_string_lossy()).await;
        let missing = resources::resolve_managed_file(&dir.join("nao.db").to_string_lossy()).await;
        let is_dir = resources::resolve_managed_file(&dir.to_string_lossy()).await;
        let _ = std::fs::remove_dir_all(&dir);
        assert!(ok.is_ok(), "{ok:?}");
        assert!(missing.is_err());
        assert!(is_dir.is_err());
    }

    #[test]
    fn missing_fonts_are_listed_once_case_insensitive() {
        let def = ReportDefinition::from_json(
            &json!({
                "$schema": "https://novareport.dev/schema/nrep-1.json",
                "schemaVersion": "1.0",
                "meta": { "title": "t" },
                "dataSources": [],
                "bands": [{ "id": "b", "type": "detail", "height": 10, "elements": [
                    { "id": "a", "type": "label", "text": "x", "x": 0, "y": 0, "width": 10, "height": 5, "style": { "fontFamily": "Arial" } },
                    { "id": "c", "type": "label", "text": "x", "x": 0, "y": 0, "width": 10, "height": 5, "style": { "fontFamily": "Impact" } },
                    { "id": "d", "type": "label", "text": "x", "x": 0, "y": 0, "width": 10, "height": 5, "style": { "fontFamily": "arial" } }
                ] }]
            })
            .to_string(),
        )
        .expect("nrep de teste");
        let only_arial: std::collections::HashSet<String> = ["arial".to_string()].into();
        assert_eq!(missing_fonts(&def, &only_arial), vec!["Impact".to_string()]);
        assert_eq!(missing_fonts(&def, &std::collections::HashSet::new()), vec!["Arial".to_string(), "Impact".to_string()]);
        assert!(font_message("Impact").contains("Impact"));
    }

    fn executor_with_fonts(dir: &std::path::Path) -> ReportExecutor {
        ReportExecutor::new(ExecutorOptions {
            max_concurrent: 1,
            timeout: Duration::from_secs(5),
            extensions_dirs: Vec::new(),
            system_fonts: false,
            fonts_dirs: vec![dir.to_path_buf()],
            resources: Default::default(),
        })
    }

    #[test]
    fn fonts_dirs_load_loose_font_files_and_ignore_invalid_ones() {
        let src = std::path::Path::new("/System/Library/Fonts/Supplemental/Impact.ttf");
        if !src.is_file() {
            eprintln!("Impact.ttf ausente neste sistema: teste pulado");
            return;
        }
        let dir = std::env::temp_dir().join(format!("nova-fonts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("marca")).unwrap();
        std::fs::copy(src, dir.join("marca/Impact.ttf")).unwrap();
        std::fs::write(dir.join("quebrada.ttf"), b"nao e fonte").unwrap();
        let ex = executor_with_fonts(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(ex.font_families.contains("impact"), "{:?}", ex.font_families);
        assert!(!ex.font_families.contains("arial"), "fontes do sistema desligadas");
        assert!(ex.fonts.catalog().iter().any(|e| e.family == "Impact" && e.origin == FONTS_DIR_ORIGIN));
    }

    #[test]
    fn missing_fonts_dir_is_harmless() {
        let ex = executor_with_fonts(std::path::Path::new("/nao/existe/fontes"));
        assert!(ex.font_families.contains("libertinus serif"), "embutidas continuam");
    }

    #[test]
    fn values_limit_clamp() {
        assert_eq!(clamp_values_limit(None), 1000);
        assert_eq!(clamp_values_limit(Some(50)), 50);
        assert_eq!(clamp_values_limit(Some(5000)), 1000);
        assert_eq!(clamp_values_limit(Some(0)), 1);
        assert_eq!(clamp_values_limit(Some(-3)), 1);
    }
}
