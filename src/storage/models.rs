//! Linhas do banco. Contrato com a camada API: segredos e hashes nunca são serializados.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub display_name: String,
    pub email: Option<String>,
    #[serde(skip)]
    pub password_hash: String,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub last_login_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Role {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub permissions: Vec<String>,
}

#[derive(Debug, Clone, FromRow)]
pub struct DataSource {
    pub id: Uuid,
    pub name: String,
    pub provider: String,
    pub description: String,
    pub profile: serde_json::Value,
    pub secret_nonce: Option<Vec<u8>>,
    pub secret_cipher: Option<Vec<u8>>,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Visão pública: indica apenas SE há segredo, nunca o valor.
#[derive(Debug, Clone, Serialize)]
pub struct DataSourceView {
    pub id: Uuid,
    pub name: String,
    pub provider: String,
    pub description: String,
    pub profile: serde_json::Value,
    pub has_secret: bool,
    /// Esboço sem destino (host, caminho ou connection string), p.ex. criado na publicação de um `.nrep`.
    pub needs_configuration: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl From<DataSource> for DataSourceView {
    fn from(d: DataSource) -> Self {
        Self {
            has_secret: d.secret_cipher.is_some(),
            needs_configuration: crate::api::report_sources::needs_configuration(&d.profile),
            id: d.id,
            name: d.name,
            provider: d.provider,
            description: d.description,
            profile: d.profile,
            created_at: d.created_at,
            updated_at: d.updated_at,
        }
    }
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ReportSummary {
    pub id: Uuid,
    pub name: String,
    pub folder: String,
    pub description: String,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct Report {
    pub id: Uuid,
    pub name: String,
    pub folder: String,
    pub description: String,
    pub content: String,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ReportVersion {
    pub version: i32,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Subscription {
    pub id: Uuid,
    pub report_id: Uuid,
    pub owner_id: Uuid,
    pub description: String,
    pub cron_expression: String,
    pub timezone: String,
    pub format: String,
    pub parameters: serde_json::Value,
    pub delivery_kind: String,
    pub delivery_config: serde_json::Value,
    pub enabled: bool,
    pub next_run_at: Option<DateTime<Utc>>,
    pub last_run_at: Option<DateTime<Utc>>,
    pub last_status: Option<String>,
    pub last_error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ExecutionLog {
    pub id: Uuid,
    pub report_id: Option<Uuid>,
    pub report_version: Option<i32>,
    pub report_name: String,
    pub user_id: Option<Uuid>,
    pub subscription_id: Option<Uuid>,
    pub source: String,
    pub format: String,
    pub parameters: Option<serde_json::Value>,
    pub status: String,
    pub error: Option<String>,
    pub byte_count: Option<i64>,
    pub duration_ms: Option<i64>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}
