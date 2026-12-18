#![allow(dead_code)]

use serde::{Deserialize, Serialize};

use rapier_core::{Direction, Exchange, OffsetFlag, PriceTicks};

use crate::engine::brokers::BrokerConfig;

/// Pricing mode for order entry on the Order Ticket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PricingMode {
    /// Opposite best quote (Ask1 for Buy, Bid1 for Sell).
    Counterparty,
    /// Same-side best quote (Bid1 for Buy, Ask1 for Sell).
    Queue,
    /// Exchange-safe market price (simulated via upper/lower limit where required).
    Market,
    /// Explicit limit price (optionally adjusted by ±N ticks).
    Limit,
}

impl PricingMode {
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
}

/// User-selected offset mode on the Order Ticket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OffsetMode {
    /// Automatically chooses Open / Close / CloseToday / CloseYesterday (SHFE/INE aware).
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
}

/// Priority when `OffsetMode::Auto` closes a SHFE/INE position that has both Today and Yesterday lots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutoClosePriority {
    CloseYesterdayFirst,
    CloseTodayFirst,
}

impl AutoClosePriority {
    pub fn label(self) -> &'static str {
        match self {
            Self::CloseYesterdayFirst => "Yd First (先平昨)",
            Self::CloseTodayFirst => "Td First (先平今)",
        }
    }
}

/// Lifecycle phase of the trading session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionPhase {
    Disconnected,
    Connecting,
    Authenticating,
    LoggingIn,
    PasswordChangeRequired { reason: String },
    SettlementPending { content: String, trading_day: String },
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

/// Full instrument metadata stored in the local contract dictionary.
#[derive(Debug, Clone)]
pub struct InstrumentInfo {
    pub instrument_id: String,
    pub exchange: Exchange,
    pub product_id: String,
    pub name: String,
    pub volume_multiple: i32,
    pub price_tick: f64,
    pub long_margin_ratio: f64,
    pub short_margin_ratio: f64,
    pub commission_per_lot: f64,
    pub pre_settlement_price: f64,
    pub upper_limit_price: f64,
    pub lower_limit_price: f64,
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
    pub last_price: f64,
    pub pre_settlement_price: f64,
    pub change: f64,
    pub change_pct: f64,
    pub bid_prices: [f64; 5],
    pub bid_volumes: [i32; 5],
    pub ask_prices: [f64; 5],
    pub ask_volumes: [i32; 5],
    pub volume: i64,
    pub open_interest: i64,
    pub upper_limit_price: f64,
    pub lower_limit_price: f64,
    pub update_time: String,
    pub flash: TickFlash,
}

impl QuoteRow {
    pub fn bid1(&self) -> f64 {
        self.bid_prices[0]
    }

    pub fn ask1(&self) -> f64 {
        self.ask_prices[0]
    }
}

/// Lifecycle status of an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderStatus {
    Pending,
    Working,
    PartiallyFilled,
    Filled,
    Cancelled,
    Rejected,
}

impl OrderStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Pending | Self::Working | Self::PartiallyFilled)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Pending => "Pending",
            Self::Working => "Working",
            Self::PartiallyFilled => "Partial",
            Self::Filled => "Filled",
            Self::Cancelled => "Cancelled",
            Self::Rejected => "Rejected",
        }
    }
}

/// Order record in the local OrderBook.
#[derive(Debug, Clone)]
pub struct OrderRecord {
    pub order_ref: String,
    pub order_sys_id: Option<String>,
    pub instrument_id: String,
    pub exchange: Exchange,
    pub direction: Direction,
    pub offset: OffsetFlag,
    pub limit_price_ticks: PriceTicks,
    pub limit_price: f64,
    pub volume_total_original: i32,
    pub volume_traded: i32,
    pub status: OrderStatus,
    pub status_msg: String,
    pub insert_time: String,
}

impl OrderRecord {
    pub fn volume_remaining(&self) -> i32 {
        (self.volume_total_original - self.volume_traded).max(0)
    }
}

/// Executed trade fill record.
#[derive(Debug, Clone)]
pub struct TradeRecord {
    pub trade_id: String,
    pub order_ref: String,
    pub instrument_id: String,
    pub exchange: Exchange,
    pub direction: Direction,
    pub offset: OffsetFlag,
    pub price: f64,
    pub volume: i32,
    pub trade_time: String,
    pub commission: f64,
}

/// Aggregated position summary per `(instrument_id, direction)`.
#[derive(Debug, Clone)]
pub struct PositionSummaryRow {
    pub instrument_id: String,
    pub exchange: Exchange,
    pub direction: Direction,
    pub total_volume: i32,
    pub today_volume: i32,
    pub yesterday_volume: i32,
    pub frozen_volume: i32,
    pub avg_open_price: f64,
    pub last_price: f64,
    pub position_profit: f64,
    pub margin: f64,
}

