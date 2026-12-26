//! NovaReport Server — catálogo, execução, agendamento e entrega de relatórios `.nrep`.
//! Arquitetura: `docs/ARCHITECTURE.md`. Contrato HTTP: `docs/API.md`.

pub mod api;
pub mod auth;
pub mod config;
pub mod crypto;
pub mod engine;
pub mod error;
pub mod execution;
pub mod scheduler;
pub mod state;
pub mod storage;

use crate::storage::users::NewUser;

/// Cria o administrador inicial se o banco não tiver nenhum usuário.
pub async fn bootstrap_admin(state: &state::AppState) -> Result<(), String> {
    if state.users.count().await.map_err(|e| e.to_string())? > 0 {
        return Ok(());
    }
    let Some((user, pass)) = state.config.bootstrap_admin.clone() else {
        tracing::warn!("nenhum usuário cadastrado: defina NOVA_ADMIN_USER e NOVA_ADMIN_PASSWORD para criar o administrador");
        return Ok(());
    };
    auth::password::validate_policy(&pass)?;
    let hash = tokio::task::spawn_blocking(move || auth::password::hash(&pass)).await.map_err(|e| e.to_string())??;
    state
        .users
        .create(NewUser {
            username: &user,
            display_name: "Administrador",
            email: None,
            password_hash: &hash,
            roles: &["admin".to_string()],
        })
        .await
        .map_err(|e| e.to_string())?;
    tracing::info!(username = %user, "administrador inicial criado (troque a senha e remova NOVA_ADMIN_PASSWORD do ambiente)");
    Ok(())
}
