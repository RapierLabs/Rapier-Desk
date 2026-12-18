mod engine;
mod ui;

use tracing_subscriber::EnvFilter;

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let versions = rapier_ctp_bridge::api_versions();
    tracing::info!(
        trader_api = %versions.trader,
        md_api = %versions.md,
        "Rapier Desk initialized with SFIT CTP native bindings"
    );

    let (cmd_tx, snap_rx) = engine::spawn_engine();
    ui::run();

    let _ = cmd_tx.send(engine::EngineCommand::Shutdown);
    drop(snap_rx);
}
