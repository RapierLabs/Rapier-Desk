#![allow(dead_code)]

use rapier_core::{
    AccountSnapshot, AppConfig, AutoOffsetPriority, BrokerConfig, Direction, Exchange, Instrument,
    IntradaySeries, OffsetFlag, OffsetIntent, Order, OrderStatus, PositionDetail, PositionSummary,
    PricingMode, SavedCredentials, Tick, Trade, is_valid_market_price,
};

use crate::engine::brokers::builtin_simulation_broker;

/// UI pricing mode selector (maps directly to `rapier_core::PricingMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TicketPricingMode {
    Counterparty,
    Queue,
    Market,
    Limit,
}

impl TicketPricingMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Counterparty => "Counterparty",
            Self::Queue => "Queue",
            Self::Market => "Market",
            Self::Limit => "Limit",
        }
    }

    pub fn short_cn(self) -> &'static str {
        match self {
            Self::Counterparty => "对手价",
            Self::Queue => "排队价",
            Self::Market => "市价",
            Self::Limit => "限价",
        }
    }

    pub fn to_core_mode(
        self,
        limit_price: Option<f64>,
        fallback: f64,
        price_tick: f64,
    ) -> PricingMode {
        match self {
            Self::Counterparty => PricingMode::Counterparty,
            Self::Queue => PricingMode::Queue,
            Self::Market => PricingMode::Market,
            Self::Limit => {
                let p = limit_price.unwrap_or(fallback);
                let ticks = rapier_core::PriceTicks::from_price(p, price_tick.max(1e-6));
                PricingMode::Limit(ticks)
            }
        }
    }
}

/// UI offset mode selector (maps directly to `rapier_core::OffsetIntent`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffsetMode {
    Auto,
    Open,
    Close,
    CloseToday,
    CloseYesterday,
}

impl OffsetMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Open => "Open",
            Self::Close => "Close",
            Self::CloseToday => "CloseTd",
            Self::CloseYesterday => "CloseYd",
        }
    }

    pub fn to_intent(self, priority: AutoOffsetPriority) -> OffsetIntent {
        match self {
            Self::Auto => OffsetIntent::Auto(priority),
            Self::Open => OffsetIntent::Explicit(OffsetFlag::Open),
            Self::Close => OffsetIntent::Explicit(OffsetFlag::Close),
            Self::CloseToday => OffsetIntent::Explicit(OffsetFlag::CloseToday),
            Self::CloseYesterday => OffsetIntent::Explicit(OffsetFlag::CloseYesterday),
        }
    }
}

pub fn auto_priority_label(priority: AutoOffsetPriority) -> &'static str {
    match priority {
        AutoOffsetPriority::CloseYesterdayFirst => "Yd First (先平昨)",
        AutoOffsetPriority::CloseTodayFirst => "Td First (先平今)",
    }
}

/// Lifecycle phase of the trading session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionPhase {
    Disconnected,
    Connecting,
    Authenticating,
    LoggingIn,
    PasswordChangeRequired {
        reason: String,
    },
    SettlementPending {
        content: String,
        trading_day: String,
    },
    Ready,
}

impl SessionPhase {
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready)
    }

    pub fn status_label(&self) -> &'static str {
        match self {
            Self::Disconnected => "DISCONNECTED",
            Self::Connecting => "CONNECTING",
            Self::Authenticating => "AUTHENTICATING",
            Self::LoggingIn => "LOGGING IN",
            Self::PasswordChangeRequired { .. } => "PASSWORD CHANGE",
            Self::SettlementPending { .. } => "SETTLEMENT PENDING",
            Self::Ready => "CONNECTED",
        }
    }
}

/// Flash direction for subtle price movement highlighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TickFlash {
    #[default]
    None,
    Up,
    Down,
}

/// Flat quote row for the virtualized Quote Board (`Vec<QuoteRow>`).
#[derive(Debug, Clone)]
pub struct QuoteRow {
    pub instrument_id: String,
    pub name: String,
    pub exchange: Exchange,
    pub price_tick: f64,
    pub volume_multiple: i32,
    pub tick: Tick,
    pub change: f64,
    pub change_pct: f64,
    pub flash: TickFlash,
}

impl QuoteRow {
    pub fn last_price(&self) -> f64 {
        self.tick.last_price
    }

    pub fn bid_price(&self, lvl: usize) -> f64 {
        self.tick.bids[lvl].price
    }

    pub fn bid_vol(&self, lvl: usize) -> i32 {
        self.tick.bids[lvl].volume
    }

    pub fn ask_price(&self, lvl: usize) -> f64 {
        self.tick.asks[lvl].price
    }

    pub fn ask_vol(&self, lvl: usize) -> i32 {
        self.tick.asks[lvl].volume
    }
}

/// Account & connection metadata for the Top Account Strip.
#[derive(Debug, Clone, Default)]
pub struct AccountUiState {
    pub snapshot: AccountSnapshot,
    pub broker_id: String,
    pub broker_name: String,
    pub is_simulation: bool,
    pub md_connected: bool,
    pub td_connected: bool,
}

