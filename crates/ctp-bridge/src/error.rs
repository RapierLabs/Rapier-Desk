use thiserror::Error;

#[derive(Debug, Error)]
pub enum BridgeError {
    #[error("CTP returned error {code}: {message}")]
    Ctp { code: i32, message: String },

    #[error("engine channel closed")]
    ChannelClosed,
}
