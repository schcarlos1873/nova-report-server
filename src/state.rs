use std::sync::Arc;

use sqlx::PgPool;

use crate::auth::jwt::JwtService;
use crate::config::Config;
use crate::crypto::SecretBox;
use crate::engine::ReportExecutor;
use crate::storage::{ApiTokenRepository, BindingRepository, DataSourceRepository, ExecutionRepository, FolderRepository, ReportRepository, SubscriptionRepository, UserRepository};

/// Estado compartilhado (barato de clonar: tudo é `Arc`/pool).
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub pool: PgPool,
    pub users: UserRepository,
    pub reports: ReportRepository,
    pub folders: FolderRepository,
    pub data_sources: DataSourceRepository,
    pub bindings: BindingRepository,
    pub api_tokens: ApiTokenRepository,
    pub subscriptions: SubscriptionRepository,
    pub executions: ExecutionRepository,
    pub jwt: JwtService,
    pub secrets: SecretBox,
    pub executor: Arc<ReportExecutor>,
}

impl AppState {
    pub fn new(config: Config, pool: PgPool, executor: Arc<ReportExecutor>) -> Self {
        Self {
            users: UserRepository::new(pool.clone()),
            reports: ReportRepository::new(pool.clone()),
            folders: FolderRepository::new(pool.clone()),
            data_sources: DataSourceRepository::new(pool.clone()),
            bindings: BindingRepository::new(pool.clone()),
            api_tokens: ApiTokenRepository::new(pool.clone()),
            subscriptions: SubscriptionRepository::new(pool.clone()),
            executions: ExecutionRepository::new(pool.clone()),
            jwt: JwtService::new(&config.jwt_secret, config.jwt_ttl),
            secrets: SecretBox::new(&config.master_key),
            executor,
            pool,
            config: Arc::new(config),
        }
    }
}
