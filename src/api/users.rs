use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::{AuthUser, password, perm};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::storage::Page;
use crate::storage::models::User;
use crate::storage::users::NewUser;

async fn with_roles(state: &AppState, u: User) -> AppResult<Value> {
    let roles = state.users.role_names(u.id).await?;
    let mut v = serde_json::to_value(u).map_err(AppError::internal)?;
    v["roles"] = json!(roles);
    Ok(v)
}

async fn hash_password(pw: String) -> AppResult<String> {
    password::validate_policy(&pw).map_err(AppError::BadRequest)?;
    tokio::task::spawn_blocking(move || password::hash(&pw)).await.map_err(AppError::internal)?.map_err(AppError::internal)
}

fn map_role_error(e: sqlx::Error) -> AppError {
    match e {
        sqlx::Error::Protocol(m) => AppError::BadRequest(m),
        other => other.into(),
    }
}

pub async fn list(State(state): State<AppState>, user: AuthUser, Query(page): Query<Page>) -> AppResult<Json<Value>> {
    user.require(perm::USERS_ADMIN)?;
    let (limit, offset) = page.sanitized();
    let mut out = Vec::new();
    for u in state.users.list(limit, offset).await? {
        out.push(with_roles(&state, u).await?);
    }
    Ok(Json(json!(out)))
}

pub async fn get(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    if user.id != id {
        user.require(perm::USERS_ADMIN)?;
    }
    let u = state.users.get(id).await?.ok_or(AppError::NotFound("usuário"))?;
    Ok(Json(with_roles(&state, u).await?))
}

pub async fn roles(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    user.require(perm::USERS_ADMIN)?;
    Ok(Json(json!(state.users.list_roles().await?)))
}

#[derive(Deserialize)]
pub struct CreateUser {
    username: String,
    password: String,
    #[serde(default)]
    display_name: String,
    email: Option<String>,
    #[serde(default = "default_roles")]
    roles: Vec<String>,
}

fn default_roles() -> Vec<String> {
    vec!["browser".into()]
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateUser>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require(perm::USERS_ADMIN)?;
    let username = req.username.trim();
    if username.is_empty() || username.len() > 100 || username.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(AppError::BadRequest("username inválido".into()));
    }
    let hash = hash_password(req.password).await?;
    let created = state
        .users
        .create(NewUser {
            username,
            display_name: req.display_name.trim(),
            email: req.email.as_deref(),
            password_hash: &hash,
            roles: &req.roles,
        })
        .await
        .map_err(map_role_error)?;
    tracing::info!(actor = %user.id, target = %created.id, "usuário criado");
    Ok((StatusCode::CREATED, Json(with_roles(&state, created).await?)))
}

#[derive(Deserialize)]
pub struct UpdateUser {
    display_name: Option<String>,
    #[serde(default, with = "double_option")]
    email: Option<Option<String>>,
    is_active: Option<bool>,
    password: Option<String>,
    roles: Option<Vec<String>>,
}

/// Usuário comum só troca a própria senha/nome; papel e ativação exigem `users.admin`.
pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateUser>,
) -> AppResult<Json<Value>> {
    let admin = user.has(perm::USERS_ADMIN);
    if !admin && (user.id != id || req.roles.is_some() || req.is_active.is_some()) {
        return Err(AppError::Forbidden);
    }
    let removes_admin = req.is_active == Some(false)
        || req.roles.as_ref().is_some_and(|r| !r.iter().any(|x| x == "admin"));
    if removes_admin {
        let target_roles = state.users.role_names(id).await?;
        if target_roles.iter().any(|r| r == "admin") && state.users.other_active_admins(id).await? == 0 {
            return Err(AppError::Conflict("não é possível remover/desativar o último administrador".into()));
        }
    }
    let hash = match req.password {
        Some(p) => Some(hash_password(p).await?),
        None => None,
    };
    let updated = state
        .users
        .update(
            id,
            req.display_name.as_deref(),
            req.email.as_ref().map(|e| e.as_deref()),
            req.is_active,
            hash.as_deref(),
            req.roles.as_deref(),
        )
        .await
        .map_err(map_role_error)?
        .ok_or(AppError::NotFound("usuário"))?;
    tracing::info!(actor = %user.id, target = %id, "usuário atualizado");
    Ok(Json(with_roles(&state, updated).await?))
}

pub async fn delete(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    user.require(perm::USERS_ADMIN)?;
    if id == user.id {
        return Err(AppError::Conflict("não é possível excluir o próprio usuário".into()));
    }
    let roles = state.users.role_names(id).await?;
    if roles.iter().any(|r| r == "admin") && state.users.other_active_admins(id).await? == 0 {
        return Err(AppError::Conflict("não é possível excluir o último administrador".into()));
    }
    if !state.users.delete(id).await? {
        return Err(AppError::NotFound("usuário"));
    }
    tracing::info!(actor = %user.id, target = %id, "usuário excluído");
    Ok(StatusCode::NO_CONTENT)
}

/// Distingue campo ausente (não altera) de `null` (limpa).
mod double_option {
    use serde::{Deserialize, Deserializer};
    pub fn deserialize<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        Option::<T>::deserialize(d).map(Some)
    }
}
