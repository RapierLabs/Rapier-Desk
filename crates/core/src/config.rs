use std::fs;
use std::path::{Path, PathBuf};

use directories::BaseDirs;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::types::AutoOffsetPriority;

/// Canonical application directory name used under OS standard app data directories:
/// - macOS:   `~/Library/Application Support/Rapier Desk`
/// - Linux:   `$XDG_DATA_HOME/Rapier Desk` (default `~/.local/share/Rapier Desk`)
/// - Windows: `%APPDATA%\Rapier Desk`
pub const APP_DIR_NAME: &str = "Rapier Desk";

/// Supported target OS layouts for deterministic cross-platform path resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformKind {
    MacOs,
    Linux,
    Windows,
}

impl PlatformKind {
    /// Current compile-time target platform.
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }
}

/// Resolve the OS standard application data directory for Rapier Desk using `directories`.
pub fn default_app_data_dir() -> Result<PathBuf, CoreError> {
    let base = BaseDirs::new().ok_or(CoreError::ConfigDirUnavailable)?;
    Ok(base.data_dir().join(APP_DIR_NAME))
}

/// Compute the canonical Rapier Desk app data directory given a platform and home/root path.
/// Useful for cross-platform path validation and unit tests on any host OS.
pub fn resolve_platform_app_data_dir(platform: PlatformKind, home_or_base: &Path) -> PathBuf {
    match platform {
        PlatformKind::MacOs => home_or_base
            .join("Library")
            .join("Application Support")
            .join(APP_DIR_NAME),
        PlatformKind::Linux => home_or_base.join(".local").join("share").join(APP_DIR_NAME),
        PlatformKind::Windows => home_or_base
            .join("AppData")
            .join("Roaming")
            .join(APP_DIR_NAME),
    }
}

/// User-selected visual theme mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    #[serde(alias = "Dark")]
    Dark,
    #[serde(alias = "Light")]
    Light,
}

/// User-selected UI display locale.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LocalePreference {
    #[default]
    #[serde(rename = "zh-CN", alias = "zh_cn", alias = "ZhCn")]
    ZhCn,
    #[serde(rename = "en", alias = "En")]
    En,
}

impl LocalePreference {
    /// Canonical BCP-47 locale code used by `rust-i18n` (`"zh-CN"` or `"en"`).
    pub fn as_code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::En => "en",
        }
    }

    /// Parse from a BCP-47 / locale code string, defaulting to [`LocalePreference::ZhCn`].
    pub fn from_code(code: &str) -> Self {
        if code.eq_ignore_ascii_case("en") || code.to_ascii_lowercase().starts_with("en-") {
            Self::En
        } else {
            Self::ZhCn
        }
    }
}

/// Serialization format for persisted application configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConfigFormat {
    #[default]
    Toml,
    Json,
}

impl ConfigFormat {
    pub fn file_name(self) -> &'static str {
        match self {
            Self::Toml => "config.toml",
            Self::Json => "config.json",
        }
    }

    pub fn from_path(path: &Path) -> Self {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref()
        {
            Some("json") => Self::Json,
            _ => Self::Toml,
        }
    }
}

/// Persisted workspace layout preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutConfig {
    #[serde(default = "default_window_width")]
    pub window_width: f32,
    #[serde(default = "default_window_height")]
    pub window_height: f32,
    #[serde(default = "default_true")]
    pub show_depth_panel: bool,
    #[serde(default = "default_bottom_tab")]
    pub active_bottom_tab: String,
}

fn default_window_width() -> f32 {
    1440.0
}

fn default_window_height() -> f32 {
    900.0
}

fn default_true() -> bool {
    true
}

fn default_bottom_tab() -> String {
    "positions".to_owned()
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            window_width: default_window_width(),
            window_height: default_window_height(),
            show_depth_panel: default_true(),
            active_bottom_tab: default_bottom_tab(),
        }
    }
}

/// User preferences, watchlists, default ticket volumes, and layout settings.
///
/// **Compliance**: Never store live `AppID`/`AuthCode` credentials or trading passwords here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub watchlist: Vec<String>,
    #[serde(default = "default_order_volume")]
    pub default_order_volume: i32,
    #[serde(default = "default_max_order_volume")]
    pub max_order_volume: i32,
    #[serde(default)]
    pub default_slippage_ticks: i64,
    #[serde(default)]
    pub auto_offset_priority: AutoOffsetPriority,
    #[serde(default)]
    pub confirm_order_entry: bool,
    #[serde(default = "default_true")]
    pub confirm_quick_actions: bool,
    #[serde(default = "default_true")]
    pub close_to_background: bool,
    #[serde(default)]
    pub last_broker_id: Option<String>,
    #[serde(default)]
    pub last_server_name: Option<String>,
    #[serde(default)]
    pub brokers_xml_path: Option<PathBuf>,
    #[serde(default = "default_true")]
    pub remember_credentials: bool,
    /// UI flush interval in milliseconds (clamped to 16..=33ms for 30–60Hz coalescing).
    #[serde(default = "default_ui_refresh_interval_ms")]
    pub ui_refresh_interval_ms: u64,
    #[serde(default)]
    pub theme_mode: ThemePreference,
    #[serde(default)]
    pub locale: LocalePreference,
    #[serde(default)]
    pub layout: LayoutConfig,
}

