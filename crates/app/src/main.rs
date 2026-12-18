mod config;
mod engine;
mod logging;
mod ui;

use crate::config::AppConfig;
use crate::engine::types::EngineCommand;

fn main() {
    let _log_guard = logging::init_logging();

    let versions = rapier_ctp_bridge::api_versions();
    tracing::info!(
        trader_api = %versions.trader,
        md_api = %versions.md,
        log_dir = %_log_guard.log_dir.display(),
        "Rapier Desk initialized with SFIT CTP native bindings"
    );

    let args: Vec<String> = std::env::args().collect();
    let auto_login_sim = args.iter().any(|a| a == "--auto-login" || a == "--sim")
        || std::env::var("RAPIER_AUTO_LOGIN").is_ok_and(|v| v == "1" || v == "true");

    let config = AppConfig::load();
    let (cmd_tx, snap_rx) = engine::spawn_engine(config.last_brokers_xml_path.clone());

    #[cfg(feature = "screenshot")]
    if let Some(pos) = args.iter().position(|a| a == "--screenshot")
        && let Some(out_path) = args.get(pos + 1)
    {
        ui::capture_screenshot(cmd_tx.clone(), snap_rx, config, auto_login_sim, out_path);
        let _ = cmd_tx.send(EngineCommand::Shutdown);
        return;
    }

    ui::run(cmd_tx.clone(), snap_rx, config, auto_login_sim);

    let _ = cmd_tx.send(EngineCommand::Shutdown);
}
