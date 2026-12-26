//! Tokens de API (automação, ex.: `nova-report-print`). Só administradores (`users.admin`).
//! O valor do token aparece uma única vez, na resposta da criação.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::{AuthUser, perm, tokens};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::storage::api_tokens::NewToken;

/// Validade máxima, em dias (10 anos). Sem `expires_in_days` = não expira.
pub const MAX_DAYS: i64 = 3650;

pub async fn list(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    user.require(perm::USERS_ADMIN)?;
    Ok(Json(json!(state.api_tokens.list().await?)))
}

#[derive(Deserialize)]
pub struct CreateToken {
    name: String,
    user_id: Uuid,
    expires_in_days: Option<i64>,
}

fn validate(req: &CreateToken) -> AppResult<(String, Option<chrono::DateTime<chrono::Utc>>)> {
    let name = req.name.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(AppError::BadRequest("name inválido (1-100 caracteres)".into()));
    }
    let expires = match req.expires_in_days {
        None => None,
        Some(d) if (1..=MAX_DAYS).contains(&d) => Some(chrono::Utc::now() + chrono::Duration::days(d)),
        Some(_) => return Err(AppError::BadRequest(format!("expires_in_days deve estar entre 1 e {MAX_DAYS}"))),
    };
    Ok((name.to_string(), expires))
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateToken>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require(perm::USERS_ADMIN)?;
    let (name, expires_at) = validate(&req)?;
    let owner = state.users.get(req.user_id).await?.ok_or(AppError::BadRequest("usuário do token não existe".into()))?;
    if !owner.is_active {
        return Err(AppError::BadRequest("o usuário do token está inativo".into()));
    }
    let (token, hash, prefix) = tokens::generate();
    let created = state
        .api_tokens
        .create(NewToken { name: &name, user_id: owner.id, hash: &hash, prefix: &prefix, created_by: user.id, expires_at })
        .await?;
    tracing::info!(actor = %user.id, token = %created.id, owner = %owner.id, "token de API criado");
    let mut body = serde_json::to_value(&created).map_err(AppError::internal)?;
    body["token"] = json!(token);
    Ok((StatusCode::CREATED, Json(body)))
}

/// Revoga (204, idempotente); inexistente = 404.
pub async fn revoke(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    user.require(perm::USERS_ADMIN)?;
    if !state.api_tokens.revoke(id).await? {
        return Err(AppError::NotFound("token"));
    }
    tracing::info!(actor = %user.id, token = %id, "token de API revogado");
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(name: &str, days: Option<i64>) -> CreateToken {
        CreateToken { name: name.into(), user_id: Uuid::nil(), expires_in_days: days }
    }

    #[test]
    fn name_and_expiration_rules() {
        assert_eq!(validate(&req("  impressão expedição ", None)).unwrap(), ("impressão expedição".into(), None));
        assert!(validate(&req("", None)).is_err());
        assert!(validate(&req(&"x".repeat(101), None)).is_err());
        assert!(validate(&req("a", Some(0))).is_err());
        assert!(validate(&req("a", Some(MAX_DAYS + 1))).is_err());
        let (_, exp) = validate(&req("a", Some(30))).unwrap();
        let days = (exp.unwrap() - chrono::Utc::now()).num_days();
        assert!((29..=30).contains(&days));
    }
}
