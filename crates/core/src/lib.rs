//! Core domain models and financial primitives for Rapier Desk.
//!
//! This crate is strictly UI- and FFI-agnostic: all strings are UTF-8 and all
//! trading timestamps are anchored to `Asia/Shanghai` (`+08:00`).

pub mod broker_xml;
pub mod chart;
pub mod config;
pub mod credentials;
pub mod error;
pub mod model;
pub mod order_engine;
pub mod time;
pub mod types;

pub use broker_xml::{
    BrokerConfig, BrokerServer, normalize_front_address, parse_brokers_xml,
    parse_brokers_xml_bytes, parse_brokers_xml_file,
};
pub use chart::{ChartPeriod, IntradaySeries, OhlcvBar, TimesharePoint, compute_sma};
pub use config::{
    APP_DIR_NAME, AppConfig, AppConfigStore, ConfigFormat, LayoutConfig, LocalePreference,
    PlatformKind, ThemePreference, default_app_data_dir, resolve_platform_app_data_dir,
};
pub use credentials::{
    CredentialStore, KEYCHAIN_SERVICE, KeyringCredentialStore, MemoryCredentialStore,
    SavedCredentials, broker_credential_account,
};
pub use error::CoreError;
pub use model::{
    AccountSnapshot, DepthLevel, Instrument, Order, OrderRefGenerator, OrderStatus,
    PendingOrderGuard, PositionDetail, PositionSummary, Tick, Trade,
};
pub use order_engine::{
    OffsetIntent, OrderPlan, OrderSlice, plan_close_position, plan_order, plan_order_offsets,
    plan_reverse_position, resolve_order_price,
};
pub use time::{
    TradingDay, format_shanghai_clock, is_night_session, is_today_position,
    parse_ctp_shanghai_datetime, shanghai_now, to_shanghai,
};
pub use types::{
    ASIA_SHANGHAI, AutoOffsetPriority, CTP_UNSET_PRICE_THRESHOLD, Direction, Exchange, OffsetFlag,
    PriceTicks, PricingMode, is_valid_market_price, round_to_tick,
};
