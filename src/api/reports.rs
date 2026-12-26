use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::Response;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::report_sources::{self, Decisions};
use super::{normalize_folder, require_name};
use crate::auth::{AuthUser, perm};
use crate::engine::OutputFormat;
use crate::error::{AppError, AppResult};
use crate::execution::{ExecutionRequest, PageOverride, PreviewRequest, execute, parameter_values, preview};
use crate::state::AppState;
use crate::storage::reports::ReportFilter;

#[derive(Deserialize)]
pub struct ListQuery {
    folder: Option<String>,
    #[serde(default)]
    recursive: bool,
    q: Option<String>,
    #[serde(default = "default_limit")]
    limit: i64,
    #[serde(default)]
    offset: i64,
}

fn default_limit() -> i64 {
    50
}

pub async fn list(State(state): State<AppState>, user: AuthUser, Query(q): Query<ListQuery>) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_READ)?;
    let folder = q.folder.as_deref().map(normalize_folder).transpose()?;
    let items = state
        .reports
        .list(ReportFilter {
            folder: folder.as_deref(),
            recursive: q.recursive,
            query: q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()),
            limit: q.limit.clamp(1, 500),
            offset: q.offset.max(0),
        })
        .await?;
    Ok(Json(json!(items)))
}

#[derive(Deserialize)]
pub struct CatalogQuery {
    #[serde(default)]
    folder: String,
}

/// Navegação estilo "Report Manager": subpastas + relatórios da pasta.
pub async fn catalog(
    State(state): State<AppState>,
    user: AuthUser,
    Query(q): Query<CatalogQuery>,
) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_READ)?;
    let folder = normalize_folder(&q.folder)?;
    let folders = state.reports.child_folders(&folder).await?;
    let reports = state
        .reports
        .list(ReportFilter { folder: Some(&folder), recursive: false, query: None, limit: 500, offset: 0 })
        .await?;
    Ok(Json(json!({ "folder": folder, "folders": folders, "reports": reports })))
}

pub async fn get(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_READ)?;
    let r = state.reports.get(id).await?.ok_or(AppError::NotFound("relatório"))?;
    Ok(Json(json!({
        "id": r.id, "name": r.name, "folder": r.folder, "description": r.description,
        "version": r.version, "created_at": r.created_at, "updated_at": r.updated_at,
    })))
}

/// Download do `.nrep` publicado (para abrir no designer desktop).
pub async fn content(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Response> {
    user.require(perm::REPORTS_READ)?;
    let r = state.reports.get(id).await?.ok_or(AppError::NotFound("relatório"))?;
    Ok(nrep_response(&r.name, r.content))
}

pub async fn version_content(
    State(state): State<AppState>,
    user: AuthUser,
    Path((id, version)): Path<(Uuid, i32)>,
) -> AppResult<Response> {
    user.require(perm::REPORTS_READ)?;
    let r = state.reports.get(id).await?.ok_or(AppError::NotFound("relatório"))?;
    let c = state.reports.version_content(id, version).await?.ok_or(AppError::NotFound("versão"))?;
    Ok(nrep_response(&format!("{}_v{version}", r.name), c))
}

fn nrep_response(name: &str, content: String) -> Response {
    Response::builder()
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .header(header::CONTENT_DISPOSITION, attachment(&format!("{name}.nrep")))
        .body(Body::from(content))
        .expect("resposta válida")
}

pub async fn versions(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_READ)?;
    state.reports.get(id).await?.ok_or(AppError::NotFound("relatório"))?;
    Ok(Json(json!(state.reports.versions(id).await?)))
}

/// Parâmetros declarados no `.nrep` (para a UI montar o formulário de execução).
pub async fn parameters(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_READ)?;
    let r = state.reports.get(id).await?.ok_or(AppError::NotFound("relatório"))?;
    let def = nova_domain::report::ReportDefinition::from_json(&r.content).map_err(AppError::internal)?;
    Ok(Json(serde_json::to_value(&def.parameters).map_err(AppError::internal)?))
}

#[derive(Deserialize)]
pub struct CreateReport {
    name: String,
    #[serde(default)]
    folder: String,
    #[serde(default)]
    description: String,
    /// `.nrep` como objeto JSON ou como string.
    content: Value,
    /// Decisão por fonte `connectionRef` já cadastrada que difere do `.nrep`: `overwrite` ou `keep`.
    #[serde(default)]
    data_sources: Decisions,
}

#[derive(Deserialize)]
pub struct AnalyzeReport {
    content: Value,
}

