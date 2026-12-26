//! Fontes de dados compartilhadas. O segredo (senha) é somente escrita: nunca volta na API.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use nova_domain::connection::ConnectionProfile;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::report_sources::TARGET_FIELDS;
use super::require_name;
use crate::auth::{AuthUser, perm};
use crate::engine::ConnectionTestOutcome;
use crate::error::{AppError, AppResult};
use crate::execution::open_source;
use crate::state::AppState;
use crate::storage::data_sources::SecretChange;
use crate::storage::models::DataSourceView;

/// Campos de `nova_domain::connection::ConnectionProfile` (camelCase). `alias` vem de `name`.
const PROFILE_FIELDS: &[&str] =
    &["alias", "provider", "host", "port", "database", "username", "path", "connectionString", "useTls", "options"];

/// `Password=`/`PWD=` com valor literal (o marcador `{PASSWORD}` é permitido).
fn contains_inline_password(cs: &str) -> bool {
    cs.split(';').any(|part| {
        let Some((k, v)) = part.split_once('=') else { return false };
        let k = k.trim().to_ascii_lowercase();
        (k == "password" || k == "pwd") && !v.trim().is_empty() && v.trim() != "{PASSWORD}"
    })
}

/// Valida o perfil contra o tipo do domínio e devolve (provider, perfil normalizado).
pub(super) fn validate_profile(name: &str, mut profile: Value) -> AppResult<(String, Value)> {
    let obj = profile.as_object_mut().ok_or_else(|| AppError::BadRequest("profile deve ser um objeto".into()))?;
    // O tipo do domínio ignora campos desconhecidos: sem esta checagem, `connection_string`
    // (snake_case) ou `password` seriam descartados em silêncio e escapariam das validações.
    if let Some(unknown) = obj.keys().find(|k| !PROFILE_FIELDS.contains(&k.as_str())) {
        return Err(AppError::BadRequest(format!(
            "campo desconhecido em profile: '{unknown}' (aceitos: {}; a senha vai no campo 'secret')",
            PROFILE_FIELDS.join(", ")
        )));
    }
    obj.insert("alias".into(), json!(name));
    let parsed: ConnectionProfile =
        serde_json::from_value(profile).map_err(|e| AppError::BadRequest(format!("profile inválido: {e}")))?;
    if parsed.connection_string.as_deref().is_some_and(contains_inline_password) {
        return Err(AppError::BadRequest(
            "connectionString não deve conter senha; use o marcador {PASSWORD} e o campo secret".into(),
        ));
    }
    let provider = parsed.provider.id().to_string();
    Ok((provider, serde_json::to_value(parsed).map_err(AppError::internal)?))
}

pub async fn list(State(state): State<AppState>, user: AuthUser) -> AppResult<Json<Value>> {
    user.require(perm::DATASOURCES_READ)?;
    let items: Vec<DataSourceView> = state.data_sources.list().await?.into_iter().map(Into::into).collect();
    Ok(Json(json!(items)))
}

pub async fn get(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    user.require(perm::DATASOURCES_READ)?;
    let d = state.data_sources.get(id).await?.ok_or(AppError::NotFound("fonte de dados"))?;
    Ok(Json(json!(DataSourceView::from(d))))
}

#[derive(Deserialize)]
pub struct CreateDataSource {
    /// Alias usado em `connectionRef` no `.nrep`.
    name: String,
    #[serde(default)]
    description: String,
    /// `ConnectionProfile` do nova-report (provider, host, port, database, username, path...).
    profile: Value,
    secret: Option<String>,
}

pub async fn create(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<CreateDataSource>,
) -> AppResult<(StatusCode, Json<Value>)> {
    user.require(perm::DATASOURCES_WRITE)?;
    let name = require_name(&req.name, "name")?;
    let (provider, profile) = validate_profile(&name, req.profile)?;
    let id = Uuid::new_v4();
    let sealed = match req.secret.filter(|s| !s.is_empty()) {
        Some(s) => Some(state.secrets.seal(id, &s).map_err(AppError::internal)?),
        None => None,
    };
    let d = state
        .data_sources
        .create(id, &name, &provider, req.description.trim(), &profile, sealed, user.id)
        .await?;
    tracing::info!(actor = %user.id, data_source = %d.id, "fonte de dados criada");
    Ok((StatusCode::CREATED, Json(json!(DataSourceView::from(d)))))
}