fn default_order_volume() -> i32 {
    1
}

fn default_max_order_volume() -> i32 {
    100
}

fn default_ui_refresh_interval_ms() -> u64 {
    16
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            watchlist: Vec::new(),
            default_order_volume: default_order_volume(),
            max_order_volume: default_max_order_volume(),
            default_slippage_ticks: 0,
            auto_offset_priority: AutoOffsetPriority::CloseYesterdayFirst,
            confirm_order_entry: false,
            confirm_quick_actions: true,
            close_to_background: true,
            last_broker_id: None,
            last_server_name: None,
            brokers_xml_path: None,
            remember_credentials: default_true(),
            ui_refresh_interval_ms: default_ui_refresh_interval_ms(),
            theme_mode: ThemePreference::default(),
            locale: LocalePreference::default(),
            layout: LayoutConfig::default(),
        }
    }
}

impl AppConfig {
    /// Returns the UI flush interval clamped to the architecture guardrail `[16, 33]` ms.
    #[inline]
    pub fn effective_ui_refresh_ms(&self) -> u64 {
        self.ui_refresh_interval_ms.clamp(16, 33)
    }

    /// Serialize to a string in the requested format.
    pub fn to_string_format(&self, format: ConfigFormat) -> Result<String, CoreError> {
        match format {
            ConfigFormat::Toml => {
                toml::to_string_pretty(self).map_err(|e| CoreError::ConfigSerialize(e.to_string()))
            }
            ConfigFormat::Json => serde_json::to_string_pretty(self)
                .map_err(|e| CoreError::ConfigSerialize(e.to_string())),
        }
    }

    /// Deserialize from a string in the requested format.
    pub fn from_str_format(raw: &str, format: ConfigFormat) -> Result<Self, CoreError> {
        match format {
            ConfigFormat::Toml => {
                toml::from_str(raw).map_err(|e| CoreError::ConfigDeserialize(e.to_string()))
            }
            ConfigFormat::Json => {
                serde_json::from_str(raw).map_err(|e| CoreError::ConfigDeserialize(e.to_string()))
            }
        }
    }
}

/// Manages reading and atomic writing of [`AppConfig`] inside an app data directory.
#[derive(Debug, Clone)]
pub struct AppConfigStore {
    root_dir: PathBuf,
}

impl AppConfigStore {
    /// Create a store rooted at an explicit directory.
    pub fn new(root_dir: PathBuf) -> Self {
        Self { root_dir }
    }

    /// Create a store rooted at the OS standard application data directory.
    pub fn default_os_store() -> Result<Self, CoreError> {
        Ok(Self::new(default_app_data_dir()?))
    }

    /// Root directory of this store.
    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    /// Path to the config file for a given format.
    pub fn config_path(&self, format: ConfigFormat) -> PathBuf {
        self.root_dir.join(format.file_name())
    }

    /// Load `config.toml` if present, otherwise `config.json`, otherwise [`AppConfig::default()`].
    pub fn load_or_default(&self) -> Result<AppConfig, CoreError> {
        let toml_path = self.config_path(ConfigFormat::Toml);
        if toml_path.exists() {
            return Self::load_from_path(&toml_path);
        }
        let json_path = self.config_path(ConfigFormat::Json);
        if json_path.exists() {
            return Self::load_from_path(&json_path);
        }
        Ok(AppConfig::default())
    }

    /// Save `config` in `format` using atomic temp-file write + rename.
    pub fn save(&self, config: &AppConfig, format: ConfigFormat) -> Result<PathBuf, CoreError> {
        let target = self.config_path(format);
        Self::save_to_path(&target, config)?;
        Ok(target)
    }

    /// Load an [`AppConfig`] from an explicit file path (auto-detecting `.toml` vs `.json`).
    pub fn load_from_path(path: &Path) -> Result<AppConfig, CoreError> {
        let raw = fs::read_to_string(path)?;
        let format = ConfigFormat::from_path(path);
        AppConfig::from_str_format(&raw, format)
    }

    /// Atomically save an [`AppConfig`] to an explicit file path (auto-detecting `.toml` vs `.json`).
    pub fn save_to_path(path: &Path, config: &AppConfig) -> Result<(), CoreError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let format = ConfigFormat::from_path(path);
        let serialized = config.to_string_format(format)?;

        let tmp_name = format!(
            ".{}.tmp",
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("config")
        );
        let tmp_path = path.with_file_name(tmp_name);
        fs::write(&tmp_path, serialized)?;
        fs::rename(&tmp_path, path)?;
        Ok(())
    }
}
