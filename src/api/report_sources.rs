//! Fontes de dados declaradas no `.nrep` (`connectionRef`) sincronizadas na publicação.
//!
//! O `.nrep` traz só alias, provider e `options` não sensíveis; host/banco/usuário/senha ficam
//! fora do arquivo. Por isso:
//! - fonte inexistente vira um **esboço** (alias + provider + options), sem senha, para o admin completar;
//! - fonte existente com diferença exige decisão explícita (`overwrite` ou `keep`): sem decisão, 409;
//! - `overwrite` **mescla**: só os campos preenchidos no `.nrep` substituem os atuais. A senha é
//!   apagada se o destino da conexão mudar (provider, host, porta, usuário ou caminho), para que não
//!   seja enviada a outro servidor.
//!
//! Criar/alterar fonte exige `datasources.write`. Sem ela, a publicação segue e as fontes são só
//! relatadas em `warnings` (nada de escalada de privilégio pela publicação de relatório).
//! Fontes sem `connectionRef` (inline) usam o próprio `id` como alias (`policy::require_managed_sources`)
//! e são cadastradas/associadas como as demais.

use std::collections::{BTreeMap, HashMap};

use nova_domain::connection::ConnectionProfile;
use nova_domain::report::{ProviderKind, ReportDefinition};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::auth::{AuthUser, perm};
use crate::error::{AppError, AppResult};
use crate::state::AppState;
use crate::storage::data_sources::SecretChange;
use crate::storage::models::DataSource;

/// Decisão do usuário para uma fonte que já existe e difere do `.nrep`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Overwrite,
    Keep,
}

pub type Decisions = HashMap<String, Decision>;

/// Fonte `connectionRef` como declarada no `.nrep` (uma por alias).
#[derive(Debug, Clone, PartialEq)]
pub struct Declared {
    pub alias: String,
    pub provider: ProviderKind,
    pub options: BTreeMap<String, String>,
}

/// Opções que parecem segredo: nunca vão para o perfil (o `.nrep` não deveria tê-las).
fn is_sensitive(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    ["password", "pwd", "secret", "token", "connectionstring", "apikey", "api_key"].iter().any(|s| k.contains(s))
}

/// Fontes `connectionRef` do relatório, uma por alias. Mesmo alias com providers diferentes = erro.
pub fn declared(def: &ReportDefinition) -> AppResult<Vec<Declared>> {
    let mut out: Vec<Declared> = Vec::new();
    for ds in &def.data_sources {
        let Some(alias) = ds.connection_ref.as_deref().map(str::trim).filter(|a| !a.is_empty()) else { continue };
        let options: BTreeMap<String, String> = ds
            .options
            .iter()
            .filter(|(k, v)| !v.trim().is_empty() && !is_sensitive(k))
            .map(|(k, v)| (k.clone(), v.trim().to_string()))
            .collect();
        match out.iter_mut().find(|d| d.alias == alias) {
            Some(d) if d.provider != ds.provider => {
                return Err(AppError::BadRequest(format!(
                    "a fonte '{alias}' é declarada com providers diferentes ('{}' e '{}')",
                    d.provider.id(),
                    ds.provider.id()
                )));
            }
            Some(d) => {
                for (k, v) in options {
                    d.options.entry(k).or_insert(v);
                }
            }
            None => out.push(Declared { alias: alias.to_string(), provider: ds.provider, options }),
        }
    }
    Ok(out)
}

/// Perfil proposto pelo `.nrep`: campos conhecidos saem de `options`; o resto fica em `options`.
pub fn proposed_profile(d: &Declared) -> ConnectionProfile {
    let mut p = ConnectionProfile {
        alias: d.alias.clone(),
        provider: d.provider,
        host: None,
        port: None,
        database: None,
        username: None,
        path: None,
        connection_string: None,
        use_tls: false,
        options: BTreeMap::new(),
    };
    for (k, v) in &d.options {
        match k.as_str() {
            "host" => p.host = Some(v.clone()),
            "port" if v.parse::<u16>().is_ok() => p.port = v.parse().ok(),
            "database" => p.database = Some(v.clone()),
            "username" => p.username = Some(v.clone()),
            "path" => p.path = Some(v.clone()),
            "useTls" => p.use_tls = v == "true",
            _ => {
                p.options.insert(k.clone(), v.clone());
            }
        }
    }
    p
}

