//! Associação alias (`connectionRef`) de um relatório → fonte de dados cadastrada.

use std::collections::HashMap;

use sqlx::PgPool;
use uuid::Uuid;

#[derive(Clone)]
pub struct BindingRepository {
    pool: PgPool,
}

impl BindingRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Todas as associações do relatório (alias → id da fonte).
    pub async fn for_report(&self, report_id: Uuid) -> sqlx::Result<HashMap<String, Uuid>> {
        let rows: Vec<(String, Uuid)> =
            sqlx::query_as("SELECT alias, data_source_id FROM report_data_source_bindings WHERE report_id = $1")
                .bind(report_id)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows.into_iter().collect())
    }

    /// Aplica as alterações numa única transação: `Some(id)` cria/troca, `None` remove.
    pub async fn apply(
        &self,
        report_id: Uuid,
        changes: &[(String, Option<Uuid>)],
        user: Uuid,
    ) -> sqlx::Result<()> {
        let mut tx = self.pool.begin().await?;
        for (alias, source) in changes {
            match source {
                Some(id) => {
                    sqlx::query(
                        "INSERT INTO report_data_source_bindings (report_id, alias, data_source_id, updated_by)
                         VALUES ($1, $2, $3, $4)
                         ON CONFLICT (report_id, alias) DO UPDATE
                         SET data_source_id = EXCLUDED.data_source_id, updated_by = EXCLUDED.updated_by, updated_at = now()",
                    )
                    .bind(report_id)
                    .bind(alias)
                    .bind(id)
                    .bind(user)
                    .execute(&mut *tx)
                    .await?;
                }
                None => {
                    sqlx::query("DELETE FROM report_data_source_bindings WHERE report_id = $1 AND alias = $2")
                        .bind(report_id)
                        .bind(alias)
                        .execute(&mut *tx)
                        .await?;
                }
            }
        }
        tx.commit().await
    }

    /// Quantos relatórios distintos usam a fonte.
    pub async fn reports_using(&self, data_source_id: Uuid) -> sqlx::Result<i64> {
        sqlx::query_scalar("SELECT COUNT(DISTINCT report_id) FROM report_data_source_bindings WHERE data_source_id = $1")
            .bind(data_source_id)
            .fetch_one(&self.pool)
            .await
    }
}