/// Pré-publicação: valida o `.nrep` e compara as fontes `connectionRef` com o cadastro, sem gravar nada.
/// A UI usa o resultado para perguntar o que fazer com fontes existentes que diferem.
pub async fn analyze(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<AnalyzeReport>,
) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_WRITE)?;
    let content = content_text(req.content)?;
    let (def, mut warnings) = state.executor.parse(&content)?;
    warnings.extend(state.executor.image_warnings(&def).await);
    warnings.extend(state.executor.font_warnings(&def));
    let plans = report_sources::plan(&state, &def).await?;
    Ok(Json(json!({
        "warnings": warnings,
        "data_sources": plans,
        "can_manage_data_sources": user.has(perm::DATASOURCES_WRITE),
    })))
}

fn content_text(v: Value) -> AppResult<String> {
    match v {
        Value::String(s) => Ok(s),
        obj @ Value::Object(_) => serde_json::to_string_pretty(&obj).map_err(AppError::internal),
        _ => Err(AppError::BadRequest("content deve ser o .nrep (objeto JSON ou string)".into())),
    }
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateReport>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require(perm::REPORTS_WRITE)?;
    let name = require_name(&req.name, "name")?;
    let folder = normalize_folder(&req.folder)?;
    let content = content_text(req.content)?;
    let (def, mut warnings) = state.executor.parse(&content)?;
    warnings.extend(state.executor.image_warnings(&def).await);
    warnings.extend(state.executor.font_warnings(&def));
    // Decide tudo antes de gravar: conflito sem decisão devolve 409 sem efeito colateral.
    let (actions, w) = report_sources::resolve(report_sources::plan(&state, &def).await?, &req.data_sources, &user)?;
    warnings.extend(w);
    let r = state.reports.create(&name, &folder, req.description.trim(), &content, user.id).await?;
    tracing::info!(actor = %user.id, report = %r.id, "relatório publicado");
    let (sources, w) = report_sources::apply(&state, actions, &user, &r.name).await;
    warnings.extend(w);
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": r.id, "name": r.name, "folder": r.folder, "version": r.version, "warnings": warnings, "data_sources": sources })),
    ))
}

#[derive(Deserialize)]
pub struct UpdateReport {
    name: Option<String>,
    folder: Option<String>,
    description: Option<String>,
    content: Option<Value>,
    /// Versão que o cliente editou (concorrência otimista).
    expected_version: Option<i32>,
    /// Como em `CreateReport::data_sources` (só usado quando `content` é enviado).
    #[serde(default)]
    data_sources: Decisions,
}

pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateReport>,
) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_WRITE)?;
    let name = req.name.as_deref().map(|n| require_name(n, "name")).transpose()?;
    let folder = req.folder.as_deref().map(normalize_folder).transpose()?;
    let content = req.content.map(content_text).transpose()?;
    let (mut warnings, actions) = match &content {
        Some(c) => {
            let (def, mut w) = state.executor.parse(c)?;
            w.extend(state.executor.image_warnings(&def).await);
            w.extend(state.executor.font_warnings(&def));
            let (actions, w2) = report_sources::resolve(report_sources::plan(&state, &def).await?, &req.data_sources, &user)?;
            w.extend(w2);
            (w, actions)
        }
        None => (Vec::new(), Vec::new()),
    };
    let updated = state
        .reports
        .update(
            id,
            name.as_deref(),
            folder.as_deref(),
            req.description.as_deref().map(str::trim),
            content.as_deref(),
            req.expected_version,
            user.id,
        )
        .await?;
    let Some(r) = updated else {
        return match (state.reports.get(id).await?, req.expected_version) {
            (Some(cur), Some(_)) => Err(AppError::Conflict(format!(
                "relatório foi alterado por outro usuário (versão atual {})",
                cur.version
            ))),
            _ => Err(AppError::NotFound("relatório")),
        };
    };
    tracing::info!(actor = %user.id, report = %r.id, version = r.version, "relatório atualizado");
    let (sources, w) = report_sources::apply(&state, actions, &user, &r.name).await;
    warnings.extend(w);
    Ok(Json(json!({
        "id": r.id, "name": r.name, "folder": r.folder, "version": r.version,
        "warnings": warnings, "data_sources": sources,
    })))
}

