use sqlx::PgPool;
use uuid::Uuid;

use super::models::ExecutionLog;

const COLS: &str = "id, report_id, report_version, report_name, user_id, subscription_id, source, format,
    parameters, status, error, byte_count, duration_ms, started_at, finished_at";

#[derive(Clone)]
pub struct ExecutionRepository {
    pool: PgPool,
}

pub struct ExecutionStart<'a> {
    pub report_id: Uuid,
    pub report_version: i32,
    pub report_name: &'a str,
    pub user_id: Option<Uuid>,
    pub subscription_id: Option<Uuid>,
    pub source: &'a str,
    pub format: &'a str,
    pub parameters: Option<&'a serde_json::Value>,
}

pub struct ExecutionFilter {
    pub user_id: Option<Uuid>,
    pub report_id: Option<Uuid>,
    pub status: Option<String>,
    pub limit: i64,
    pub offset: i64,
}

impl ExecutionRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn start(&self, e: ExecutionStart<'_>) -> sqlx::Result<Uuid> {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO execution_logs (id, report_id, report_version, report_name, user_id, subscription_id,
                source, format, parameters, status)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, 'running')",
        )
        .bind(id)
        .bind(e.report_id)
        .bind(e.report_version)
        .bind(e.report_name)
        .bind(e.user_id)
        .bind(e.subscription_id)
        .bind(e.source)
        .bind(e.format)
        .bind(e.parameters)
        .execute(&self.pool)
        .await?;
        Ok(id)
    }

    pub async fn finish(
        &self,
        id: Uuid,
        ok: bool,
        error: Option<&str>,
        byte_count: Option<i64>,
        duration_ms: i64,
    ) -> sqlx::Result<()> {
        sqlx::query(
            "UPDATE execution_logs SET status = $2, error = $3, byte_count = $4, duration_ms = $5, finished_at = now()
             WHERE id = $1",
        )
        .bind(id)
        .bind(if ok { "succeeded" } else { "failed" })
        .bind(error)
        .bind(byte_count)
        .bind(duration_ms)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Execuções que ficaram `running` por queda do processo são marcadas como falha no start.
    pub async fn fail_orphans(&self) -> sqlx::Result<u64> {
        Ok(sqlx::query(
            "UPDATE execution_logs SET status = 'failed', error = 'interrompida (reinício do servidor)', finished_at = now()
             WHERE status = 'running' AND started_at < now() - interval '1 hour'",
        )
        .execute(&self.pool)
        .await?
        .rows_affected())
    }

    pub async fn list(&self, f: ExecutionFilter) -> sqlx::Result<Vec<ExecutionLog>> {
        sqlx::query_as(&format!(
            "SELECT {COLS} FROM execution_logs
             WHERE ($1::uuid IS NULL OR user_id = $1)
               AND ($2::uuid IS NULL OR report_id = $2)
               AND ($3::text IS NULL OR status = $3)
             ORDER BY started_at DESC LIMIT $4 OFFSET $5"
        ))
        .bind(f.user_id)
        .bind(f.report_id)
        .bind(f.status)
        .bind(f.limit)
        .bind(f.offset)
        .fetch_all(&self.pool)
        .await
    }
}
