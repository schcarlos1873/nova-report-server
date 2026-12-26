use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::models::Subscription;

const COLS: &str = "id, report_id, owner_id, description, cron_expression, timezone, format, parameters,
    delivery_kind, delivery_config, enabled, next_run_at, last_run_at, last_status, last_error, created_at, updated_at";

#[derive(Clone)]
pub struct SubscriptionRepository {
    pool: PgPool,
}

pub struct SubscriptionInput {
    pub report_id: Uuid,
    pub description: String,
    pub cron_expression: String,
    pub timezone: String,
    pub format: String,
    pub parameters: serde_json::Value,
    pub delivery_kind: String,
    pub delivery_config: serde_json::Value,
    pub enabled: bool,
    pub next_run_at: Option<DateTime<Utc>>,
}

impl SubscriptionRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn list(&self, owner: Option<Uuid>, limit: i64, offset: i64) -> sqlx::Result<Vec<Subscription>> {
        sqlx::query_as(&format!(
            "SELECT {COLS} FROM subscriptions WHERE ($1::uuid IS NULL OR owner_id = $1)
             ORDER BY created_at DESC LIMIT $2 OFFSET $3"
        ))
        .bind(owner)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
    }

    pub async fn get(&self, id: Uuid) -> sqlx::Result<Option<Subscription>> {
        sqlx::query_as(&format!("SELECT {COLS} FROM subscriptions WHERE id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    pub async fn create(&self, owner: Uuid, s: SubscriptionInput) -> sqlx::Result<Subscription> {
        sqlx::query_as(&format!(
            "INSERT INTO subscriptions (id, report_id, owner_id, description, cron_expression, timezone, format,
                parameters, delivery_kind, delivery_config, enabled, next_run_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) RETURNING {COLS}"
        ))
        .bind(Uuid::new_v4())
        .bind(s.report_id)
        .bind(owner)
        .bind(&s.description)
        .bind(&s.cron_expression)
        .bind(&s.timezone)
        .bind(&s.format)
        .bind(&s.parameters)
        .bind(&s.delivery_kind)
        .bind(&s.delivery_config)
        .bind(s.enabled)
        .bind(s.next_run_at)
        .fetch_one(&self.pool)
        .await
    }

    /// Substituição completa (PUT). O `report_id` não muda.
    pub async fn replace(&self, id: Uuid, s: SubscriptionInput) -> sqlx::Result<Option<Subscription>> {
        sqlx::query_as(&format!(
            "UPDATE subscriptions SET description = $2, cron_expression = $3, timezone = $4, format = $5,
                parameters = $6, delivery_kind = $7, delivery_config = $8, enabled = $9, next_run_at = $10,
                updated_at = now()
             WHERE id = $1 RETURNING {COLS}"
        ))
        .bind(id)
        .bind(&s.description)
        .bind(&s.cron_expression)
        .bind(&s.timezone)
        .bind(&s.format)
        .bind(&s.parameters)
        .bind(&s.delivery_kind)
        .bind(&s.delivery_config)
        .bind(s.enabled)
        .bind(s.next_run_at)
        .fetch_optional(&self.pool)
        .await
    }

    pub async fn delete(&self, id: Uuid) -> sqlx::Result<bool> {
        Ok(sqlx::query("DELETE FROM subscriptions WHERE id = $1").bind(id).execute(&self.pool).await?.rows_affected() > 0)
    }

    /// Reserva assinaturas vencidas de forma segura entre várias instâncias:
    /// `FOR UPDATE SKIP LOCKED` + avanço do `next_run_at` na mesma transação.
    /// Garante no máximo uma execução por ocorrência (at-most-once).
    /// `next_of` calcula a próxima ocorrência; `None` desativa a assinatura.
    pub async fn claim_due<F>(&self, batch: i64, next_of: F) -> sqlx::Result<Vec<Subscription>>
    where
        F: Fn(&Subscription) -> Option<DateTime<Utc>>,
    {
        let mut tx = self.pool.begin().await?;
        let due: Vec<Subscription> = sqlx::query_as(&format!(
            "SELECT {COLS} FROM subscriptions
             WHERE enabled AND next_run_at IS NOT NULL AND next_run_at <= now()
             ORDER BY next_run_at LIMIT $1 FOR UPDATE SKIP LOCKED"
        ))
        .bind(batch)
        .fetch_all(&mut *tx)
        .await?;
        for s in &due {
            let next = next_of(s);
            sqlx::query("UPDATE subscriptions SET next_run_at = $2, enabled = enabled AND $3 WHERE id = $1")
                .bind(s.id)
                .bind(next)
                .bind(next.is_some())
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(due)
    }

    pub async fn record_run(&self, id: Uuid, status: &str, error: Option<&str>) -> sqlx::Result<()> {
        sqlx::query(
            "UPDATE subscriptions SET last_run_at = now(), last_status = $2, last_error = $3 WHERE id = $1",
        )
        .bind(id)
        .bind(status)
        .bind(error)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