#[derive(Deserialize)]
pub struct UpdateDataSource {
    description: Option<String>,
    profile: Option<Value>,
    /// Ausente = mantém; string = substitui; `""` ou `null` com `clear_secret` = remove.
    secret: Option<String>,
    #[serde(default)]
    clear_secret: bool,
}

/// O nome (alias) é imutável: renomear quebraria os `.nrep` publicados que o referenciam.
pub async fn update(
    State(state): State<AppState>,
    user: AuthUser,
    Path(id): Path<Uuid>,
    Json(req): Json<UpdateDataSource>,
) -> AppResult<Json<Value>> {
    user.require(perm::DATASOURCES_WRITE)?;
    let current = state.data_sources.get(id).await?.ok_or(AppError::NotFound("fonte de dados"))?;
    let validated = req.profile.map(|p| validate_profile(&current.name, p)).transpose()?;
    let secret = match (req.secret.filter(|s| !s.is_empty()), req.clear_secret) {
        (Some(s), _) => SecretChange::Set(state.secrets.seal(id, &s).map_err(AppError::internal)?),
        (None, true) => SecretChange::Clear,
        (None, false) => SecretChange::Keep,
    };
    let d = state
        .data_sources
        .update(
            id,
            req.description.as_deref().map(str::trim),
            validated.as_ref().map(|(p, _)| p.as_str()),
            validated.as_ref().map(|(_, v)| v),
            secret,
        )
        .await?
        .ok_or(AppError::NotFound("fonte de dados"))?;
    tracing::info!(actor = %user.id, data_source = %id, "fonte de dados atualizada");
    Ok(Json(json!(DataSourceView::from(d))))
}

pub async fn delete(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<StatusCode> {
    user.require(perm::DATASOURCES_WRITE)?;
    let in_use = state.bindings.reports_using(id).await?;
    if in_use > 0 {
        return Err(AppError::Conflict(format!("fonte em uso por {in_use} relatório(s)")));
    }
    if !state.data_sources.delete(id).await? {
        return Err(AppError::NotFound("fonte de dados"));
    }
    tracing::info!(actor = %user.id, data_source = %id, "fonte de dados excluída");
    Ok(StatusCode::NO_CONTENT)
}

/// Corpo comum dos testes de conexão. `detail` (latência do driver em ms) só existe em caso de sucesso.
pub(super) fn outcome_json(o: &ConnectionTestOutcome, note: Option<&str>) -> Value {
    let message = match note {
        Some(n) => format!("{} {n}", o.message),
        None => o.message.clone(),
    };
    let mut body = json!({ "ok": o.ok, "elapsed_ms": o.elapsed_ms, "message": message });
    if o.ok {
        body["detail"] = json!(o.detail);
    }
    body
}

/// Testa a fonte salva, com o segredo decifrado.
pub async fn test_saved(State(state): State<AppState>, user: AuthUser, Path(id): Path<Uuid>) -> AppResult<Json<Value>> {
    user.require(perm::DATASOURCES_READ)?;
    let row = state.data_sources.get(id).await?.ok_or(AppError::NotFound("fonte de dados"))?;
    let source = open_source(&state, &row, &row.name)?;
    let outcome = state.executor.test_connection(source.profile, source.secret).await?;
    tracing::info!(
        actor = %user.id, data_source = %id, provider = %row.provider, ok = outcome.ok,
        elapsed_ms = outcome.elapsed_ms, "teste de conexão da fonte salva"
    );
    Ok(Json(outcome_json(&outcome, None)))
}

#[derive(Deserialize)]
pub struct TestDraft {
    /// Fonte salva que está sendo editada (habilita reaproveitar a senha salva).
    id: Option<Uuid>,
    name: Option<String>,
    profile: Value,
    secret: Option<String>,
}

/// O que fazer com a senha ao testar valores de formulário.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SecretPlan {
    /// Senha digitada no formulário.
    Given(String),
    /// Reaproveita a senha salva (destino inalterado).
    Saved,
    /// Havia senha salva, mas o destino mudou: testa sem senha e avisa.
    DroppedTargetChanged,
    /// Sem senha.
    Nothing,
}

