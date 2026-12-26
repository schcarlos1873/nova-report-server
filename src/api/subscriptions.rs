use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::{AuthUser, perm};
use crate::engine::OutputFormat;
use crate::error::{AppError, AppResult};
use crate::scheduler::{delivery, schedule};
use crate::state::AppState;
use crate::storage::Page;
use crate::storage::models::Subscription;
use crate::storage::subscriptions::SubscriptionInput;

#[derive(Deserialize)]
pub struct SubscriptionBody {
    report_id: Uuid,
    #[serde(default)]
    description: String,
    /// Cron Unix de 5 campos (ex.: `0 8 * * 1-5`).
    cron_expression: String,
    #[serde(default = "default_tz")]
    timezone: String,
    #[serde(default = "default_format")]
    format: String,
    #[serde(default)]
    parameters: Value,
    delivery_kind: String,
    #[serde(default)]
    delivery_config: Value,
    #[serde(default = "yes")]
    enabled: bool,
}

fn default_tz() -> String {
    "America/Sao_Paulo".into()
}
fn default_format() -> String {
    "pdf".into()
}
fn yes() -> bool {
    true
}

async fn validate(state: &AppState, b: SubscriptionBody) -> AppResult<SubscriptionInput> {
    let format = OutputFormat::parse(&b.format).ok_or_else(|| AppError::BadRequest("format: pdf, xlsx ou csv".into()))?;
    let next = schedule::next_after(&b.cron_expression, &b.timezone, chrono::Utc::now()).map_err(AppError::BadRequest)?;
    if next.is_none() {
        return Err(AppError::BadRequest("a expressão cron não tem ocorrências futuras".into()));
    }
    delivery::validate(&b.delivery_kind, &b.delivery_config, &state.config).map_err(AppError::BadRequest)?;
    if !matches!(b.parameters, Value::Object(_) | Value::Null) {
        return Err(AppError::BadRequest("parameters deve ser um objeto JSON".into()));
    }
    state.reports.get(b.report_id).await?.ok_or(AppError::NotFound("relatório"))?;
    Ok(SubscriptionInput {
        report_id: b.report_id,
        description: b.description.trim().to_string(),
        cron_expression: b.cron_expression.split_whitespace().collect::<Vec<_>>().join(" "),
        timezone: b.timezone,
        format: format.as_str().to_string(),
        parameters: if b.parameters.is_null() { json!({}) } else { b.parameters },
        delivery_kind: b.delivery_kind,
        delivery_config: b.delivery_config,
        enabled: b.enabled,
        next_run_at: next,
    })
}

/// Dono gerencia as próprias; `subscriptions.admin` gerencia todas.
async fn load_authorized(state: &AppState, user: &AuthUser, id: Uuid) -> AppResult<Subscription> {
    user.require(perm::SUBSCRIPTIONS_OWN)?;
    let s = state.subscriptions.get(id).await?.ok_or(AppError::NotFound("assinatura"))?;
    if s.owner_id != user.id && !user.has(perm::SUBSCRIPTIONS_ADMIN) {
        return Err(AppError::NotFound("assinatura")); // não revela existência
    }
    Ok(s)
}

pub async fn list(State(state): State<AppState>, user: AuthUser, Query(page): Query<Page>) -> AppResult<Json<Value>> {
    user.require(perm::SUBSCRIPTIONS_OWN)?;
    let (limit, offset) = page.sanitized();
    let owner = (!user.has(perm::SUBSCRIPTIONS_ADMIN)).then_some(user.id);
    Ok(Json(json!(state.subscriptions.list(owner, limit, offset).await?)))
}

pub async fn get(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    Ok(Json(json!(load_authorized(&state, &user, id).await?)))
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Json(body): Json<SubscriptionBody>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require(perm::SUBSCRIPTIONS_OWN)?;
    user.require(perm::REPORTS_EXECUTE)?;
    let input = validate(&state, body).await?;
    let s = state.subscriptions.create(user.id, input).await?;
    tracing::info!(actor = %user.id, subscription = %s.id, "assinatura criada");
    Ok((StatusCode::CREATED, Json(json!(s))))
}

pub async fn replace(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<SubscriptionBody>,
) -> AppResult<Json<Value>> {
    let current = load_authorized(&state, &user, id).await?;
    if body.report_id != current.report_id {
        return Err(AppError::BadRequest("report_id não pode ser alterado; crie outra assinatura".into()));
    }
    let input = validate(&state, body).await?;
    let s = state.subscriptions.replace(id, input).await?.ok_or(AppError::NotFound("assinatura"))?;
    tracing::info!(actor = %user.id, subscription = %id, "assinatura atualizada");
    Ok(Json(json!(s)))
}

pub async fn delete(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    load_authorized(&state, &user, id).await?;
    state.subscriptions.delete(id).await?;
    tracing::info!(actor = %user.id, subscription = %id, "assinatura excluída");
    Ok(StatusCode::NO_CONTENT)
}
