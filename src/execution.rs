//! Caso de uso "executar relatório": usado pela API (sob demanda) e pelo agendador (assinaturas).
//! Centraliza carga do relatório, política, decifragem de credenciais e log de execução.

use std::time::Instant;

use uuid::Uuid;

use crate::engine::{OutputFormat, ResolvedSource, clamp_values_limit, params_from_json, policy};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::storage::models::DataSource;
use crate::storage::executions::ExecutionStart;

pub struct ExecutionRequest {
    pub report_id: Uuid,
    pub user_id: Uuid,
    pub subscription_id: Option<Uuid>,
    pub format: OutputFormat,
    pub parameters: serde_json::Value,
    /// Papel/orientação que substituem os do `.nrep` nesta execução (ex.: `nova-report-print`).
    pub page: PageOverride,
}

/// Troca de papel e/ou orientação na renderização; `None` mantém o valor do `.nrep`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageOverride {
    pub paper_size: Option<nova_domain::report::PaperSize>,
    pub orientation: Option<nova_domain::report::Orientation>,
}

impl PageOverride {
    pub fn apply(&self, def: &mut nova_domain::report::ReportDefinition) {
        if let Some(p) = self.paper_size {
            def.meta.paper_size = p;
        }
        if let Some(o) = self.orientation {
            def.meta.orientation = o;
        }
    }
}

pub struct ExecutionOutput {
    pub execution_id: Uuid,
    pub report_name: String,
    pub format: OutputFormat,
    pub bytes: Vec<u8>,
}

pub struct PreviewRequest {
    pub report_id: Uuid,
    pub user_id: Uuid,
    pub parameters: serde_json::Value,
}

pub struct PreviewOutput {
    pub execution_id: Uuid,
    pub result: nova_application::PreviewResult,
}

pub async fn execute(state: &AppState, req: ExecutionRequest) -> AppResult<ExecutionOutput> {
    let report = state.reports.get(req.report_id).await?.ok_or(AppError::NotFound("relatório"))?;
    let params = params_from_json(&req.parameters)?;
    let (execution_id, bytes) = logged(
        state,
        &report,
        req.user_id,
        req.subscription_id,
        req.format.as_str(),
        &req.parameters,
        |b: &Vec<u8>| b.len() as i64,
        async {
            let (mut def, sources, _) = prepare(state, report.id, &report.content).await?;
            req.page.apply(&mut def);
            state.executor.render(def, sources, params, req.format).await
        },
    )
    .await?;
    Ok(ExecutionOutput { execution_id, report_name: report.name, format: req.format, bytes })
}

/// Pré-visualização em SVG; registrada em `execution_logs` com `format = "svg"` e `byte_count` = soma dos SVGs.
pub async fn preview(state: &AppState, req: PreviewRequest) -> AppResult<PreviewOutput> {
    let report = state.reports.get(req.report_id).await?.ok_or(AppError::NotFound("relatório"))?;
    let params = params_from_json(&req.parameters)?;
    let (execution_id, result) = logged(
        state,
        &report,
        req.user_id,
        None,
        "svg",
        &req.parameters,
        |r: &nova_application::PreviewResult| r.pages_svg.iter().map(|p| p.len() as i64).sum(),
        async {
            let (def, sources, warnings) = prepare(state, report.id, &report.content).await?;
            let mut result = state.executor.preview(def, sources, params).await?;
            result.warnings.extend(warnings);
            Ok(result)
        },
    )
    .await?;
    Ok(PreviewOutput { execution_id, result })
}

/// Lista de valores de um parâmetro (executa SQL na fonte). Não grava `execution_logs`, só tracing
/// (sem os valores dos parâmetros, que seguem a regra `log_parameters`).
pub async fn parameter_values(
    state: &AppState,
    report_id: Uuid,
    name: &str,
    parameters: &serde_json::Value,
    limit: Option<i64>,
) -> AppResult<nova_application::ParameterValues> {
    let report = state.reports.get(report_id).await?.ok_or(AppError::NotFound("relatório"))?;
    let params = params_from_json(parameters)?;
    let limit = clamp_values_limit(limit);
    let started = Instant::now();
    let result = async {
        // Valida antes de tocar no banco: parâmetro inexistente ou sem lista é erro do cliente (400).
        let (def, _) = state.executor.parse(&report.content)?;
        let p = def
            .parameters
            .iter()
            .find(|p| p.name == name)
            .ok_or_else(|| AppError::BadRequest(format!("parâmetro '{name}' não existe")))?;
        let av = p
            .available_values
            .as_ref()
            .ok_or_else(|| AppError::BadRequest(format!("parâmetro '{name}' não tem lista de valores")))?;
        // Só a fonte da query de valores é carregada/decifrada.
        let only: Vec<String> = def
            .find_query(&av.query)
            .and_then(|(ds, _)| ds.connection_ref.clone())
            .into_iter()
            .collect();
        let (def, _) = state.executor.materialize(def).await?;
        let sources = load_sources(state, report_id, &only).await?;
        state.executor.parameter_values(def, sources, name.to_string(), params, limit).await
    }
    .await;
    tracing::info!(
        report = %report.name, parameter = name, ok = result.is_ok(),
        elapsed_ms = started.elapsed().as_millis() as i64, "valores de parâmetro"
    );
    result
}

