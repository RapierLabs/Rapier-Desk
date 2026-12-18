mod engine;
mod i18n;
mod logging;
mod ui;

rust_i18n::i18n!("locales", fallback = "zh-CN");

use rapier_core::{
    AppConfig, AppConfigStore, ChartPeriod, LocalePreference, ThemePreference,
    default_app_data_dir,
};

use crate::engine::types::EngineCommand;

fn apply_cli_overrides(config: &mut AppConfig, args: &[String]) {
    if let Some(pos) = args.iter().position(|a| a == "--theme")
        && let Some(val) = args.get(pos + 1)
    {
        match val.trim().to_ascii_lowercase().as_str() {
            "light" => config.theme_mode = ThemePreference::Light,
            "dark" => config.theme_mode = ThemePreference::Dark,
            _ => {}
        }
    }
    if let Some(pos) = args.iter().position(|a| a == "--locale")
        && let Some(val) = args.get(pos + 1)
    {
        config.locale = LocalePreference::from_code(val);
    }
}

fn parse_chart_cli(args: &[String]) -> Option<ChartPeriod> {
    let pos = args.iter().position(|a| a == "--chart")?;
    let val = args.get(pos + 1)?.trim().to_ascii_lowercase();
    match val.as_str() {
        "timeshare" | "intraday" | "ts" => Some(ChartPeriod::Timeshare),
        "1m" => Some(ChartPeriod::Min1),
        "3m" => Some(ChartPeriod::Min3),
        "5m" => Some(ChartPeriod::Min5),
        "15m" => Some(ChartPeriod::Min15),
        "30m" => Some(ChartPeriod::Min30),
        "60m" | "1h" => Some(ChartPeriod::Min60),
        _ => Some(ChartPeriod::Timeshare),
    }
}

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
    let initial_chart = parse_chart_cli(&args);

    let mut config: AppConfig = default_app_data_dir()
        .ok()
        .and_then(|dir| AppConfigStore::new(dir).load_or_default().ok())
        .unwrap_or_default();

    apply_cli_overrides(&mut config, &args);
    i18n::set_locale(config.locale);

    let (cmd_tx, snap_rx) = engine::spawn_engine(config.clone());

    #[cfg(feature = "screenshot")]
    if let Some(pos) = args.iter().position(|a| a == "--screenshot")
        && let Some(out_path) = args.get(pos + 1)
    {
        ui::capture_screenshot(
            cmd_tx.clone(),
            snap_rx,
            config,
            auto_login_sim,
            initial_chart,
            out_path,
        );
        let _ = cmd_tx.send(EngineCommand::Shutdown);
        return;
    }

    ui::run(cmd_tx.clone(), snap_rx, config, auto_login_sim, initial_chart);

    let _ = cmd_tx.send(EngineCommand::Shutdown);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_overrides_apply_theme_and_locale() {
        let mut cfg = AppConfig::default();
        let args: Vec<String> = [
            "rapier-desk",
            "--theme",
            "light",
            "--locale",
            "en",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        apply_cli_overrides(&mut cfg, &args);
        assert_eq!(cfg.theme_mode, ThemePreference::Light);
        assert_eq!(cfg.locale, LocalePreference::En);

        let args_dark: Vec<String> = [
            "rapier-desk",
            "--theme",
            "DARK",
            "--locale",
            "zh-CN",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();
        apply_cli_overrides(&mut cfg, &args_dark);
        assert_eq!(cfg.theme_mode, ThemePreference::Dark);
        assert_eq!(cfg.locale, LocalePreference::ZhCn);
    }
}