impl PositionSummaryRow {
    pub fn available_volume(&self) -> i32 {
        (self.total_volume - self.frozen_volume).max(0)
    }
}

/// Individual position lot detail distinguishing Today vs Yesterday.
#[derive(Debug, Clone)]
pub struct PositionDetailRow {
    pub detail_id: u64,
    pub instrument_id: String,
    pub exchange: Exchange,
    pub direction: Direction,
    pub open_date: String,
    pub is_today: bool,
    pub volume: i32,
    pub open_price: f64,
    pub last_price: f64,
    pub position_profit: f64,
}

/// Multi-caliber account metrics displayed in the Top Account Strip.
#[derive(Debug, Clone, Default)]
pub struct AccountState {
    pub account_id: String,
    pub broker_id: String,
    pub broker_name: String,
    pub trading_day: String,
    pub is_simulation: bool,
    pub md_connected: bool,
    pub td_connected: bool,
    pub dynamic_equity: f64,
    pub available: f64,
    pub curr_margin: f64,
    pub frozen_margin: f64,
    pub frozen_commission: f64,
    pub close_profit: f64,
    pub position_profit: f64,
    pub commission_paid: f64,
}

impl AccountState {
    pub fn risk_ratio_pct(&self) -> f64 {
        if self.dynamic_equity <= 1e-6 {
            0.0
        } else {
            (self.curr_margin / self.dynamic_equity) * 100.0
        }
    }
}

/// User login request sent from UI to Engine.
#[derive(Debug, Clone)]
pub struct LoginRequest {
    pub broker: BrokerConfig,
    pub user_id: String,
    pub password: String,
    pub app_id: String,
    pub auth_code: String,
    /// Optional flag for testing the broker-enforced password change prompt in Simulation Mode.
    pub simulate_password_change: bool,
}

/// Order submission request sent from UI to Engine.
#[derive(Debug, Clone)]
pub struct OrderInsertRequest {
    pub client_token: u64,
    pub instrument_id: String,
    pub direction: Direction,
    pub offset_mode: OffsetMode,
    pub auto_priority: AutoClosePriority,
    pub pricing_mode: PricingMode,
    pub limit_price: Option<f64>,
    pub slippage_ticks: i32,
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
    Login(LoginRequest),
    SubmitPasswordChange {
        old_password: String,
        new_password: String,
    },
    ConfirmSettlement,
    Disconnect,
    SubmitOrder(OrderInsertRequest),
    CancelOrder {
        order_ref: String,
    },
    CancelByContract {
        instrument_id: String,
    },
    CancelAll,
    ReversePosition {
        instrument_id: String,
        direction: Direction,
        auto_priority: AutoClosePriority,
    },
    CloseAllPositions {
        auto_priority: AutoClosePriority,
    },
    LoadBrokersXml {
        path: String,
    },
    Shutdown,
}

/// Coalesced state snapshot pushed from Engine thread to GPUI on a fixed 25ms cadence.
#[derive(Debug, Clone)]
pub struct UiSnapshot {
    pub seq: u64,
    pub phase: SessionPhase,
    pub account: AccountState,
    pub brokers: Vec<BrokerConfig>,
    pub quotes: Vec<QuoteRow>,
    pub active_orders: Vec<OrderRecord>,
    pub all_orders: Vec<OrderRecord>,
    pub trades: Vec<TradeRecord>,
    pub position_summaries: Vec<PositionSummaryRow>,
    pub position_details: Vec<PositionDetailRow>,
    pub pending_client_tokens: Vec<u64>,
    pub last_notice: Option<EngineNotice>,
    pub tick_count: u64,
}

impl Default for UiSnapshot {
    fn default() -> Self {
        Self {
            seq: 0,
            phase: SessionPhase::Disconnected,
            account: AccountState::default(),
            brokers: vec![BrokerConfig::builtin_simulation()],
            quotes: Vec::new(),
            active_orders: Vec::new(),
            all_orders: Vec::new(),
            trades: Vec::new(),
            position_summaries: Vec::new(),
            position_details: Vec::new(),
            pending_client_tokens: Vec::new(),
            last_notice: None,
            tick_count: 0,
        }
    }
}

/// Format an exchange enum cleanly for compact table badges.
pub fn exchange_code(ex: &Exchange) -> &str {
    match ex {
        Exchange::SHFE => "SHFE",
        Exchange::INE => "INE",
        Exchange::DCE => "DCE",
        Exchange::CZCE => "CZCE",
        Exchange::CFFEX => "CFFEX",
        Exchange::GFEX => "GFEX",
        Exchange::Other(s) => s.as_str(),
    }
}

/// Format a price with precision derived from `price_tick`.
pub fn format_price(price: f64, price_tick: f64) -> String {
    if !price.is_finite() || price == 0.0 {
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
