use sqlx::PgPool;
use uuid::Uuid;

use super::models::{Report, ReportSummary, ReportVersion};

const SUMMARY_COLS: &str = "id, name, folder, description, version, created_at, updated_at";
const FULL_COLS: &str = "id, name, folder, description, content, version, created_at, updated_at";

#[derive(Clone)]
pub struct ReportRepository {
    pool: PgPool,
}

pub struct ReportFilter<'a> {
    /// Pasta exata (sem subpastas) ou, com `recursive`, a pasta e descendentes.
    pub folder: Option<&'a str>,
    pub recursive: bool,
    /// Busca textual (nome, descrição, pasta). Indexada por pg_trgm.
    pub query: Option<&'a str>,
    pub limit: i64,
    pub offset: i64,
}

impl ReportRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn list(&self, f: ReportFilter<'_>) -> sqlx::Result<Vec<ReportSummary>> {
        let pattern = f.query.map(|q| format!("%{}%", escape_like(q)));
        let prefix = f.folder.map(|p| if p == "/" { "/%".to_string() } else { format!("{}/%", escape_like(p)) });
        sqlx::query_as(&format!(
            "SELECT {SUMMARY_COLS} FROM reports
             WHERE ($1::text IS NULL OR folder = $1 OR ($2 AND folder LIKE $3))
               AND ($4::text IS NULL OR (name || ' ' || description || ' ' || folder) ILIKE $4)
             ORDER BY folder, lower(name) LIMIT $5 OFFSET $6"
        ))
        .bind(f.folder)
        .bind(f.recursive)
        .bind(prefix)
        .bind(pattern)
        .bind(f.limit)
        .bind(f.offset)
        .fetch_all(&self.pool)
        .await
    }

    /// Subpastas imediatas de `folder`: as criadas (tabela `folders`, mesmo vazias) e as derivadas
    /// dos caminhos dos relatórios.
    pub async fn child_folders(&self, folder: &str) -> sqlx::Result<Vec<String>> {
        let base = if folder == "/" { String::new() } else { folder.to_string() };
        sqlx::query_scalar(
            "SELECT DISTINCT $1 || '/' || split_part(substr(p, length($1) + 2), '/', 1) AS child
             FROM (SELECT folder AS p FROM reports UNION ALL SELECT path FROM folders) AS t
             WHERE p LIKE $2 ORDER BY child",
        )
        .bind(&base)
        .bind(format!("{}/%", escape_like(&base)))
        .fetch_all(&self.pool)
        .await
    }

    pub async fn get(&self, id: Uuid) -> sqlx::Result<Option<Report>> {
        sqlx::query_as(&format!("SELECT {FULL_COLS} FROM reports WHERE id = $1"))
            .bind(id)
            .fetch_optional(&self.pool)
            .await
    }

    pub async fn create(
        &self,
        name: &str,
        folder: &str,
        description: &str,
        content: &str,
        user: Uuid,
    ) -> sqlx::Result<Report> {
        let mut tx = self.pool.begin().await?;
        let report: Report = sqlx::query_as(&format!(
            "INSERT INTO reports (id, name, folder, description, content, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $6) RETURNING {FULL_COLS}"
        ))
        .bind(Uuid::new_v4())
        .bind(name)
        .bind(folder)
        .bind(description)
        .bind(content)
        .bind(user)
        .fetch_one(&mut *tx)
        .await?;
        super::folders::ensure(&mut tx, folder, user).await?;
        insert_version(&mut tx, report.id, report.version, content, user).await?;
        tx.commit().await?;
        Ok(report)
    }

    /// Atualiza metadados e/ou conteúdo. Conteúdo novo incrementa a versão e entra no histórico.
    /// `expected_version` habilita concorrência otimista (409 se outro usuário publicou antes).
    #[allow(clippy::too_many_arguments)]
    pub async fn update(
        &self,
        id: Uuid,
        name: Option<&str>,
        folder: Option<&str>,
        description: Option<&str>,
        content: Option<&str>,
        expected_version: Option<i32>,
        user: Uuid,
    ) -> sqlx::Result<Option<Report>> {
        let mut tx = self.pool.begin().await?;
        let report: Option<Report> = sqlx::query_as(&format!(
            "UPDATE reports SET
                name        = COALESCE($2, name),
                folder      = COALESCE($3, folder),
                description = COALESCE($4, description),
                content     = COALESCE($5, content),
                version     = version + CASE WHEN $5::text IS NULL THEN 0 ELSE 1 END,
                updated_by  = $6,
                updated_at  = now()
             WHERE id = $1 AND ($7::int IS NULL OR version = $7)
             RETURNING {FULL_COLS}"
        ))
        .bind(id)
        .bind(name)
        .bind(folder)
        .bind(description)
        .bind(content)
        .bind(user)
        .bind(expected_version)
        .fetch_optional(&mut *tx)
        .await?;
        if let (Some(r), Some(c)) = (&report, content) {
            insert_version(&mut tx, r.id, r.version, c, user).await?;
        }
        if let (Some(_), Some(f)) = (&report, folder) {
            super::folders::ensure(&mut tx, f, user).await?;
        }
        tx.commit().await?;
        Ok(report)
    }

    /// Move vários relatórios para `folder` numa transação (tudo ou nada). Devolve os ids não
    /// encontrados (nada é movido se houver algum). Nome repetido no destino = unique_violation (409).
    pub async fn move_many(&self, ids: &[Uuid], folder: &str, user: Uuid) -> sqlx::Result<Vec<Uuid>> {
        let mut tx = self.pool.begin().await?;
        let moved: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE reports SET folder = $2, updated_by = $3, updated_at = now()
             WHERE id = ANY($1) RETURNING id",
        )
        .bind(ids)
        .bind(folder)
        .bind(user)
        .fetch_all(&mut *tx)
        .await?;
        let missing: Vec<Uuid> = ids.iter().filter(|i| !moved.contains(i)).copied().collect();
        if !missing.is_empty() {
            tx.rollback().await?;
            return Ok(missing);
        }
        super::folders::ensure(&mut tx, folder, user).await?;
        tx.commit().await?;
        Ok(Vec::new())
    }

    pub async fn delete(&self, id: Uuid) -> sqlx::Result<bool> {
        Ok(sqlx::query("DELETE FROM reports WHERE id = $1").bind(id).execute(&self.pool).await?.rows_affected() > 0)
    }

    pub async fn versions(&self, id: Uuid) -> sqlx::Result<Vec<ReportVersion>> {
        sqlx::query_as(
            "SELECT version, created_by, created_at FROM report_versions WHERE report_id = $1 ORDER BY version DESC",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
    }

    pub async fn version_content(&self, id: Uuid, version: i32) -> sqlx::Result<Option<String>> {
        sqlx::query_scalar("SELECT content FROM report_versions WHERE report_id = $1 AND version = $2")
            .bind(id)
            .bind(version)
            .fetch_optional(&self.pool)
            .await
    }
}

async fn insert_version(
    tx: &mut sqlx::PgConnection,
    id: Uuid,
    version: i32,
    content: &str,
    user: Uuid,
) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO report_versions (report_id, version, content, created_by) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(version)
        .bind(content)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// Escapa curingas do LIKE (`%`, `_`, `\`) vindos do usuário.
pub fn escape_like(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn escape_like_wildcards() {
        assert_eq!(super::escape_like("50%_a\\b"), "50\\%\\_a\\\\b");
    }
}