/// Resultado da mescla de uma fonte existente com o `.nrep`.
#[derive(Debug, Clone)]
pub struct Merge {
    pub profile: ConnectionProfile,
    /// Campos alterados (`host`, `options.timeout`...). Vazio = nada muda.
    pub changes: Vec<String>,
    pub clears_secret: bool,
}

/// Campos que definem o destino da conexão: se mudarem, a senha atual não pode ser reaproveitada.
/// `connectionString` entra porque pode apontar para outro servidor (o `.nrep` nunca a traz, então
/// não afeta a mescla da publicação; vale para o teste de conexão antes de salvar).
pub const TARGET_FIELDS: &[&str] = &["provider", "host", "port", "username", "path", "connectionString"];

pub fn merge(current: &ConnectionProfile, d: &Declared) -> Merge {
    let new = proposed_profile(d);
    let mut p = current.clone();
    let mut changes = Vec::new();
    macro_rules! take {
        ($field:ident, $name:literal) => {
            if new.$field.is_some() && new.$field != p.$field {
                p.$field = new.$field.clone();
                changes.push($name.to_string());
            }
        };
    }
    if new.provider != p.provider {
        p.provider = new.provider;
        changes.push("provider".into());
    }
    take!(host, "host");
    take!(port, "port");
    take!(database, "database");
    take!(username, "username");
    take!(path, "path");
    if d.options.contains_key("useTls") && new.use_tls != p.use_tls {
        p.use_tls = new.use_tls;
        changes.push("useTls".into());
    }
    for (k, v) in &new.options {
        if p.options.get(k) != Some(v) {
            p.options.insert(k.clone(), v.clone());
            changes.push(format!("options.{k}"));
        }
    }
    let clears_secret = changes.iter().any(|c| TARGET_FIELDS.contains(&c.as_str()));
    Merge { profile: p, changes, clears_secret }
}

/// Sem destino definido (host, caminho ou connection string): esboço ainda não configurado.
pub fn needs_configuration(profile: &Value) -> bool {
    let filled = |k: &str| profile.get(k).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty());
    !(filled("host") || filled("path") || filled("connectionString"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Não cadastrada: será criada como esboço.
    Missing,
    /// Cadastrada e nada do `.nrep` a altera.
    Unchanged,
    /// Cadastrada e diferente: exige decisão.
    Conflict,
}

/// Item do plano devolvido em `POST /reports/analyze` e nos 409.
#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub name: String,
    pub provider: String,
    pub status: Status,
    pub changes: Vec<String>,
    pub clears_secret: bool,
    pub has_secret: bool,
    /// Perfil atual (sem segredo), se existir.
    pub current: Option<Value>,
    /// Perfil que ficará gravado se a fonte for criada ou sobrescrita.
    pub proposed: Value,
    #[serde(skip)]
    existing_id: Option<Uuid>,
    #[serde(skip)]
    merged: Option<ConnectionProfile>,
}

fn to_value(p: &ConnectionProfile) -> AppResult<Value> {
    serde_json::to_value(p).map_err(AppError::internal)
}

/// Compara o `.nrep` com o cadastro (uma consulta) e monta o plano.
pub async fn plan(state: &AppState, def: &ReportDefinition) -> AppResult<Vec<Plan>> {
    let declared = declared(def)?;
    let names: Vec<String> = declared.iter().map(|d| d.alias.clone()).collect();
    let rows = state.data_sources.by_names(&names).await?;
    declared.iter().map(|d| plan_one(d, rows.iter().find(|r| r.name == d.alias))).collect()
}

