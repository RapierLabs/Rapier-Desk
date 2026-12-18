use std::time::Duration;

use thiserror::Error;

/// Errors returned by the `rapier-ctp-bridge` crate.
#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("CTP returned error {code}: {message}")]
    Ctp { code: i32, message: String },

    #[error("CTP request `{operation}` failed with code {code}")]
    RequestFailed { operation: &'static str, code: i32 },

    #[error("gateway is not connected")]
    NotConnected,

    #[error("gateway is already connected")]
    AlreadyConnected,

    #[error("settlement info has not been confirmed for this session")]
    SettlementNotConfirmed,

    #[error("outbound query rate-limited; retry after {retry_after:?}")]
    RateLimited { retry_after: Duration },

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("engine event channel closed")]
    ChannelClosed,

    #[error("internal bridge error: {0}")]
    Internal(String),
}
