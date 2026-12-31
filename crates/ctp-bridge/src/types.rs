use serde::{Deserialize, Serialize};

/// Trade direction (`THOST_FTDC_D_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CtpDirection {
    Buy,
    Sell,
}

impl CtpDirection {
    pub fn to_ctp_char(self) -> u8 {
        match self {
            Self::Buy => b'0',
            Self::Sell => b'1',
        }
    }

    pub fn from_ctp_char(c: u8) -> Self {
        match c {
            b'0' => Self::Buy,
            _ => Self::Sell,
        }
    }
}

/// Offset flag (`THOST_FTDC_OF_*`), explicitly distinguishing SHFE/INE Today vs Yesterday.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CtpOffsetFlag {
    Open,
    Close,
    ForceClose,
    CloseToday,
    CloseYesterday,
}

impl CtpOffsetFlag {
    pub fn to_ctp_char(self) -> u8 {
        match self {
            Self::Open => b'0',
            Self::Close => b'1',
            Self::ForceClose => b'2',
            Self::CloseToday => b'3',
            Self::CloseYesterday => b'4',
        }
    }

    pub fn from_ctp_char(c: u8) -> Self {
        match c {
            b'0' => Self::Open,
            b'1' => Self::Close,
            b'2' => Self::ForceClose,
            b'3' => Self::CloseToday,
            b'4' => Self::CloseYesterday,
            _ => Self::Open,
        }
    }
}

/// Hedge flag (`THOST_FTDC_HF_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CtpHedgeFlag {
    #[default]
    Speculation,
    Arbitrage,
    Hedge,
}

impl CtpHedgeFlag {
    pub fn to_ctp_char(self) -> u8 {
        match self {
            Self::Speculation => b'1',
            Self::Arbitrage => b'2',
            Self::Hedge => b'3',
        }
    }

    pub fn from_ctp_char(c: u8) -> Self {
        match c {
            b'2' => Self::Arbitrage,
            b'3' => Self::Hedge,
            _ => Self::Speculation,
        }
    }
}

/// Order price type (`THOST_FTDC_OPT_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CtpOrderPriceType {
    AnyPrice,
    #[default]
    LimitPrice,
}

impl CtpOrderPriceType {
    pub fn to_ctp_char(self) -> u8 {
        match self {
            Self::AnyPrice => b'1',
            Self::LimitPrice => b'2',
        }
    }

    pub fn from_ctp_char(c: u8) -> Self {
        match c {
            b'1' => Self::AnyPrice,
            _ => Self::LimitPrice,
        }
    }
}

/// Order status (`THOST_FTDC_OST_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CtpOrderStatus {
    AllTraded,
    PartTradedQueueing,
    PartTradedNotQueueing,
    NoTradeQueueing,
    NoTradeNotQueueing,
    Canceled,
    Unknown,
}

impl CtpOrderStatus {
    pub fn from_ctp_char(c: u8) -> Self {
        match c {
            b'0' => Self::AllTraded,
            b'1' => Self::PartTradedQueueing,
            b'2' => Self::PartTradedNotQueueing,
            b'3' => Self::NoTradeQueueing,
            b'4' => Self::NoTradeNotQueueing,
            b'5' => Self::Canceled,
            _ => Self::Unknown,
        }
    }

    pub fn is_working(self) -> bool {
        matches!(self, Self::PartTradedQueueing | Self::NoTradeQueueing)
    }
}

/// Position direction (`THOST_FTDC_PD_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CtpPosiDirection {
    Net,
    Long,
    Short,
}

impl CtpPosiDirection {
    pub fn from_ctp_char(c: u8) -> Self {
        match c {
            b'1' => Self::Net,
            b'2' => Self::Long,
            _ => Self::Short,
        }
    }
}

/// Position date (`THOST_FTDC_PSD_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CtpPositionDate {
    Today,
    History,
}

impl CtpPositionDate {
    pub fn from_ctp_char(c: u8) -> Self {
        match c {
            b'1' => Self::Today,
            _ => Self::History,
        }
    }
}

/// Private/public topic resume mode (`THOST_TE_RESUME_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CtpResumeType {
    Restart = 0,
    Resume = 1,
    #[default]
    Quick = 2,
    None = 3,
}

/// Identifies whether an error/event came from the Trader or Market Data API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CtpApiSource {
    Trader,
    Md,
}

/// Connection & session configuration for a `CtpGateway`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CtpConnectionConfig {
    pub broker_id: String,
    pub user_id: String,
    pub password: String,
    pub app_id: String,
    pub auth_code: String,
    pub user_product_info: String,
    pub trade_fronts: Vec<String>,
    pub md_fronts: Vec<String>,
    pub flow_path: String,
    pub is_production_mode: bool,
    pub resume_type: CtpResumeType,
    pub event_channel_capacity: usize,
    pub query_rate_per_sec: f64,
}

impl Default for CtpConnectionConfig {
    fn default() -> Self {
        Self {
            broker_id: String::new(),
            user_id: String::new(),
            password: String::new(),
            app_id: String::new(),
            auth_code: String::new(),
            user_product_info: "RapierDesk".to_string(),
            trade_fronts: Vec::new(),
            md_fronts: Vec::new(),
            flow_path: String::new(),
            is_production_mode: true,
            resume_type: CtpResumeType::Quick,
            event_channel_capacity: 65536,
            query_rate_per_sec: 1.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthenticateRequest {
    pub broker_id: String,
    pub user_id: String,
    pub app_id: String,
    pub auth_code: String,
    pub user_product_info: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub broker_id: String,
    pub user_id: String,
    pub password: String,
    pub user_product_info: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasswordUpdateRequest {
    pub broker_id: String,
    pub user_id: String,
    pub old_password: String,
    pub new_password: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct QueryFilter {
    pub instrument_id: Option<String>,
    pub exchange_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderInsertRequest {
    pub instrument_id: String,
    pub exchange_id: String,
    pub order_ref: String,
    pub direction: CtpDirection,
    pub offset_flag: CtpOffsetFlag,
    pub hedge_flag: CtpHedgeFlag,
    pub order_price_type: CtpOrderPriceType,
    pub limit_price: f64,
    pub volume: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderActionRequest {
    pub instrument_id: String,
    pub exchange_id: String,
    pub order_ref: String,
    pub order_sys_id: String,
    pub front_id: i32,
    pub session_id: i32,
}
