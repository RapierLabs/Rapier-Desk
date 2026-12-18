use crossbeam_channel::Receiver;

use crate::BridgeError;
use crate::events::CtpEvent;
use crate::types::{
    AuthenticateRequest, LoginRequest, OrderActionRequest, OrderInsertRequest,
    PasswordUpdateRequest, QueryFilter,
};

/// Unified trait abstracting both the native SFIT CTP SDK (`NativeCtpGateway`)
/// and the deterministic offline simulator (`SimCtpGateway`).
pub trait CtpGateway: Send + Sync {
    /// Initialize and connect to the configured trade and market data fronts.
    fn connect(&self) -> Result<(), BridgeError>;

    /// Gracefully disconnect and release underlying handles.
    fn disconnect(&self) -> Result<(), BridgeError>;

    /// Look-through authentication (`ReqAuthenticate`). Returns the assigned `request_id`.
    fn authenticate(&self, req: &AuthenticateRequest) -> Result<i32, BridgeError>;

    /// Log in to the Trader front (`ReqUserLogin`). Returns the assigned `request_id`.
    fn login_trader(&self, req: &LoginRequest) -> Result<i32, BridgeError>;

    /// Log in to the Market Data front (`ReqUserLogin`). Returns the assigned `request_id`.
    fn login_md(&self, req: &LoginRequest) -> Result<i32, BridgeError>;

    /// Update trading password (`ReqUserPasswordUpdate`). Returns the assigned `request_id`.
    fn update_password(&self, req: &PasswordUpdateRequest) -> Result<i32, BridgeError>;

    /// Query daily settlement statement (`ReqQrySettlementInfo`). Subject to query rate limiting.
    fn query_settlement_info(&self, trading_day: Option<&str>) -> Result<i32, BridgeError>;

    /// Confirm daily settlement statement (`ReqSettlementInfoConfirm`).
    fn confirm_settlement_info(&self) -> Result<i32, BridgeError>;

    /// Query contract dictionary (`ReqQryInstrument`). Subject to query rate limiting.
    fn query_instruments(&self, filter: &QueryFilter) -> Result<i32, BridgeError>;

    /// Query trading account snapshot (`ReqQryTradingAccount`). Subject to query rate limiting.
    fn query_trading_account(&self) -> Result<i32, BridgeError>;

    /// Query investor position summaries (`ReqQryInvestorPosition`). Subject to query rate limiting.
    fn query_positions(&self, filter: &QueryFilter) -> Result<i32, BridgeError>;

    /// Query investor position details (`ReqQryInvestorPositionDetail`). Subject to query rate limiting.
    fn query_position_details(&self, filter: &QueryFilter) -> Result<i32, BridgeError>;

    /// Query orders (`ReqQryOrder`). Subject to query rate limiting.
    fn query_orders(&self, filter: &QueryFilter) -> Result<i32, BridgeError>;

    /// Query executed trades (`ReqQryTrade`). Subject to query rate limiting.
    fn query_trades(&self, filter: &QueryFilter) -> Result<i32, BridgeError>;

    /// Submit a new order (`ReqOrderInsert`).
    fn insert_order(&self, req: &OrderInsertRequest) -> Result<i32, BridgeError>;

    /// Cancel an active order (`ReqOrderAction`).
    fn cancel_order(&self, req: &OrderActionRequest) -> Result<i32, BridgeError>;

    /// Subscribe to real-time ticks for the given instrument IDs (`SubscribeMarketData`).
    fn subscribe_market_data(&self, instruments: &[String]) -> Result<(), BridgeError>;

    /// Unsubscribe from real-time ticks for the given instrument IDs (`UnSubscribeMarketData`).
    fn unsubscribe_market_data(&self, instruments: &[String]) -> Result<(), BridgeError>;

    /// Access the bounded event stream emitted by this gateway.
    fn events(&self) -> &Receiver<CtpEvent>;
}