fn plan_one(d: &Declared, row: Option<&DataSource>) -> AppResult<Plan> {
    let Some(row) = row else {
        return Ok(Plan {
            name: d.alias.clone(),
            provider: d.provider.id().into(),
            status: Status::Missing,
            changes: Vec::new(),
            clears_secret: false,
            has_secret: false,
            current: None,
            proposed: to_value(&proposed_profile(d))?,
            existing_id: None,
            merged: None,
        });
    };
    let mut current: ConnectionProfile = serde_json::from_value(row.profile.clone()).map_err(AppError::internal)?;
    current.alias = row.name.clone();
    let m = merge(&current, d);
    let has_secret = row.secret_cipher.is_some();
    Ok(Plan {
        name: d.alias.clone(),
        provider: d.provider.id().into(),
        status: if m.changes.is_empty() { Status::Unchanged } else { Status::Conflict },
        clears_secret: m.clears_secret && has_secret,
        has_secret,
        current: Some(to_value(&current)?),
        proposed: to_value(&m.profile)?,
        changes: m.changes,
        existing_id: Some(row.id),
        merged: Some(m.profile),
    })
}

/// Ação decidida para uma fonte (validada antes de gravar o relatório).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Create,
    Overwrite,
    Keep,
    Unchanged,
    /// Não cadastrada e o usuário não pode criar.
    Skip,
}

pub struct Resolved {
    plan: Plan,
    action: Action,
}

/// Decide a ação de cada fonte. Conflito sem decisão (para quem pode decidir) = 409.
pub fn resolve(plans: Vec<Plan>, decisions: &Decisions, user: &AuthUser) -> AppResult<(Vec<Resolved>, Vec<Value>)> {
    let can_write = user.has(perm::DATASOURCES_WRITE);
    let mut warnings = Vec::new();
    let mut pending = Vec::new();
    let mut out = Vec::with_capacity(plans.len());
    for plan in plans {
        let decision = decisions.get(&plan.name).copied();
        let action = match (plan.status, can_write, decision) {
            (Status::Unchanged, ..) => Action::Unchanged,
            (Status::Missing, true, _) => Action::Create,
            (Status::Missing, false, _) => {
                warnings.push(warning(&plan.name, "fonte de dados não cadastrada no servidor; peça a um administrador para cadastrá-la"));
                Action::Skip
            }
            (Status::Conflict, false, Some(Decision::Overwrite)) => return Err(AppError::Forbidden),
            (Status::Conflict, false, _) => {
                warnings.push(warning(&plan.name, "a fonte cadastrada difere do .nrep e foi mantida (sobrescrever exige datasources.write)"));
                Action::Keep
            }
            (Status::Conflict, true, None) => {
                pending.push(serde_json::to_value(&plan).map_err(AppError::internal)?);
                continue;
            }
            (Status::Conflict, true, Some(Decision::Overwrite)) => Action::Overwrite,
            (Status::Conflict, true, Some(Decision::Keep)) => Action::Keep,
        };
        if action == Action::Keep && plan.changes.iter().any(|c| c == "provider") {
            warnings.push(warning(&plan.name, "a fonte cadastrada usa outro provider; o relatório falhará na execução"));
        }
        out.push(Resolved { plan, action });
    }
    if !pending.is_empty() {
        return Err(AppError::DataSourceConflict(pending));
    }
    Ok((out, warnings))
}

fn warning(name: &str, message: &str) -> Value {
    json!({ "severity": "warning", "path": format!("dataSources[{name}]"), "message": message, "code": "data_source" })
}

