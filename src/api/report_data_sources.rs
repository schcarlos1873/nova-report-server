//! Fontes de dados de um relatório (equivalente a "Manage > Data sources" do SSRS):
//! associa cada alias `connectionRef` do `.nrep` a qualquer fonte cadastrada e testa a conexão.
//!
//! Sem associação, a execução resolve o alias pelo NOME da fonte (ver `execution::load_sources`).
//! Associações sobrevivem a novas versões do `.nrep`: aliases que saem do arquivo são ignorados.

use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::extract::{Path, State};
use nova_domain::report::ReportDefinition;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::data_sources::outcome_json;
use super::report_sources::{Declared, declared, needs_configuration};
use crate::auth::{AuthUser, perm};
use crate::error::{AppError, AppResult};
use crate::execution::{ResolvedBy, missing_source_message, open_source, pick};
use crate::state::AppState;
use crate::storage::models::DataSource;

fn source_ref(d: &DataSource) -> Value {
    json!({
        "id": d.id, "name": d.name, "provider": d.provider,
        "needs_configuration": needs_configuration(&d.profile),
    })
}

/// `.nrep` atual do relatório → aliases `connectionRef` (um por alias, com o provider declarado).
async fn declared_of(state: &AppState, report_id: Uuid) -> AppResult<Vec<Declared>> {
    let report = state.reports.get(report_id).await?.ok_or(AppError::NotFound("relatório"))?;
    let mut def = ReportDefinition::from_json(&report.content).map_err(AppError::internal)?;
    crate::engine::policy::require_managed_sources(&mut def);
    declared(&def)
}

/// Fontes necessárias para resolver `declared`: as associadas (por id) e, para os aliases sem
/// associação, as de mesmo nome.
async fn load_rows(
    state: &AppState,
    declared: &[Declared],
    bindings: &HashMap<String, Uuid>,
) -> AppResult<Vec<DataSource>> {
    let ids: Vec<Uuid> = declared.iter().filter_map(|d| bindings.get(&d.alias).copied()).collect();
    let names: Vec<String> =
        declared.iter().filter(|d| !bindings.contains_key(&d.alias)).map(|d| d.alias.clone()).collect();
    let mut rows = if ids.is_empty() { Vec::new() } else { state.data_sources.by_ids(&ids).await? };
    if !names.is_empty() {
        rows.extend(state.data_sources.by_names(&names).await?);
    }
    Ok(rows)
}

/// Fonte que o alias resolve hoje (associação ou nome), sem I/O.
fn resolve<'a>(alias: &str, bindings: &HashMap<String, Uuid>, rows: &'a [DataSource]) -> Option<(&'a DataSource, ResolvedBy)> {
    let bound = bindings.get(alias).and_then(|id| rows.iter().find(|r| r.id == *id));
    let named = rows.iter().find(|r| r.name == alias);
    pick(bound, named)
}

/// Itens da resposta: só aliases do `.nrep` atual.
pub(super) fn build_items(declared: &[Declared], bindings: &HashMap<String, Uuid>, rows: &[DataSource]) -> Vec<Value> {
    declared
        .iter()
        .map(|d| {
            let binding = bindings.get(&d.alias).and_then(|id| rows.iter().find(|r| r.id == *id));
            let resolved = resolve(&d.alias, bindings, rows);
            json!({
                "alias": d.alias,
                "provider": d.provider.id(),
                "binding": binding.map(source_ref),
                "resolved": resolved.map(|(r, _)| source_ref(r)),
                "resolved_by": resolved.map(|(_, by)| by),
            })
        })
        .collect()
}

