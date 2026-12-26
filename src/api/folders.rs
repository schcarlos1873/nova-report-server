//! Pastas do catálogo: criar (mesmo vazia), listar todas, excluir vazia e mover relatórios.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::normalize_folder;
use crate::auth::{AuthUser, perm};
use crate::error::{AppError, AppResult};
use crate::state::AppState;

/// Limite de relatórios por pedido de mover.
pub const MAX_MOVE: usize = 500;

/// Pasta de destino válida e diferente da raiz quando `allow_root` é falso.
fn folder_arg(raw: &str, allow_root: bool) -> AppResult<String> {
    let f = normalize_folder(raw)?;
    if !allow_root && f == "/" {
        return Err(AppError::BadRequest("informe uma pasta (a raiz já existe)".into()));
    }
    if f.split('/').any(|p| p.chars().count() > 100) {
        return Err(AppError::BadRequest("nome de pasta com mais de 100 caracteres".into()));
    }
    Ok(f)
}

pub async fn list(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_READ)?;
    Ok(Json(json!(state.folders.all().await?)))
}

#[derive(Deserialize)]
pub struct CreateFolder {
    path: String,
}

/// 201 com a pasta criada; 409 se já existe.
pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateFolder>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require(perm::REPORTS_WRITE)?;
    let path = folder_arg(&req.path, false)?;
    if !state.folders.create(&path, user.id).await? {
        return Err(AppError::Conflict(format!("a pasta {path} já existe")));
    }
    tracing::info!(actor = %user.id, folder = %path, "pasta criada");
    Ok((StatusCode::CREATED, Json(json!({ "path": path }))))
}

#[derive(Deserialize)]
pub struct FolderQuery {
    path: String,
}

/// Exclui pasta vazia (sem relatórios nem subpastas): 204; não vazia: 409; inexistente: 404.
pub async fn delete(State(state): State<AppState>, user: AuthUser, Query(q): Query<FolderQuery>) -> AppResult<StatusCode> {
    user.require(perm::REPORTS_WRITE)?;
    let path = folder_arg(&q.path, false)?;
    match state.folders.delete_empty(&path).await? {
        Err(reason) => Err(AppError::Conflict(reason.into())),
        Ok(false) => Err(AppError::NotFound("pasta")),
        Ok(true) => {
            tracing::info!(actor = %user.id, folder = %path, "pasta excluída");
            Ok(StatusCode::NO_CONTENT)
        }
    }
}

#[derive(Deserialize)]
pub struct MoveReports {
    ids: Vec<Uuid>,
    folder: String,
}

/// Move relatórios para `folder` (criada se não existir). Tudo ou nada: id inexistente = 404;
/// nome já usado no destino = 409.
pub async fn move_reports(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<MoveReports>,
) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_WRITE)?;
    let folder = folder_arg(&req.folder, true)?;
    let mut ids = req.ids;
    ids.sort();
    ids.dedup();
    if ids.is_empty() || ids.len() > MAX_MOVE {
        return Err(AppError::BadRequest(format!("informe de 1 a {MAX_MOVE} relatórios")));
    }
    let missing = state.reports.move_many(&ids, &folder, user.id).await.map_err(|e| match AppError::from(e) {
        AppError::Conflict(_) => AppError::Conflict(format!("já existe na pasta {folder} um relatório com o mesmo nome")),
        other => other,
    })?;
    if !missing.is_empty() {
        return Err(AppError::NotFound("relatório"));
    }
    tracing::info!(actor = %user.id, folder = %folder, count = ids.len(), "relatórios movidos");
    Ok(Json(json!({ "folder": folder, "moved": ids.len() })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_argument_rules() {
        assert_eq!(folder_arg(" Vendas / 2026 ", false).unwrap(), "/Vendas/2026");
        assert!(folder_arg("/", false).is_err());
        assert_eq!(folder_arg("/", true).unwrap(), "/");
        assert!(folder_arg("/a/../b", false).is_err());
        assert!(folder_arg(&"x".repeat(101), false).is_err());
    }
}
