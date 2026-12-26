use sqlx::PgPool;
use uuid::Uuid;

use super::models::{Role, User};

const USER_COLS: &str =
    "id, username, display_name, email, password_hash, is_active, created_at, updated_at, last_login_at";

#[derive(Clone)]
pub struct UserRepository {
    pool: PgPool,
}

pub struct NewUser<'a> {
    pub username: &'a str,
    pub display_name: &'a str,
    pub email: Option<&'a str>,
    pub password_hash: &'a str,
    pub roles: &'a [String],
}

impl UserRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn count(&self) -> sqlx::Result<i64> {
        sqlx::query_scalar("SELECT count(*) FROM users").fetch_one(&self.pool).await
    }

    pub async fn find_by_username(&self, username: &str) -> sqlx::Result<Option<User>> {
        sqlx::query_as(&format!("SELECT {USER_COLS} FROM users WHERE lower(username) = lower($1)"))
            .bind(username)
            .fetch_optional(&self.pool)
            .await
    }

    pub async fn get(&self, id: Uuid) -> sqlx::Result<Option<User>> {
        sqlx::query_as(&format!("SELECT {USER_COLS} FROM users WHERE id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    pub async fn list(&self, limit: i64, offset: i64) -> sqlx::Result<Vec<User>> {
        sqlx::query_as(&format!("SELECT {USER_COLS} FROM users ORDER BY lower(username) LIMIT $1 OFFSET $2"))
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await
    }

    /// Permissões efetivas = união das permissões de todos os papéis do usuário.
    pub async fn permissions(&self, user_id: Uuid) -> sqlx::Result<Vec<String>> {
        sqlx::query_scalar(
            "SELECT DISTINCT unnest(r.permissions) FROM roles r
             JOIN user_roles ur ON ur.role_id = r.id WHERE ur.user_id = $1",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
    }

    pub async fn role_names(&self, user_id: Uuid) -> sqlx::Result<Vec<String>> {
        sqlx::query_scalar(
            "SELECT r.name FROM roles r JOIN user_roles ur ON ur.role_id = r.id
             WHERE ur.user_id = $1 ORDER BY r.name",
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
    }

    pub async fn list_roles(&self) -> sqlx::Result<Vec<Role>> {
        sqlx::query_as("SELECT id, name, description, permissions FROM roles ORDER BY name")
            .fetch_all(&self.pool)
            .await
    }

    pub async fn create(&self, u: NewUser<'_>) -> sqlx::Result<User> {
        let mut tx = self.pool.begin().await?;
        let user: User = sqlx::query_as(&format!(
            "INSERT INTO users (id, username, display_name, email, password_hash)
             VALUES ($1, $2, $3, $4, $5) RETURNING {USER_COLS}"
        ))
        .bind(Uuid::new_v4())
        .bind(u.username)
        .bind(u.display_name)
        .bind(u.email)
        .bind(u.password_hash)
        .fetch_one(&mut *tx)
        .await?;
        set_roles(&mut tx, user.id, u.roles).await?;
        tx.commit().await?;
        Ok(user)
    }

    pub async fn update(
        &self,
        id: Uuid,
        display_name: Option<&str>,
        email: Option<Option<&str>>,
        is_active: Option<bool>,
        password_hash: Option<&str>,
        roles: Option<&[String]>,
    ) -> sqlx::Result<Option<User>> {
        let mut tx = self.pool.begin().await?;
        let user: Option<User> = sqlx::query_as(&format!(
            "UPDATE users SET
                display_name  = COALESCE($2, display_name),
                email         = CASE WHEN $3 THEN $4 ELSE email END,
                is_active     = COALESCE($5, is_active),
                password_hash = COALESCE($6, password_hash),
                updated_at    = now()
             WHERE id = $1 RETURNING {USER_COLS}"
        ))
        .bind(id)
        .bind(display_name)
        .bind(email.is_some())
        .bind(email.flatten())
        .bind(is_active)
        .bind(password_hash)
        .fetch_optional(&mut *tx)
        .await?;
        if let (Some(u), Some(roles)) = (&user, roles) {
            set_roles(&mut tx, u.id, roles).await?;
        }
        tx.commit().await?;
        Ok(user)
    }

    pub async fn delete(&self, id: Uuid) -> sqlx::Result<bool> {
        Ok(sqlx::query("DELETE FROM users WHERE id = $1").bind(id).execute(&self.pool).await?.rows_affected() > 0)
    }

    pub async fn touch_login(&self, id: Uuid) -> sqlx::Result<()> {
        sqlx::query("UPDATE users SET last_login_at = now() WHERE id = $1").bind(id).execute(&self.pool).await?;
        Ok(())
    }

    /// Quantos admins ativos existem além de `except` (proteção contra remover o último admin).
    pub async fn other_active_admins(&self, except: Uuid) -> sqlx::Result<i64> {
        sqlx::query_scalar(
            "SELECT count(*) FROM users u JOIN user_roles ur ON ur.user_id = u.id
             JOIN roles r ON r.id = ur.role_id
             WHERE r.name = 'admin' AND u.is_active AND u.id <> $1",
        )
        .bind(except)
        .fetch_one(&self.pool)
        .await
    }
}

async fn set_roles(tx: &mut sqlx::PgConnection, user_id: Uuid, roles: &[String]) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM user_roles WHERE user_id = $1").bind(user_id).execute(&mut *tx).await?;
    let inserted = sqlx::query(
        "INSERT INTO user_roles (user_id, role_id) SELECT $1, id FROM roles WHERE name = ANY($2)",
    )
    .bind(user_id)
    .bind(roles)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if inserted as usize != roles.len() {
        return Err(sqlx::Error::Protocol("papel inexistente informado".into()));
    }
    Ok(())
}
