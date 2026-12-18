use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

use crate::engine::types::{AutoClosePriority, PricingMode};

/// Persistent user preferences stored under the OS standard app data directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub default_volume: i32,
    pub max_order_volume: i32,
    pub slippage_ticks: i32,
    pub default_pricing_mode: PricingMode,
    pub auto_close_priority: AutoClosePriority,
    pub confirm_quick_actions: bool,
    pub last_broker_id: String,
    pub last_user_id: String,
    pub last_brokers_xml_path: Option<String>,
    pub watchlist: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            default_volume: 1,
            max_order_volume: 50,
            slippage_ticks: 0,
            default_pricing_mode: PricingMode::Counterparty,
            auto_close_priority: AutoClosePriority::CloseYesterdayFirst,
            confirm_quick_actions: true,
            last_broker_id: "SIM-9999".to_owned(),
            last_user_id: "88001234".to_owned(),
            last_brokers_xml_path: None,
            watchlist: vec![
                "rb2505".to_owned(),
                "au2506".to_owned(),
                "cu2505".to_owned(),
                "sc2505".to_owned(),
                "i2505".to_owned(),
                "IF2506".to_owned(),
            ],
        }
    }
}

/// Returns the platform-standard application data directory for Rapier Desk.
/// - macOS: `~/Library/Application Support/com.rapierlab.Rapier Desk`
/// - Linux: `~/.local/share/rapier-desk`
/// - Windows: `%APPDATA%\Rapier Lab\Rapier Desk`
pub fn app_data_dir() -> PathBuf {
    if let Some(proj) = ProjectDirs::from("com", "Rapier Lab", "Rapier Desk") {
        return proj.data_dir().to_path_buf();
    }
    std::env::temp_dir().join("rapier-desk")
}

pub fn config_file_path() -> PathBuf {
    app_data_dir().join("config.toml")
}

impl AppConfig {
    pub fn load() -> Self {
        Self::load_from(&config_file_path())
    }

    pub fn load_from(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(raw) => match toml::from_str::<AppConfig>(&raw) {
                Ok(cfg) => cfg,
                Err(err) => {
                    tracing::warn!(error = %err, path = %path.display(), "Failed to parse config.toml; using defaults");
                    Self::default()
                }
            },
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        self.save_to(&config_file_path());
    }

    pub fn save_to(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match toml::to_string_pretty(self) {
            Ok(serialized) => {
                if let Err(err) = std::fs::write(path, serialized) {
                    tracing::warn!(error = %err, path = %path.display(), "Failed to write config.toml");
                }
            }
            Err(err) => {
                tracing::warn!(error = %err, "Failed to serialize AppConfig");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_config_toml() {
        let dir = std::env::temp_dir().join("rapier-desk-config-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.toml");

        let cfg = AppConfig {
            default_volume: 5,
            max_order_volume: 120,
            slippage_ticks: 2,
            confirm_quick_actions: false,
            ..AppConfig::default()
        };
        cfg.save_to(&path);

        let loaded = AppConfig::load_from(&path);
        assert_eq!(loaded.default_volume, 5);
        assert_eq!(loaded.max_order_volume, 120);
        assert_eq!(loaded.slippage_ticks, 2);
        assert!(!loaded.confirm_quick_actions);

        let _ = std::fs::remove_file(&path);
    }
}
