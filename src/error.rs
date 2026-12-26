//! Erro único da aplicação, convertido em resposta HTTP JSON.
//! Erros internos são logados com detalhe e devolvidos ao cliente de forma genérica.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

pub type AppResult<T> = Result<T, AppError>;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("não autenticado")]
    Unauthorized,
    #[error("acesso negado")]
    Forbidden,
    #[error("{0} não encontrado(a)")]
    NotFound(&'static str),
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Conflict(String),
    #[error("relatório inválido")]
    InvalidReport(Vec<serde_json::Value>),
    /// Fontes de dados já cadastradas que diferem do `.nrep`: o cliente precisa decidir.
    #[error("fontes de dados já existem e diferem do relatório: informe overwrite ou keep em data_sources")]
    DataSourceConflict(Vec<serde_json::Value>),
    #[error("falha na execução do relatório: {0}")]
    Render(String),
    #[error("servidor ocupado, tente novamente")]
    Busy,
    #[error("tempo limite de execução excedido")]
    Timeout,
    #[error("erro interno")]
    Internal(String),
}

impl AppError {
    pub fn internal(e: impl std::fmt::Display) -> Self {
        AppError::Internal(e.to_string())
    }
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        if let sqlx::Error::Database(db) = &e {
            // 23505 = unique_violation, 23503 = foreign_key_violation
            match db.code().as_deref() {
                Some("23505") => return AppError::Conflict("registro já existe (nome duplicado)".into()),
                Some("23503") => return AppError::Conflict("registro referenciado por outro recurso".into()),
                Some("23514") => return AppError::BadRequest("valor fora do formato permitido".into()),
                _ => {}
            }
        }
        AppError::Internal(e.to_string())
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            AppError::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),
            AppError::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
            AppError::NotFound(_) => (StatusCode::NOT_FOUND, "not_found"),
            AppError::BadRequest(_) => (StatusCode::BAD_REQUEST, "bad_request"),
            AppError::Conflict(_) => (StatusCode::CONFLICT, "conflict"),
            AppError::InvalidReport(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid_report"),
            AppError::DataSourceConflict(_) => (StatusCode::CONFLICT, "data_source_conflict"),
            AppError::Render(_) => (StatusCode::UNPROCESSABLE_ENTITY, "render_failed"),
            AppError::Busy => (StatusCode::SERVICE_UNAVAILABLE, "busy"),
            AppError::Timeout => (StatusCode::GATEWAY_TIMEOUT, "timeout"),
            AppError::Internal(detail) => {
                tracing::error!(error = %detail, "erro interno");
                (StatusCode::INTERNAL_SERVER_ERROR, "internal")
            }
        };
        let mut body = json!({ "error": code, "message": self.to_string() });
        if let AppError::InvalidReport(issues) = &self {
            body["issues"] = json!(issues);
        }
        if let AppError::DataSourceConflict(conflicts) = &self {
            body["conflicts"] = json!(conflicts);
        }
        (status, Json(body)).into_response()
    }
}
