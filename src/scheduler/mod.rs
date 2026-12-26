//! Agendador de assinaturas.
//!
//! A cada `NOVA_SCHEDULER_INTERVAL_SECS` reserva as assinaturas vencidas (`FOR UPDATE SKIP LOCKED`),
//! avança o `next_run_at` na mesma transação e executa fora dela. Seguro com várias instâncias.
//! Semântica at-most-once: se o processo cair no meio, a ocorrência é perdida (registrada como
//! `running` órfã no log) e a próxima ocorrência segue normalmente. Não há recuperação de
//! ocorrências perdidas enquanto o servidor estava parado (sem "catch-up" em massa).

pub mod delivery;
pub mod schedule;

use std::time::Duration;

use tokio::sync::watch;

use crate::auth::perm;
use crate::engine::OutputFormat;
use crate::execution::{ExecutionRequest, execute};
use crate::state::AppState;
use crate::storage::models::Subscription;

const BATCH: i64 = 10;

pub async fn run(state: AppState, mut shutdown: watch::Receiver<bool>) {
    let interval = state.config.scheduler_interval;
    tracing::info!(interval_secs = interval.as_secs(), "agendador iniciado");
    loop {
        if let Err(e) = tick(&state).await {
            tracing::error!(error = %e, "falha no ciclo do agendador");
        }
        tokio::select! {
            _ = tokio::time::sleep(interval) => {}
            _ = shutdown.changed() => break,
        }
    }
    tracing::info!("agendador encerrado");
}

async fn tick(state: &AppState) -> Result<(), sqlx::Error> {
    let now = chrono::Utc::now();
    let due = state
        .subscriptions
        .claim_due(BATCH, |s| match schedule::next_after(&s.cron_expression, &s.timezone, now) {
            Ok(next) => next,
            Err(e) => {
                tracing::warn!(subscription = %s.id, error = %e, "cron inválido: assinatura desativada");
                None
            }
        })
        .await?;
    for sub in due {
        let st = state.clone();
        // Cada assinatura em sua própria tarefa; a concorrência real é limitada pelo semáforo do executor.
        tokio::spawn(async move {
            let (status, error) = match run_one(&st, &sub).await {
                Ok(info) => {
                    tracing::info!(subscription = %sub.id, %info, "assinatura entregue");
                    ("succeeded", None)
                }
                Err(e) => {
                    tracing::warn!(subscription = %sub.id, error = %e, "assinatura falhou");
                    ("failed", Some(e))
                }
            };
            if let Err(e) = st.subscriptions.record_run(sub.id, status, error.as_deref()).await {
                tracing::error!(subscription = %sub.id, error = %e, "falha ao registrar resultado");
            }
        });
    }
    Ok(())
}

async fn run_one(state: &AppState, sub: &Subscription) -> Result<String, String> {
    // Executa com a identidade do dono: se ele perdeu acesso, a assinatura para de entregar.
    let owner = state.users.get(sub.owner_id).await.map_err(|e| e.to_string())?.ok_or("dono não existe")?;
    if !owner.is_active {
        return Err("dono da assinatura está inativo".into());
    }
    let perms = state.users.permissions(owner.id).await.map_err(|e| e.to_string())?;
    if !perms.iter().any(|p| p == perm::REPORTS_EXECUTE) {
        return Err("dono da assinatura não tem permissão de execução".into());
    }
    let format = OutputFormat::parse(&sub.format).ok_or("formato inválido")?;
    let out = tokio::time::timeout(
        state.config.render_timeout + Duration::from_secs(60),
        execute(
            state,
            ExecutionRequest {
                report_id: sub.report_id,
                user_id: owner.id,
                subscription_id: Some(sub.id),
                format,
                parameters: sub.parameters.clone(),
                page: Default::default(),
            },
        ),
    )
    .await
    .map_err(|_| "tempo limite excedido".to_string())?
    .map_err(|e| e.to_string())?;
    delivery::deliver(&sub.delivery_kind, &sub.delivery_config, &state.config, &out.report_name, out.format, out.bytes)
        .await
}
