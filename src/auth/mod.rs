//! Autenticação (JWT Bearer ou token de API `nrt_...`) e autorização (RBAC por permissões).
//!
//! A cada requisição o usuário e suas permissões são recarregados do banco: desativar
//! um usuário ou trocar seu papel tem efeito imediato, sem esperar o token expirar.

pub mod jwt;
pub mod password;
pub mod tokens;

use std::collections::HashSet;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use uuid::Uuid;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Permissões conhecidas (as mesmas gravadas em `roles.permissions`).
pub mod perm {
    pub const REPORTS_READ: &str = "reports.read";
    pub const REPORTS_EXECUTE: &str = "reports.execute";
    pub const REPORTS_WRITE: &str = "reports.write";
    pub const DATASOURCES_READ: &str = "datasources.read";
    pub const DATASOURCES_WRITE: &str = "datasources.write";
    pub const SUBSCRIPTIONS_OWN: &str = "subscriptions.own";
    pub const SUBSCRIPTIONS_ADMIN: &str = "subscriptions.admin";
    pub const EXECUTIONS_READ_ALL: &str = "executions.read_all";
    pub const USERS_ADMIN: &str = "users.admin";
}

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: Uuid,
    pub username: String,
    pub permissions: HashSet<String>,
}

impl AuthUser {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }

    pub fn require(&self, permission: &str) -> AppResult<()> {
        if self.has(permission) { Ok(()) } else { Err(AppError::Forbidden) }
    }
}

/// Usuário dono de um token de API válido (não revogado, não expirado, usuário ativo).
/// `last_used_at` é gravado no máximo uma vez por minuto (evita uma escrita por requisição).
async fn api_token_user(state: &AppState, token: &str) -> Result<Uuid, AppError> {
    let found = state.api_tokens.find_active(&tokens::hash(token)).await?.ok_or(AppError::Unauthorized)?;
    let stale = found.last_used_at.is_none_or(|t| chrono::Utc::now() - t > chrono::Duration::seconds(60));
    if stale {
        if let Err(e) = state.api_tokens.touch(found.id).await {
            tracing::warn!(error = %e, token = %found.id, "falha ao registrar uso do token de API");
        }
    }
    Ok(found.user_id)
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
            .ok_or(AppError::Unauthorized)?;
        let token = token.trim();
        let user_id = if tokens::looks_like(token) {
            api_token_user(state, token).await?
        } else {
            state.jwt.verify(token).map_err(|_| AppError::Unauthorized)?.sub
        };
        let user = state.users.get(user_id).await?.ok_or(AppError::Unauthorized)?;
        if !user.is_active {
            return Err(AppError::Unauthorized);
        }
        let permissions = state.users.permissions(user.id).await?.into_iter().collect();
        Ok(AuthUser { id: user.id, username: user.username, permissions })
    }
}