/// Aplica as ações depois que o relatório foi gravado. Falha numa fonte não desfaz o relatório:
/// vira aviso (o relatório já valia antes; a fonte pode ser ajustada na tela de fontes).
pub async fn apply(state: &AppState, items: Vec<Resolved>, user: &AuthUser, report_name: &str) -> (Vec<Value>, Vec<Value>) {
    let mut summary = Vec::with_capacity(items.len());
    let mut warnings = Vec::new();
    for Resolved { plan, action } in items {
        let result: AppResult<bool> = match action {
            Action::Create => create_stub(state, &plan, user, report_name).await.map(|_| false),
            Action::Overwrite => overwrite(state, &plan, user).await,
            Action::Keep | Action::Unchanged | Action::Skip => Ok(false),
        };
        let needs_config = needs_configuration(&plan.proposed) && matches!(action, Action::Create | Action::Overwrite);
        match result {
            Ok(secret_cleared) => {
                if needs_config || secret_cleared {
                    warnings.push(warning(
                        &plan.name,
                        if secret_cleared {
                            "o destino da conexão mudou e a senha foi removida; recadastre-a em Fontes de dados"
                        } else {
                            "fonte criada como esboço: complete host, banco, usuário e senha em Fontes de dados"
                        },
                    ));
                }
                summary.push(json!({ "name": plan.name, "action": action, "secret_cleared": secret_cleared, "needs_configuration": needs_config }));
            }
            Err(e) => {
                tracing::warn!(actor = %user.id, data_source = %plan.name, error = %e, "falha ao sincronizar fonte de dados");
                warnings.push(warning(&plan.name, &format!("não foi possível {} a fonte: {e}", if action == Action::Create { "criar" } else { "atualizar" })));
                summary.push(json!({ "name": plan.name, "action": "failed" }));
            }
        }
    }
    (summary, warnings)
}

async fn create_stub(state: &AppState, plan: &Plan, user: &AuthUser, report_name: &str) -> AppResult<()> {
    let (provider, profile) = super::data_sources::validate_profile(&plan.name, plan.proposed.clone())?;
    let description = format!("Criada automaticamente na publicação de '{report_name}'.");
    let d = state.data_sources.create(Uuid::new_v4(), &plan.name, &provider, &description, &profile, None, user.id).await?;
    tracing::info!(actor = %user.id, data_source = %d.id, name = %d.name, "fonte de dados criada (esboço) na publicação");
    Ok(())
}