fn norm(v: Option<&Value>) -> Option<Value> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.trim()).filter(|t| !t.is_empty()).map(|t| json!(t)),
        Some(other) => Some(other.clone()),
    }
}

/// Destino igual (campos de [`TARGET_FIELDS`], ignorando espaços e vazio = ausente).
pub(super) fn same_target(saved: &Value, new: &Value) -> bool {
    TARGET_FIELDS.iter().all(|k| norm(saved.get(k)) == norm(new.get(k)))
}

/// Regra de segurança: a senha salva nunca é enviada a um destino diferente do salvo
/// (senão um editor de fontes a extrairia apontando o teste para um servidor próprio).
pub(super) fn plan_secret(given: Option<&str>, saved: Option<(&Value, bool)>, new: &Value) -> SecretPlan {
    if let Some(s) = given.filter(|s| !s.is_empty()) {
        return SecretPlan::Given(s.to_string());
    }
    match saved {
        Some((profile, true)) if same_target(profile, new) => SecretPlan::Saved,
        Some((_, true)) => SecretPlan::DroppedTargetChanged,
        _ => SecretPlan::Nothing,
    }
}

/// Testa os valores do formulário antes de salvar.
pub async fn test_draft(
    State(state): State<AppState>,
    user: AuthUser,
    Json(req): Json<TestDraft>,
) -> AppResult<Json<Value>> {
    user.require(perm::DATASOURCES_WRITE)?;
    let saved = match req.id {
        Some(id) => Some(state.data_sources.get(id).await?.ok_or(AppError::NotFound("fonte de dados"))?),
        None => None,
    };
    let name = match (&req.name, &saved) {
        (Some(n), _) => require_name(n, "name")?,
        (None, Some(s)) => s.name.clone(),
        (None, None) => "teste".to_string(),
    };
    let (provider, profile_value) = validate_profile(&name, req.profile)?;
    let profile: ConnectionProfile = serde_json::from_value(profile_value.clone()).map_err(AppError::internal)?;

    let saved_profile = saved
        .as_ref()
        .map(|s| serde_json::from_value::<ConnectionProfile>(s.profile.clone()).and_then(serde_json::to_value))
        .transpose()
        .map_err(AppError::internal)?;
    let plan = plan_secret(
        req.secret.as_deref(),
        saved.as_ref().zip(saved_profile.as_ref()).map(|(s, p)| (p, s.secret_cipher.is_some())),
        &profile_value,
    );
    let (secret, note) = match plan {
        SecretPlan::Given(s) => (Some(s), None),
        SecretPlan::Saved => {
            let row = saved.as_ref().expect("Saved implica fonte salva");
            (open_source(&state, row, &row.name)?.secret, None)
        }
        SecretPlan::DroppedTargetChanged => (
            None,
            Some("A senha salva não foi usada porque o destino da conexão mudou; informe a senha para testar."),
        ),
        SecretPlan::Nothing => (None, None),
    };
    let outcome = state.executor.test_connection(profile, secret).await?;
    tracing::info!(
        actor = %user.id, data_source = ?req.id, provider = %provider, ok = outcome.ok,
        elapsed_ms = outcome.elapsed_ms, saved_secret_dropped = note.is_some(), "teste de conexão (formulário)"
    );
    Ok(Json(outcome_json(&outcome, note)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(v: Value) -> Value {
        v
    }

    #[test]
    fn saved_secret_is_reused_only_when_target_is_unchanged() {
        let saved = p(json!({ "alias": "X", "provider": "mssql", "host": "srv", "port": 1433, "username": "rpt", "database": "A" }));
        let same_but_db = p(json!({ "provider": "mssql", "host": " srv ", "port": 1433, "username": "rpt", "database": "B", "useTls": true }));
        assert_eq!(plan_secret(None, Some((&saved, true)), &same_but_db), SecretPlan::Saved);
        assert_eq!(plan_secret(Some(""), Some((&saved, true)), &same_but_db), SecretPlan::Saved);
        // vazio = ausente
        let blank_path = p(json!({ "provider": "mssql", "host": "srv", "port": 1433, "username": "rpt", "path": "" }));
        assert_eq!(plan_secret(None, Some((&saved, true)), &blank_path), SecretPlan::Saved);

        for changed in [
            json!({ "provider": "mssql", "host": "outro", "port": 1433, "username": "rpt" }),
            json!({ "provider": "mssql", "host": "srv", "port": 1434, "username": "rpt" }),
            json!({ "provider": "mssql", "host": "srv", "port": 1433, "username": "admin" }),
            json!({ "provider": "postgres", "host": "srv", "port": 1433, "username": "rpt" }),
            json!({ "provider": "mssql", "host": "srv", "port": 1433, "username": "rpt", "path": "/x" }),
            json!({ "provider": "mssql", "host": "srv", "port": 1433, "username": "rpt", "connectionString": "Server=evil;Password={PASSWORD}" }),
        ] {
            assert_eq!(plan_secret(None, Some((&saved, true)), &changed), SecretPlan::DroppedTargetChanged, "{changed}");
        }
    }

    #[test]
    fn secret_plan_without_saved_secret_or_with_typed_password() {
        let saved = p(json!({ "provider": "mssql", "host": "srv" }));
        let other = p(json!({ "provider": "mssql", "host": "outro" }));
        // digitada sempre vale, mesmo com destino alterado
        assert_eq!(plan_secret(Some("s3"), Some((&saved, true)), &other), SecretPlan::Given("s3".into()));
        // sem senha salva não há o que reaproveitar nem avisar
        assert_eq!(plan_secret(None, Some((&saved, false)), &other), SecretPlan::Nothing);
        // fonte nova (sem id)
        assert_eq!(plan_secret(None, None, &other), SecretPlan::Nothing);
    }

    #[test]
    fn outcome_body_shape() {
        let ok = ConnectionTestOutcome { ok: true, elapsed_ms: 12, message: "Conexão bem-sucedida".into(), detail: Some(7) };
        assert_eq!(outcome_json(&ok, None), json!({ "ok": true, "elapsed_ms": 12, "message": "Conexão bem-sucedida", "detail": 7 }));
        let fail = ConnectionTestOutcome { ok: false, elapsed_ms: 30000, message: "falhou".into(), detail: None };
        let v = outcome_json(&fail, Some("Aviso."));
        assert_eq!(v, json!({ "ok": false, "elapsed_ms": 30000, "message": "falhou Aviso." }));
    }

    #[test]
    fn detects_inline_passwords() {
        assert!(contains_inline_password("Server=a;Password=123"));
        assert!(contains_inline_password("DSN=x; pwd = abc ;"));
        assert!(!contains_inline_password("Server=a;Password={PASSWORD}"));
        assert!(!contains_inline_password("Server=a;User=b"));
    }

    #[test]
    fn rejects_unknown_profile_fields() {
        let err = validate_profile("X", json!({ "provider": "postgres", "connection_string": "Password=1" }));
        assert!(matches!(err, Err(AppError::BadRequest(m)) if m.contains("connection_string")));
        assert!(validate_profile("X", json!({ "provider": "postgres", "password": "1" })).is_err());
        let (provider, v) = validate_profile("X", json!({ "provider": "postgres", "host": "db", "port": 5432 })).unwrap();
        assert_eq!(provider, "postgres");
        assert_eq!(v["alias"], "X");
    }
}
