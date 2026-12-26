use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::{AuthUser, password};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[derive(Deserialize)]
pub struct LoginRequest {
    username: String,
    password: String,
}

/// Mesma resposta para usuário inexistente, inativo ou senha errada (não revela qual).
pub async fn login(State(state): State<AppState>, Json(req): Json<LoginRequest>) -> AppResult<Json<Value>> {
    let user = state.users.find_by_username(req.username.trim()).await?;
    let Some(user) = user else {
        let pw = req.password;
        tokio::task::spawn_blocking(move || password::verify_dummy(&pw)).await.ok();
        tracing::info!(username = %req.username.trim(), "login falhou");
        return Err(AppError::Unauthorized);
    };
    let hash = user.password_hash.clone();
    let pw = req.password;
    // Argon2 é deliberadamente caro: fora do runtime assíncrono.
    let valid = tokio::task::spawn_blocking(move || password::verify(&pw, &hash)).await.map_err(AppError::internal)?;
    if !valid || !user.is_active {
        tracing::info!(user = %user.id, "login falhou");
        return Err(AppError::Unauthorized);
    }
    state.users.touch_login(user.id).await?;
    let token = state.jwt.issue(user.id).map_err(AppError::internal)?;
    tracing::info!(user = %user.id, "login");
    Ok(Json(json!({
        "access_token": token,
        "token_type": "Bearer",
        "expires_in": state.jwt.ttl().as_secs(),
    })))
}

pub async fn me(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    let u = state.users.get(user.id).await?.ok_or(AppError::Unauthorized)?;
    let roles = state.users.role_names(user.id).await?;
    let mut perms: Vec<_> = user.permissions.into_iter().collect();
    perms.sort();
    Ok(Json(json!({ "user": u, "roles": roles, "permissions": perms })))
}
