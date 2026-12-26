use axum::Json;
use axum::extract::{Query, State};
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::{AuthUser, perm};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::storage::executions::ExecutionFilter;

#[derive(Deserialize)]
pub struct ExecQuery {
    report_id: Option<Uuid>,
    user_id: Option<Uuid>,
    status: Option<String>,
    #[serde(default = "default_limit")]
    limit: i64,
    #[serde(default)]
    offset: i64,
}

fn default_limit() -> i64 {
    50
}

/// Sem `executions.read_all`, o usuário vê apenas as próprias execuções.
pub async fn list(State(state): State<AppState>, user: AuthUser, Query(q): Query<ExecQuery>) -> AppResult<Json<Value>> {
    let user_id = if user.has(perm::EXECUTIONS_READ_ALL) {
        q.user_id
    } else {
        if q.user_id.is_some_and(|u| u != user.id) {
            return Err(AppError::Forbidden);
        }
        Some(user.id)
    };
    if let Some(s) = &q.status {
        if !matches!(s.as_str(), "running" | "succeeded" | "failed") {
            return Err(AppError::BadRequest("status: running, succeeded ou failed".into()));
        }
    }
    let items = state
        .executions
        .list(ExecutionFilter {
            user_id,
            report_id: q.report_id,
            status: q.status,
            limit: q.limit.clamp(1, 500),
            offset: q.offset.max(0),
        })
        .await?;
    Ok(Json(json!(items)))
}
