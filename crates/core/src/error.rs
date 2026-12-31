use thiserror::Error;

/// Unified error type for `rapier-core` domain operations.
#[derive(Debug, Error)]
pub enum CoreError {
    #[error("invalid price tick: {0} (must be finite and positive)")]
    InvalidPriceTick(f64),

    #[error("invalid price: {0} (must be finite)")]
    InvalidPrice(f64),

    #[error("invalid order volume: {0} (must be > 0)")]
    InvalidVolume(i32),

    #[error("requested volume {requested} exceeds max allowed {max_allowed}")]
    VolumeExceedsMax { requested: i32, max_allowed: i32 },

    #[error("missing valid market price for {mode} pricing on {instrument_id}")]
    MissingMarketPrice {
        mode: &'static str,
        instrument_id: String,
    },

    #[error(
        "insufficient closeable position for {instrument_id}: requested {requested}, available {available}"
    )]
    InsufficientPosition {
        instrument_id: String,
        requested: i32,
        available: i32,
    },

    #[error("order ticket is already pending submission for {instrument_id}")]
    OrderTicketPending { instrument_id: String },

    #[error("invalid trading day '{0}' (expected YYYYMMDD)")]
    InvalidTradingDay(String),

    #[error("invalid session timestamp: {0}")]
    InvalidSessionTime(String),

    #[error("failed to parse brokers.xml: {0}")]
    BrokerXmlParse(String),

    #[error("configuration I/O error: {0}")]
    ConfigIo(#[from] std::io::Error),

    #[error("failed to serialize configuration: {0}")]
    ConfigSerialize(String),

    #[error("failed to deserialize configuration: {0}")]
    ConfigDeserialize(String),

    #[error("unable to determine OS standard application data directory")]
    ConfigDirUnavailable,

    #[error("credential store error: {0}")]
    CredentialStore(String),
}
