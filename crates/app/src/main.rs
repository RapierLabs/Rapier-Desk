mod engine;
mod i18n;
mod logging;
mod ui;

rust_i18n::i18n!("locales", fallback = "zh-CN");

use rapier_core::{AppConfig, AppConfigStore, default_app_data_dir};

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

    let config: AppConfig = default_app_data_dir()
        .ok()
        .and_then(|dir| AppConfigStore::new(dir).load_or_default().ok())
        .unwrap_or_default();

    let (cmd_tx, snap_rx) = engine::spawn_engine(config.clone());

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