/// Devolve se a senha foi apagada.
async fn overwrite(state: &AppState, plan: &Plan, user: &AuthUser) -> AppResult<bool> {
    let (Some(id), Some(merged)) = (plan.existing_id, &plan.merged) else { return Ok(false) };
    let (provider, profile) = super::data_sources::validate_profile(&plan.name, to_value(merged)?)?;
    let clear = plan.clears_secret;
    state
        .data_sources
        .update(id, None, Some(&provider), Some(&profile), if clear { SecretChange::Clear } else { SecretChange::Keep })
        .await?
        .ok_or(AppError::NotFound("fonte de dados"))?;
    tracing::info!(actor = %user.id, data_source = %id, changes = ?plan.changes, secret_cleared = clear, "fonte de dados sobrescrita na publicação");
    Ok(clear)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn def(ds: Value) -> ReportDefinition {
        let text = json!({ "meta": { "title": "t" }, "dataSources": ds, "bands": [] });
        ReportDefinition::from_json(&text.to_string()).unwrap()
    }

    fn user(perms: &[&str]) -> AuthUser {
        AuthUser { id: Uuid::nil(), username: "u".into(), permissions: perms.iter().map(|s| s.to_string()).collect::<HashSet<_>>() }
    }

    fn profile(v: Value) -> ConnectionProfile {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn declared_dedupes_ignores_inline_empty_and_sensitive_options() {
        let d = def(json!([
            { "id": "a", "provider": "mssql", "connectionRef": "dbmes", "options": { "path": "", "host": "srv", "password": "x" } },
            { "id": "b", "provider": "mssql", "connectionRef": "dbmes", "options": { "database": "MES" } },
            { "id": "c", "provider": "sqlite", "options": { "path": "vendas.db" } }
        ]));
        let v = declared(&d).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].options, BTreeMap::from([("host".into(), "srv".into()), ("database".into(), "MES".into())]));
    }

    #[test]
    fn same_alias_with_different_providers_is_rejected() {
        let d = def(json!([
            { "id": "a", "provider": "mssql", "connectionRef": "x" },
            { "id": "b", "provider": "postgres", "connectionRef": "x" }
        ]));
        assert!(matches!(declared(&d), Err(AppError::BadRequest(_))));
    }

    #[test]
    fn stub_from_real_nrep_needs_configuration() {
        let d = &declared(&def(json!([{ "id": "Db", "provider": "mssql", "connectionRef": "dbmesqas", "options": { "path": "" } }]))).unwrap()[0];
        let p = serde_json::to_value(proposed_profile(d)).unwrap();
        assert_eq!(p["provider"], "mssql");
        assert!(needs_configuration(&p));
        assert!(!needs_configuration(&json!({ "host": "srv" })));
    }

    #[test]
    fn merge_keeps_unspecified_fields_and_secret_when_target_is_same() {
        let current = profile(json!({ "alias": "x", "provider": "mssql", "host": "srv", "database": "MES", "username": "rpt" }));
        let nothing = Declared { alias: "x".into(), provider: ProviderKind::Mssql, options: BTreeMap::new() };
        let m = merge(&current, &nothing);
        assert!(m.changes.is_empty() && !m.clears_secret);
        assert_eq!(m.profile, current);

        let db = Declared { options: BTreeMap::from([("database".into(), "MES2".into())]), ..nothing.clone() };
        let m = merge(&current, &db);
        assert_eq!(m.changes, vec!["database"]);
        assert!(!m.clears_secret);
        assert_eq!(m.profile.host.as_deref(), Some("srv"));

        let host = Declared { options: BTreeMap::from([("host".into(), "outro".into())]), ..nothing.clone() };
        assert!(merge(&current, &host).clears_secret);
        let prov = Declared { provider: ProviderKind::Postgres, ..nothing };
        assert!(merge(&current, &prov).clears_secret);
    }

    fn plans() -> Vec<Plan> {
        let d = |alias: &str, opts: &[(&str, &str)]| Declared {
            alias: alias.into(),
            provider: ProviderKind::Mssql,
            options: opts.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
        };
        let row = |name: &str| DataSource {
            id: Uuid::new_v4(),
            name: name.into(),
            provider: "mssql".into(),
            description: String::new(),
            profile: json!({ "alias": name, "provider": "mssql", "host": "srv" }),
            secret_nonce: Some(vec![1]),
            secret_cipher: Some(vec![1]),
            created_by: None,
            created_at: chrono::Utc::now(),
            updated_at: chrono::Utc::now(),
        };
        vec![
            plan_one(&d("nova", &[]), None).unwrap(),
            plan_one(&d("igual", &[]), Some(&row("igual"))).unwrap(),
            plan_one(&d("difere", &[("host", "outro")]), Some(&row("difere"))).unwrap(),
        ]
    }

    #[test]
    fn plan_statuses() {
        let p = plans();
        assert_eq!(p.iter().map(|p| p.status).collect::<Vec<_>>(), vec![Status::Missing, Status::Unchanged, Status::Conflict]);
        assert!(p[2].clears_secret);
    }

    #[test]
    fn conflict_without_decision_is_409_for_admins() {
        let admin = user(&[perm::DATASOURCES_WRITE]);
        let err = resolve(plans(), &Decisions::new(), &admin).err().unwrap();
        assert!(matches!(err, AppError::DataSourceConflict(ref c) if c.len() == 1 && c[0]["name"] == "difere"));

        let decisions = Decisions::from([("difere".to_string(), Decision::Overwrite)]);
        let (r, w) = resolve(plans(), &decisions, &admin).unwrap();
        assert_eq!(r.iter().map(|r| r.action).collect::<Vec<_>>(), vec![Action::Create, Action::Unchanged, Action::Overwrite]);
        assert!(w.is_empty());
    }

    #[test]
    fn publisher_without_permission_never_writes_sources() {
        let publisher = user(&[perm::REPORTS_WRITE, perm::DATASOURCES_READ]);
        let (r, w) = resolve(plans(), &Decisions::new(), &publisher).unwrap();
        assert_eq!(r.iter().map(|r| r.action).collect::<Vec<_>>(), vec![Action::Skip, Action::Unchanged, Action::Keep]);
        assert_eq!(w.len(), 2);
        let overwrite = Decisions::from([("difere".to_string(), Decision::Overwrite)]);
        assert!(matches!(resolve(plans(), &overwrite, &publisher), Err(AppError::Forbidden)));
    }
}
