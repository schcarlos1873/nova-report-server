//! Tokens de API (tabela `api_tokens`). Busca sempre pelo hash; o valor nunca é gravado.

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ApiToken {
    pub id: Uuid,
    pub name: String,
    pub user_id: Uuid,
    pub username: String,
    pub prefix: String,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub expires_at: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub revoked_at: Option<DateTime<Utc>>,
}

const COLS: &str = "t.id, t.name, t.user_id, u.username, t.prefix, t.created_by, t.created_at, t.expires_at, \
                    t.last_used_at, t.revoked_at";

/// Token válido encontrado pelo hash.
#[derive(Debug, Clone, FromRow)]
pub struct ActiveToken {
    pub id: Uuid,
    pub user_id: Uuid,
    pub last_used_at: Option<DateTime<Utc>>,
}

pub struct NewToken<'a> {
    pub name: &'a str,
    pub user_id: Uuid,
    pub hash: &'a [u8; 32],
    pub prefix: &'a str,
    pub created_by: Uuid,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Clone)]
pub struct ApiTokenRepository {
    pool: PgPool,
}

impl ApiTokenRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn create(&self, t: NewToken<'_>) -> sqlx::Result<ApiToken> {
        let id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO api_tokens (id, name, user_id, token_hash, prefix, created_by, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(t.name)
        .bind(t.user_id)
        .bind(t.hash.as_slice())
        .bind(t.prefix)
        .bind(t.created_by)
        .bind(t.expires_at)
        .execute(&self.pool)
        .await?;
        self.get(id).await?.ok_or(sqlx::Error::RowNotFound)
    }

    pub async fn get(&self, id: Uuid) -> sqlx::Result<Option<ApiToken>> {
        sqlx::query_as(&format!("SELECT {COLS} FROM api_tokens t JOIN users u ON u.id = t.user_id WHERE t.id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    /// Todos os tokens (revogados no fim), mais recentes primeiro.
    pub async fn list(&self) -> sqlx::Result<Vec<ApiToken>> {
        sqlx::query_as(&format!(
            "SELECT {COLS} FROM api_tokens t JOIN users u ON u.id = t.user_id
             ORDER BY (t.revoked_at IS NOT NULL), t.created_at DESC"
        ))
        .fetch_all(&self.pool)
        .await
    }

    /// Revoga (idempotente). `false` se o token não existe.
    pub async fn revoke(&self, id: Uuid) -> sqlx::Result<bool> {
        let r = sqlx::query("UPDATE api_tokens SET revoked_at = COALESCE(revoked_at, now()) WHERE id = $1")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(r.rows_affected() > 0)
    }

    /// Token não revogado, não expirado e de usuário ativo.
    pub async fn find_active(&self, hash: &[u8; 32]) -> sqlx::Result<Option<ActiveToken>> {
        sqlx::query_as(
            "SELECT t.id, t.user_id, t.last_used_at FROM api_tokens t JOIN users u ON u.id = t.user_id
             WHERE t.token_hash = $1 AND t.revoked_at IS NULL
               AND (t.expires_at IS NULL OR t.expires_at > now()) AND u.is_active",
        )
        .bind(hash.as_slice())
        .fetch_optional(&self.pool)
        .await
    }

    pub async fn touch(&self, id: Uuid) -> sqlx::Result<()> {
        sqlx::query("UPDATE api_tokens SET last_used_at = now() WHERE id = $1").bind(id).execute(&self.pool).await?;
        Ok(())
    }
}