async fn view(state: &AppState, user: &AuthUser, report_id: Uuid) -> AppResult<Value> {
    let declared = declared_of(state, report_id).await?;
    let bindings = state.bindings.for_report(report_id).await?;
    let rows = load_rows(state, &declared, &bindings).await?;
    let candidates = if user.has(perm::REPORTS_WRITE) {
        let all = state.data_sources.list().await?;
        Some(
            all.iter()
                .map(|d| {
                    json!({
                        "id": d.id, "name": d.name, "provider": d.provider, "description": d.description,
                        "needs_configuration": needs_configuration(&d.profile),
                    })
                })
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    Ok(json!({ "items": build_items(&declared, &bindings, &rows), "candidates": candidates }))
}

pub async fn get(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_READ)?;
    Ok(Json(view(&state, &user, id).await?))
}

#[derive(Deserialize)]
pub struct PutBindings {
    /// alias → id da fonte; `null` remove a associação (volta a resolver pelo nome).
    bindings: HashMap<String, Option<String>>,
}

/// Todo alias do pedido precisa ser `connectionRef` do `.nrep` atual; ids precisam ser UUIDs.
pub(super) fn validate_bindings(
    declared: &[Declared],
    requested: &HashMap<String, Option<String>>,
) -> AppResult<Vec<(String, Option<Uuid>)>> {
    let known: HashSet<&str> = declared.iter().map(|d| d.alias.as_str()).collect();
    let mut out = Vec::with_capacity(requested.len());
    for (alias, id) in requested {
        if !known.contains(alias.as_str()) {
            return Err(AppError::BadRequest(format!("alias '{alias}' não é uma fonte (connectionRef) do relatório")));
        }
        let id = id
            .as_deref()
            .map(|s| {
                Uuid::parse_str(s.trim())
                    .map_err(|_| AppError::BadRequest(format!("id de fonte inválido para o alias '{alias}'")))
            })
            .transpose()?;
        out.push((alias.clone(), id));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// Avisos (não bloqueiam): provider diferente do declarado e fonte ainda sem destino configurado.
pub(super) fn binding_warnings(declared: &[Declared], changes: &[(String, Option<Uuid>)], rows: &[DataSource]) -> Vec<String> {
    let mut out = Vec::new();
    for (alias, id) in changes {
        let (Some(id), Some(d)) = (id, declared.iter().find(|d| &d.alias == alias)) else { continue };
        let Some(row) = rows.iter().find(|r| r.id == *id) else { continue };
        if row.provider != d.provider.id() {
            out.push(format!(
                "alias '{alias}': a fonte '{}' usa o provider '{}', mas o relatório declara '{}'; a execução pode falhar",
                row.name,
                row.provider,
                d.provider.id()
            ));
        }
        if needs_configuration(&row.profile) {
            out.push(format!("alias '{alias}': a fonte '{}' ainda não está configurada (sem host, caminho ou connection string)", row.name));
        }
    }
    out
}

pub async fn put(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(req): Json<PutBindings>,
) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_WRITE)?;
    let declared = declared_of(&state, id).await?;
    let changes = validate_bindings(&declared, &req.bindings)?;

    let wanted: Vec<Uuid> = changes.iter().filter_map(|(_, id)| *id).collect();
    let found = if wanted.is_empty() { Vec::new() } else { state.data_sources.by_ids(&wanted).await? };
    if let Some(missing) = wanted.iter().find(|w| !found.iter().any(|r| r.id == **w)) {
        return Err(AppError::BadRequest(format!("fonte de dados {missing} não existe")));
    }
    let warnings = binding_warnings(&declared, &changes, &found);

    state.bindings.apply(id, &changes, user.id).await?;
    tracing::info!(
        actor = %user.id, report = %id, changed = changes.len(),
        removed = changes.iter().filter(|(_, s)| s.is_none()).count(), warnings = warnings.len(),
        "associações de fontes do relatório atualizadas"
    );
    let mut body = view(&state, &user, id).await?;
    body["warnings"] = json!(warnings);
    Ok(Json(body))
}

/// Testa a fonte que o alias resolve hoje. Alias fora do `.nrep` = 404; sem fonte = `ok: false`.
pub async fn test_alias(
    State(state): State<AppState>,
    user: AuthUser,
    Path((id, alias)): Path<(Uuid, String)>,
) -> AppResult<Json<Value>> {
    user.require(perm::REPORTS_WRITE)?;
    let declared = declared_of(&state, id).await?;
    if !declared.iter().any(|d| d.alias == alias) {
        return Err(AppError::NotFound("alias"));
    }
    let bindings = state.bindings.for_report(id).await?;
    let only: Vec<Declared> = declared.into_iter().filter(|d| d.alias == alias).collect();
    let rows = load_rows(&state, &only, &bindings).await?;
    let Some((row, by)) = resolve(&alias, &bindings, &rows) else {
        return Ok(Json(json!({ "ok": false, "elapsed_ms": 0, "message": missing_source_message(&alias) })));
    };
    let source = open_source(&state, row, &alias)?;
    let outcome = state.executor.test_connection(source.profile, source.secret).await?;
    tracing::info!(
        actor = %user.id, report = %id, alias = %alias, data_source = %row.id, resolved_by = ?by,
        ok = outcome.ok, elapsed_ms = outcome.elapsed_ms, "teste de conexão do alias"
    );
    Ok(Json(outcome_json(&outcome, None)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_domain::report::ProviderKind;
    use std::collections::BTreeMap;

    fn decl(alias: &str, provider: ProviderKind) -> Declared {
        Declared { alias: alias.into(), provider, options: BTreeMap::new() }
    }

    fn row(name: &str, provider: &str, profile: Value) -> DataSource {
        DataSource {
            id: Uuid::new_v4(),
            name: name.into(),
            provider: provider.into(),
            description: String::new(),
            profile,
            secret_nonce: None,
            secret_cipher: None,
            created_by: None,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        }
    }

    #[test]
    fn binding_alias_must_belong_to_current_nrep() {
        let d = [decl("Producao", ProviderKind::Mssql)];
        let id = Uuid::new_v4().to_string();
        let remove = HashMap::from([("Producao".to_string(), None)]);
        assert_eq!(validate_bindings(&d, &remove).unwrap(), vec![("Producao".to_string(), None)]);
        let bad = HashMap::from([("Outro".to_string(), Some(id.clone()))]);
        assert!(matches!(validate_bindings(&d, &bad), Err(AppError::BadRequest(m)) if m.contains("Outro")));
        let bad_id = HashMap::from([("Producao".to_string(), Some("nao-uuid".to_string()))]);
        assert!(matches!(validate_bindings(&d, &bad_id), Err(AppError::BadRequest(_))));
        let parsed = validate_bindings(&d, &HashMap::from([("Producao".to_string(), Some(id.clone()))])).unwrap();
        assert_eq!(parsed, vec![("Producao".to_string(), Some(Uuid::parse_str(&id).unwrap()))]);
    }

    #[test]
    fn items_prefer_binding_then_name_and_ignore_stale_bindings() {
        let d = [decl("Producao", ProviderKind::Mssql), decl("Vendas", ProviderKind::Postgres), decl("Falta", ProviderKind::Mssql)];
        let erp = row("ERP_PROD", "mssql", json!({ "host": "srv" }));
        let vendas = row("Vendas", "postgres", json!({ "host": "db" }));
        let shadow = row("Producao", "mssql", json!({ "host": "x" }));
        // 'Antigo' não está mais no .nrep: ignorado
        let bindings = HashMap::from([("Producao".to_string(), erp.id), ("Antigo".to_string(), vendas.id)]);
        let rows = [erp.clone(), vendas.clone(), shadow];
        let items = build_items(&d, &bindings, &rows);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0]["resolved_by"], "binding");
        assert_eq!(items[0]["binding"]["name"], "ERP_PROD");
        assert_eq!(items[0]["resolved"]["id"], json!(erp.id));
        assert_eq!(items[1]["resolved_by"], "name");
        assert!(items[1]["binding"].is_null());
        assert_eq!(items[1]["provider"], "postgres");
        assert!(items[2]["resolved"].is_null() && items[2]["resolved_by"].is_null());
        assert_eq!(items[0]["binding"]["needs_configuration"], false);
    }

    #[test]
    fn provider_mismatch_and_stub_produce_warnings() {
        let d = [decl("A", ProviderKind::Mssql), decl("B", ProviderKind::Mssql)];
        let pg = row("PG", "postgres", json!({ "host": "db" }));
        let stub = row("Esboco", "mssql", json!({}));
        let changes = vec![("A".to_string(), Some(pg.id)), ("B".to_string(), Some(stub.id)), ("A2".to_string(), None)];
        let w = binding_warnings(&d, &changes, &[pg, stub]);
        assert_eq!(w.len(), 2);
        assert!(w[0].contains("provider 'postgres'") && w[0].contains("'mssql'"));
        assert!(w[1].contains("não está configurada"));
        assert!(binding_warnings(&d, &[("A".into(), None)], &[]).is_empty());
    }
}
