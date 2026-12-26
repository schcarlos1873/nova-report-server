use sqlx::PgPool;
use uuid::Uuid;

use super::models::DataSource;
use crate::crypto::Sealed;

const COLS: &str =
    "id, name, provider, description, profile, secret_nonce, secret_cipher, created_by, created_at, updated_at";

#[derive(Clone)]
pub struct DataSourceRepository {
    pool: PgPool,
}

/// Alteração de segredo: manter, substituir ou remover.
pub enum SecretChange {
    Keep,
    Set(Sealed),
    Clear,
}

impl DataSourceRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn list(&self) -> sqlx::Result<Vec<DataSource>> {
        sqlx::query_as(&format!("SELECT {COLS} FROM data_sources ORDER BY name")).fetch_all(&self.pool).await
    }

    pub async fn get(&self, id: Uuid) -> sqlx::Result<Option<DataSource>> {
        sqlx::query_as(&format!("SELECT {COLS} FROM data_sources WHERE id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    /// Fontes referenciadas por um relatório (por alias), numa única consulta.
    pub async fn by_names(&self, names: &[String]) -> sqlx::Result<Vec<DataSource>> {
        sqlx::query_as(&format!("SELECT {COLS} FROM data_sources WHERE name = ANY($1)"))
            .bind(names)
            .fetch_all(&self.pool)
            .await
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> sqlx::Result<Vec<DataSource>> {
        sqlx::query_as(&format!("SELECT {COLS} FROM data_sources WHERE id = ANY($1)"))
            .bind(ids)
            .fetch_all(&self.pool)
            .await
    }

    /// Cria com id pré-gerado (o id é o AAD da cifragem do segredo).
    #[allow(clippy::too_many_arguments)]
    pub async fn create(
        &self,
        id: Uuid,
        name: &str,
        provider: &str,
        description: &str,
        profile: &serde_json::Value,
        secret: Option<Sealed>,
        user: Uuid,
    ) -> sqlx::Result<DataSource> {
        let (nonce, cipher) = secret.map(|s| (s.nonce, s.ciphertext)).unzip();
        sqlx::query_as(&format!(
            "INSERT INTO data_sources (id, name, provider, description, profile, secret_nonce, secret_cipher, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING {COLS}"
        ))
        .bind(id)
        .bind(name)
        .bind(provider)
        .bind(description)
        .bind(profile)
        .bind(nonce)
        .bind(cipher)
        .bind(user)
        .fetch_one(&self.pool)
        .await
    }

    pub async fn update(
        &self,
        id: Uuid,
        description: Option<&str>,
        provider: Option<&str>,
        profile: Option<&serde_json::Value>,
        secret: SecretChange,
    ) -> sqlx::Result<Option<DataSource>> {
        let (touch, nonce, cipher) = match secret {
            SecretChange::Keep => (false, None, None),
            SecretChange::Clear => (true, None, None),
            SecretChange::Set(s) => (true, Some(s.nonce), Some(s.ciphertext)),
        };
        sqlx::query_as(&format!(
            "UPDATE data_sources SET
                description   = COALESCE($2, description),
                provider      = COALESCE($3, provider),
                profile       = COALESCE($4, profile),
                secret_nonce  = CASE WHEN $5 THEN $6 ELSE secret_nonce END,
                secret_cipher = CASE WHEN $5 THEN $7 ELSE secret_cipher END,
                updated_at    = now()
             WHERE id = $1 RETURNING {COLS}"
        ))
        .bind(id)
        .bind(description)
        .bind(provider)
        .bind(profile)
        .bind(touch)
        .bind(nonce)
        .bind(cipher)
        .fetch_optional(&self.pool)
        .await
    }

    pub async fn delete(&self, id: Uuid) -> sqlx::Result<bool> {
        Ok(sqlx::query("DELETE FROM data_sources WHERE id = $1").bind(id).execute(&self.pool).await?.rows_affected() > 0)
    }
}