/// User login request sent from UI to Engine.
#[derive(Debug, Clone)]
pub struct LoginCommand {
    pub broker: BrokerConfig,
    pub server_idx: usize,
    pub user_id: String,
    pub password: String,
    pub app_id: String,
    pub auth_code: String,
    pub remember_credentials: bool,
    pub simulate_password_change: bool,
}

/// Result of an asynchronous keychain credential load/delete operation.
#[derive(Debug, Clone)]
pub struct LoadedCredentialsResult {
    pub seq: u64,
    pub broker_id: String,
    pub credentials: Option<SavedCredentials>,
}

/// Order submission request sent from UI to Engine.
#[derive(Debug, Clone)]
pub struct OrderSubmitCommand {
    pub client_token: u64,
    pub instrument_id: String,
    pub direction: Direction,
    pub offset_mode: OffsetMode,
    pub auto_priority: AutoOffsetPriority,
    pub pricing_mode: TicketPricingMode,
    pub limit_price: Option<f64>,
    pub slippage_ticks: i64,
    pub volume: i32,
    pub max_order_volume: i32,
}

/// Notification severity for the UI status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeLevel {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Debug, Clone)]
pub struct EngineNotice {
    pub id: u64,
    pub level: NoticeLevel,
    pub time: String,
    pub message: String,
}

/// Commands sent from GPUI thread to the background Engine thread.
#[derive(Debug, Clone)]
pub enum EngineCommand {
    Login(LoginCommand),
    SubmitPasswordChange {
        old_password: String,
        new_password: String,
    },
    ConfirmSettlement,
    Disconnect,
    SubmitOrder(OrderSubmitCommand),
    CancelOrder {
        front_id: i32,
        session_id: i32,
        order_ref: String,
        order_sys_id: String,
    },
    CancelByContract {
        instrument_id: String,
    },
    CancelAll,
    ReversePosition {
        instrument_id: String,
        direction: Direction,
        auto_priority: AutoOffsetPriority,
    },
    CloseAllPositions {
        auto_priority: AutoOffsetPriority,
    },
    RefreshAccount,
    SelectChartContract {
        instrument_id: String,
    },
    LoadBrokersXml {
        path: String,
    },
    LoadCredentials {
        broker_id: String,
    },
    SaveCredentials {
        broker_id: String,
        credentials: SavedCredentials,
    },
    DeleteCredentials {
        broker_id: String,
    },
    /// Offload config persistence to background thread (never do sync disk I/O on GPUI thread).
    SaveConfig(AppConfig),
    Shutdown,
}

/// Coalesced state snapshot pushed from Engine thread to GPUI on a fixed 16-33ms cadence.
#[derive(Debug, Clone)]
pub struct UiSnapshot {
    pub seq: u64,
    pub phase: SessionPhase,
    pub account: AccountUiState,
    pub brokers: Vec<BrokerConfig>,
    pub instruments: Vec<Instrument>,
    pub quotes: Vec<QuoteRow>,
    pub active_orders: Vec<Order>,
    pub all_orders: Vec<Order>,
    pub trades: Vec<Trade>,
    pub position_summaries: Vec<PositionSummary>,
    pub position_details: Vec<PositionDetail>,
    pub active_chart: Option<IntradaySeries>,
    /// Monotonic highest client order token processed by the engine (fixes race in UI double-click guard).
    pub last_processed_client_token: u64,
    pub pending_instruments: Vec<String>,
    pub last_notice: Option<EngineNotice>,
    pub loaded_credentials: Option<LoadedCredentialsResult>,
    pub tick_count: u64,
}

impl Default for UiSnapshot {
    fn default() -> Self {
        Self {
            seq: 0,
            phase: SessionPhase::Disconnected,
            account: AccountUiState::default(),
            brokers: vec![builtin_simulation_broker()],
            instruments: Vec::new(),
            quotes: Vec::new(),
            active_orders: Vec::new(),
            all_orders: Vec::new(),
            trades: Vec::new(),
            position_summaries: Vec::new(),
            position_details: Vec::new(),
            active_chart: None,
            last_processed_client_token: 0,
            pending_instruments: Vec::new(),
            last_notice: None,
            loaded_credentials: None,
            tick_count: 0,
        }
    }
}

pub fn format_price(price: f64, price_tick: f64) -> String {
    if !is_valid_market_price(price) {
        return "--".to_owned();
    }
    let decimals = tick_decimals(price_tick);
    format!("{price:.decimals$}")
}

pub fn tick_decimals(price_tick: f64) -> usize {
    if price_tick >= 1.0 {
        0
    } else if price_tick >= 0.1 {
        1
    } else if price_tick >= 0.01 {
        2
    } else {
        3
    }
}

pub fn order_status_label(status: OrderStatus) -> &'static str {
    match status {
        OrderStatus::PendingSubmit => "Pending",
        OrderStatus::Accepted => "Working",
        OrderStatus::PartTradedQueueing => "Partial",
        OrderStatus::PartTradedNotQueueing => "PartCancel",
        OrderStatus::AllTraded => "Filled",
        OrderStatus::Canceled => "Cancelled",
        OrderStatus::Rejected => "Rejected",
        OrderStatus::Unknown => "Unknown",
    }
}
