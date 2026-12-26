use std::sync::Arc;

use nova_report_server::config::Config;
use nova_report_server::engine::{ExecutorOptions, ReportExecutor};
use nova_report_server::state::AppState;
use nova_report_server::{api, bootstrap_admin, scheduler, storage};
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let json_logs = std::env::var("NOVA_LOG_FORMAT").is_ok_and(|v| v == "json");
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    if json_logs {
        tracing_subscriber::fmt().with_env_filter(filter).json().init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }
    match run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("falha fatal: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), String> {
    let config = Config::from_env().map_err(|e| e.to_string())?;
    tracing::info!(?config, "configuração carregada");

    let pool = storage::connect(&config.database_url, config.db_max_connections).await.map_err(|e| format!("banco: {e}"))?;
    storage::migrate(&pool).await.map_err(|e| format!("migrações: {e}"))?;

    let executor = Arc::new(ReportExecutor::new(ExecutorOptions {
        max_concurrent: config.max_concurrent_renders,
        timeout: config.render_timeout,
        extensions_dirs: config.extensions_dirs.clone(),
        system_fonts: config.system_fonts,
        fonts_dirs: config.fonts_dirs.clone(),
        resources: config.resources.clone(),
    }));
    let bind = config.bind_addr;
    let scheduler_enabled = config.scheduler_enabled;
    let state = AppState::new(config, pool, executor);

    bootstrap_admin(&state).await?;
    if let Ok(n) = state.executions.fail_orphans().await {
        if n > 0 {
            tracing::warn!(count = n, "execuções órfãs marcadas como falha");
        }
    }

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let scheduler = scheduler_enabled.then(|| tokio::spawn(scheduler::run(state.clone(), shutdown_rx)));

    let listener = tokio::net::TcpListener::bind(bind).await.map_err(|e| format!("bind {bind}: {e}"))?;
    tracing::info!(%bind, "NovaReport Server ouvindo");
    axum::serve(listener, api::router(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            tracing::info!("encerrando...");
        })
        .await
        .map_err(|e| e.to_string())?;

    let _ = shutdown_tx.send(true);
    if let Some(h) = scheduler {
        let _ = h.await;
    }
    Ok(())
}
