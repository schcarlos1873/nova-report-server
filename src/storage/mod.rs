//! Camada de persistência (DAL): pool PostgreSQL, migrações e repositórios por entidade.
//!
//! Consultas SQLx verificadas em runtime (`query_as`), não por macros: o build não depende
//! de banco disponível nem de cache `.sqlx`. A cobertura vem dos testes de integração.

pub mod api_tokens;
pub mod bindings;
pub mod data_sources;
pub mod executions;
pub mod folders;
pub mod models;
pub mod reports;
pub mod subscriptions;
pub mod users;

use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

pub use api_tokens::ApiTokenRepository;
pub use bindings::BindingRepository;
pub use data_sources::DataSourceRepository;
pub use executions::ExecutionRepository;
pub use folders::FolderRepository;
pub use reports::ReportRepository;
pub use subscriptions::SubscriptionRepository;
pub use users::UserRepository;

pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

pub async fn connect(url: &str, max_connections: u32) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(Duration::from_secs(10))
        .idle_timeout(Duration::from_secs(600))
        .connect(url)
        .await
}

pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    MIGRATOR.run(pool).await
}

/// Paginação simples com limites defensivos.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub struct Page {
    #[serde(default = "default_limit")]
    pub limit: i64,
    #[serde(default)]
    pub offset: i64,
}

fn default_limit() -> i64 {
    50
}

impl Page {
    pub fn sanitized(self) -> (i64, i64) {
        (self.limit.clamp(1, 500), self.offset.max(0))
    }
}

impl Default for Page {
    fn default() -> Self {
        Self { limit: default_limit(), offset: 0 }
    }
}
