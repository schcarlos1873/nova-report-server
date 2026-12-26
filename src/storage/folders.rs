//! Pastas do catálogo. Uma pasta existe se estiver gravada em `folders` (criada pelo usuário,
//! mesmo vazia) ou se algum relatório estiver nela ou abaixo dela.

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::reports::escape_like;

#[derive(Clone)]
pub struct FolderRepository {
    pool: PgPool,
}

/// `/A/B/C` → `["/A", "/A/B", "/A/B/C"]` (a raiz não entra).
pub fn with_ancestors(path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for p in path.split('/').filter(|p| !p.is_empty()) {
        cur.push('/');
        cur.push_str(p);
        out.push(cur.clone());
    }
    out
}

/// Grava a pasta e as ancestrais (idempotente). Usado na criação e ao publicar/mover relatórios.
pub async fn ensure(conn: &mut PgConnection, path: &str, user: Uuid) -> sqlx::Result<()> {
    let paths = with_ancestors(path);
    if paths.is_empty() {
        return Ok(());
    }
    sqlx::query("INSERT INTO folders (path, created_by) SELECT unnest($1::text[]), $2 ON CONFLICT DO NOTHING")
        .bind(&paths)
        .bind(user)
        .execute(conn)
        .await?;
    Ok(())
}

impl FolderRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// A pasta já existe (gravada ou com relatórios nela/abaixo dela)?
    pub async fn exists(&self, path: &str) -> sqlx::Result<bool> {
        if path == "/" {
            return Ok(true);
        }
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM folders WHERE path = $1)
                 OR EXISTS (SELECT 1 FROM reports WHERE folder = $1 OR folder LIKE $2)",
        )
        .bind(path)
        .bind(format!("{}/%", escape_like(path)))
        .fetch_one(&self.pool)
        .await
    }

    /// Cria a pasta (e ancestrais). `false` se ela já existia.
    pub async fn create(&self, path: &str, user: Uuid) -> sqlx::Result<bool> {
        if self.exists(path).await? {
            return Ok(false);
        }
        let mut conn = self.pool.acquire().await?;
        ensure(&mut conn, path, user).await?;
        Ok(true)
    }

    /// Todas as pastas (para escolher o destino ao mover), ordenadas, sem a raiz.
    pub async fn all(&self) -> sqlx::Result<Vec<String>> {
        let mut out: Vec<String> = sqlx::query_scalar(
            "SELECT path FROM folders UNION SELECT DISTINCT folder FROM reports WHERE folder <> '/'",
        )
        .fetch_all(&self.pool)
        .await?;
        // Ancestrais de pastas só derivadas de relatórios também são pastas.
        let mut all: Vec<String> = out.iter().flat_map(|p| with_ancestors(p)).collect();
        all.append(&mut out);
        all.sort();
        all.dedup();
        Ok(all)
    }

    /// Exclui uma pasta vazia (sem relatórios nem subpastas). `Err` com o motivo se não estiver vazia;
    /// `Ok(false)` se não existir.
    pub async fn delete_empty(&self, path: &str) -> sqlx::Result<Result<bool, &'static str>> {
        let prefix = format!("{}/%", escape_like(path));
        let mut tx = self.pool.begin().await?;
        let has_reports: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM reports WHERE folder = $1 OR folder LIKE $2)")
            .bind(path)
            .bind(&prefix)
            .fetch_one(&mut *tx)
            .await?;
        if has_reports {
            return Ok(Err("a pasta contém relatórios; mova-os antes de excluir"));
        }
        let has_children: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM folders WHERE path LIKE $1)")
            .bind(&prefix)
            .fetch_one(&mut *tx)
            .await?;
        if has_children {
            return Ok(Err("a pasta contém subpastas; exclua-as antes"));
        }
        let deleted = sqlx::query("DELETE FROM folders WHERE path = $1").bind(path).execute(&mut *tx).await?.rows_affected() > 0;
        tx.commit().await?;
        Ok(Ok(deleted))
    }
}

#[cfg(test)]
mod tests {
    use super::with_ancestors;

    #[test]
    fn ancestors_without_root() {
        assert_eq!(with_ancestors("/"), Vec::<String>::new());
        assert_eq!(with_ancestors("/Vendas"), vec!["/Vendas"]);
        assert_eq!(with_ancestors("/Vendas/2026/Dez"), vec!["/Vendas", "/Vendas/2026", "/Vendas/2026/Dez"]);
    }
}