pub async fn delete(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    user.require(perm::REPORTS_WRITE)?;
    if !state.reports.delete(id).await? {
        return Err(AppError::NotFound("relatório"));
    }
    tracing::info!(actor = %user.id, report = %id, "relatório excluído");
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct RenderRequest {
    #[serde(default = "default_format")]
    format: String,
    #[serde(default)]
    parameters: Value,
    /// `{ "paperSize"?: "A3"|"A4"|"A5"|"Letter"|"Legal", "orientation"?: "portrait"|"landscape" }`.
    #[serde(default)]
    page: Option<Value>,
}

/// Valida `page` do render: campos desconhecidos, valores inválidos e `Custom` → 400.
fn page_override(raw: Option<Value>) -> AppResult<PageOverride> {
    let Some(v) = raw.filter(|v| !v.is_null()) else { return Ok(PageOverride::default()) };
    let page: PageOverride = serde_json::from_value(v).map_err(|e| {
        AppError::BadRequest(format!(
            "page inválido ({e}); use paperSize A3, A4, A5, Letter ou Legal e orientation portrait ou landscape"
        ))
    })?;
    if page.paper_size == Some(nova_domain::report::PaperSize::Custom) {
        return Err(AppError::BadRequest("page.paperSize Custom não pode ser usado na execução".into()));
    }
    Ok(page)
}

fn default_format() -> String {
    "pdf".into()
}

pub async fn render(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(req): Json<RenderRequest>,
) -> AppResult<Response> {
    user.require(perm::REPORTS_EXECUTE)?;
    let format = OutputFormat::parse_on_demand(&req.format)
        .ok_or_else(|| AppError::BadRequest("format deve ser pdf, xlsx, csv ou typst".into()))?;
    let out = execute(
        &state,
        ExecutionRequest {
            report_id: id,
            user_id: user.id,
            subscription_id: None,
            format,
            parameters: req.parameters,
            page: page_override(req.page)?,
        },
    )
    .await?;
    let file = crate::scheduler::delivery::file_name(&out.report_name, format, chrono::Utc::now());
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, format.mime())
        .header(header::CONTENT_DISPOSITION, attachment(&file))
        .header("X-Execution-Id", out.execution_id.to_string())
        .body(Body::from(out.bytes))
        .expect("resposta válida"))
}

#[derive(Deserialize)]
pub struct PreviewBody {
    #[serde(default)]
    parameters: Value,
}

/// Pré-visualização em SVG (páginas) para o visualizador do portal.
pub async fn preview_report(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(req): Json<PreviewBody>,
) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_EXECUTE)?;
    let out = preview(&state, PreviewRequest { report_id: id, user_id: user.id, parameters: req.parameters }).await?;
    let mut body = serde_json::to_value(&out.result).map_err(AppError::internal)?;
    body["executionId"] = json!(out.execution_id);
    Ok(Json(body))
}

#[derive(Deserialize)]
pub struct ParameterValuesBody {
    #[serde(default)]
    parameters: Value,
    limit: Option<i64>,
}

/// Opções de um parâmetro com lista de valores (filtros em cascata).
pub async fn parameter_values_list(
    State(state): State<AppState>,
    user: AuthUser,
    Path((id, name)): Path<(Uuid, String)>,
    Json(req): Json<ParameterValuesBody>,
) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_EXECUTE)?;
    let values = parameter_values(&state, id, &name, &req.parameters, req.limit).await?;
    Ok(Json(serde_json::to_value(values).map_err(AppError::internal)?))
}

/// `Content-Disposition` com fallback ASCII + `filename*` UTF-8 (RFC 6266/5987).
fn attachment(name: &str) -> String {
    let ascii: String = name.chars().map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' { c } else { '_' }).collect();
    let encoded: String = name
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_domain::report::{Orientation, PaperSize};

    #[test]
    fn page_override_validation() {
        assert_eq!(page_override(None).unwrap(), PageOverride::default());
        assert_eq!(page_override(Some(Value::Null)).unwrap(), PageOverride::default());
        let p = page_override(Some(json!({ "paperSize": "Letter", "orientation": "landscape" }))).unwrap();
        assert_eq!((p.paper_size, p.orientation), (Some(PaperSize::Letter), Some(Orientation::Landscape)));
        assert_eq!(page_override(Some(json!({ "orientation": "portrait" }))).unwrap().paper_size, None);
        for bad in [json!({ "paperSize": "Tabloid" }), json!({ "orientation": "portait" }), json!({ "paperSize": "Custom" }),
                    json!({ "margins": 1 }), json!("A4")] {
            assert!(matches!(page_override(Some(bad.clone())), Err(AppError::BadRequest(_))), "{bad}");
        }
    }
}