/// Registra início/fim em `execution_logs` ao redor de `work`; `size` calcula `byte_count`.
#[allow(clippy::too_many_arguments)]
async fn logged<T>(
    state: &AppState,
    report: &crate::storage::models::Report,
    user_id: Uuid,
    subscription_id: Option<Uuid>,
    format: &str,
    parameters: &serde_json::Value,
    size: impl Fn(&T) -> i64,
    work: impl std::future::Future<Output = AppResult<T>>,
) -> AppResult<(Uuid, T)> {
    let logged_params = state.config.log_parameters.then_some(parameters);
    let execution_id = state
        .executions
        .start(ExecutionStart {
            report_id: report.id,
            report_version: report.version,
            report_name: &report.name,
            user_id: Some(user_id),
            subscription_id,
            source: if subscription_id.is_some() { "subscription" } else { "api" },
            format,
            parameters: logged_params,
        })
        .await?;

    let started = Instant::now();
    let result = work.await;
    let elapsed = started.elapsed().as_millis() as i64;

    let (ok, err, bytes) = match &result {
        Ok(v) => (true, None, Some(size(v))),
        Err(e) => (false, Some(e.to_string()), None),
    };
    if let Err(e) = state.executions.finish(execution_id, ok, err.as_deref(), bytes, elapsed).await {
        tracing::error!(%execution_id, error = %e, "falha ao registrar fim da execução");
    }
    tracing::info!(%execution_id, report = %report.name, format, ok, elapsed_ms = elapsed, "execução de relatório");
    Ok((execution_id, result?))
}

/// Revalida na execução (a política pode ter ficado mais restrita depois da publicação), materializa
/// arquivos/URLs permitidos (caminhos canônicos e `data:` URIs; imagem indisponível vira marcador + aviso) e carrega as fontes `connectionRef`.
async fn prepare(
    state: &AppState,
    report_id: Uuid,
    content: &str,
) -> AppResult<(nova_domain::report::ReportDefinition, Vec<ResolvedSource>, Vec<String>)> {
    let (def, _) = state.executor.parse(content)?;
    let (def, mut warnings) = state.executor.materialize(def).await?;
    warnings.extend(state.executor.missing_fonts(&def).iter().map(|f| crate::engine::font_message(f)));
    let names = policy::referenced_sources(&def);
    let sources = load_sources(state, report_id, &names).await?;
    Ok((def, sources, warnings))
}

/// Carrega e decifra as fontes de cada alias. Com associação (binding) do relatório, usa a fonte
/// associada e força `profile.alias = alias` (o engine resolve pelo `connectionRef`); sem ela, resolve
/// pelo NOME da fonte cadastrada.
async fn load_sources(state: &AppState, report_id: Uuid, aliases: &[String]) -> AppResult<Vec<ResolvedSource>> {
    let bindings = state.bindings.for_report(report_id).await?;
    let bound_ids: Vec<Uuid> = aliases.iter().filter_map(|a| bindings.get(a).copied()).collect();
    let unbound: Vec<String> = aliases.iter().filter(|a| !bindings.contains_key(*a)).cloned().collect();
    let by_id = if bound_ids.is_empty() { Vec::new() } else { state.data_sources.by_ids(&bound_ids).await? };
    let by_name = if unbound.is_empty() { Vec::new() } else { state.data_sources.by_names(&unbound).await? };

    let mut sources = Vec::with_capacity(aliases.len());
    for alias in aliases {
        let row = match bindings.get(alias) {
            Some(id) => by_id.iter().find(|r| r.id == *id),
            None => by_name.iter().find(|r| &r.name == alias),
        }
        .ok_or_else(|| AppError::Render(missing_source_message(alias)))?;
        let mut source = open_source(state, row, alias)?;
        // Fonte de arquivo: caminho completo de um arquivo existente (o SQLite criaria um banco vazio).
        state
            .executor
            .apply_file_policy(&mut source.profile, crate::engine::CONNECTION_TEST_MAX)
            .await
            .map_err(|e| AppError::Render(format!("fonte de dados '{alias}' ('{}'): {e}", row.name)))?;
        sources.push(source);
    }
    Ok(sources)
}

pub fn missing_source_message(alias: &str) -> String {
    format!("fonte de dados '{alias}' não cadastrada nem associada no servidor")
}

/// Decifra o segredo da fonte e fixa o alias do perfil (usado pelo engine para resolver o `connectionRef`).
pub fn open_source(state: &AppState, row: &DataSource, alias: &str) -> AppResult<ResolvedSource> {
    let mut profile: nova_domain::connection::ConnectionProfile =
        serde_json::from_value(row.profile.clone()).map_err(AppError::internal)?;
    profile.alias = alias.to_string();
    let secret = match (&row.secret_nonce, &row.secret_cipher) {
        (Some(n), Some(c)) => Some(state.secrets.open(row.id, n, c).map_err(AppError::internal)?),
        _ => None,
    };
    Ok(ResolvedSource { profile, secret })
}

/// Como um alias chega a uma fonte cadastrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ResolvedBy {
    Binding,
    Name,
}

/// Regra de precedência: a associação vence; sem ela, vale a fonte de mesmo nome.
pub fn pick<'a>(bound: Option<&'a DataSource>, named: Option<&'a DataSource>) -> Option<(&'a DataSource, ResolvedBy)> {
    bound.map(|d| (d, ResolvedBy::Binding)).or(named.map(|d| (d, ResolvedBy::Name)))
}
