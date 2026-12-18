use serde::{Deserialize, Serialize};

use crate::types::{
    CtpApiSource, CtpDirection, CtpHedgeFlag, CtpOffsetFlag, CtpOrderPriceType, CtpOrderStatus,
    CtpPosiDirection, CtpPositionDate,
};

/// Decoded UTF-8 error information returned by CTP (`CThostFtdcRspInfoField`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CtpErrorInfo {
    pub error_id: i32,
    pub error_msg: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginInfo {
    pub trading_day: String,
    pub login_time: String,
    pub broker_id: String,
    pub user_id: String,
    pub system_name: String,
    pub front_id: i32,
    pub session_id: i32,
    pub max_order_ref: String,
    pub shfe_time: String,
    pub dce_time: String,
    pub czce_time: String,
    pub ffex_time: String,
    pub ine_time: String,
    pub gfex_time: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstrumentInfo {
    pub instrument_id: String,
    pub exchange_id: String,
    pub instrument_name: String,
    pub product_id: String,
    pub product_class: char,
    pub volume_multiple: i32,
    pub price_tick: f64,
    pub long_margin_ratio: f64,
    pub short_margin_ratio: f64,
    pub max_market_order_volume: i32,
    pub min_market_order_volume: i32,
    pub max_limit_order_volume: i32,
    pub min_limit_order_volume: i32,
    pub is_trading: bool,
    pub expire_date: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradingAccountInfo {
    pub broker_id: String,
    pub account_id: String,
    pub trading_day: String,
    pub currency_id: String,
    pub pre_balance: f64,
    pub deposit: f64,
    pub withdraw: f64,
    pub frozen_margin: f64,
    pub frozen_cash: f64,
    pub frozen_commission: f64,
    pub curr_margin: f64,
    pub commission: f64,
    pub close_profit: f64,
    pub position_profit: f64,
    pub balance: f64,
    pub available: f64,
    pub withdraw_quota: f64,
    pub exchange_margin: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InvestorPositionInfo {
    pub instrument_id: String,
    pub exchange_id: String,
    pub broker_id: String,
    pub investor_id: String,
    pub posi_direction: CtpPosiDirection,
    pub hedge_flag: CtpHedgeFlag,
    pub position_date: CtpPositionDate,
    pub yd_position: i32,
    pub position: i32,
    pub today_position: i32,
    pub long_frozen: i32,
    pub short_frozen: i32,
    pub open_volume: i32,
    pub close_volume: i32,
    pub position_cost: f64,
    pub open_cost: f64,
    pub use_margin: f64,
    pub frozen_margin: f64,
    pub frozen_commission: f64,
    pub commission: f64,
    pub close_profit: f64,
    pub position_profit: f64,
    pub pre_settlement_price: f64,
    pub settlement_price: f64,
    pub trading_day: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InvestorPositionDetailInfo {
    pub instrument_id: String,
    pub exchange_id: String,
    pub broker_id: String,
    pub investor_id: String,
    pub hedge_flag: CtpHedgeFlag,
    pub direction: CtpDirection,
    pub open_date: String,
    pub trade_id: String,
    pub volume: i32,
    pub open_price: f64,
    pub trading_day: String,
    pub close_profit_by_date: f64,
    pub close_profit_by_trade: f64,
    pub position_profit_by_date: f64,
    pub position_profit_by_trade: f64,
    pub margin: f64,
    pub exch_margin: f64,
    pub last_settlement_price: f64,
    pub settlement_price: f64,
    pub close_volume: i32,
    pub close_amount: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderInfo {
    pub broker_id: String,
    pub investor_id: String,
    pub instrument_id: String,
    pub exchange_id: String,
    pub order_ref: String,
    pub order_sys_id: String,
    pub order_local_id: String,
    pub order_price_type: CtpOrderPriceType,
    pub direction: CtpDirection,
    pub offset_flag: CtpOffsetFlag,
    pub hedge_flag: CtpHedgeFlag,
    pub limit_price: f64,
    pub volume_total_original: i32,
    pub volume_traded: i32,
    pub volume_total: i32,
    pub order_status: CtpOrderStatus,
    pub front_id: i32,
    pub session_id: i32,
    pub request_id: i32,
    pub trading_day: String,
    pub insert_date: String,
    pub insert_time: String,
    pub update_time: String,
    pub cancel_time: String,
    pub status_msg: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeInfo {
    pub broker_id: String,
    pub investor_id: String,
    pub instrument_id: String,
    pub exchange_id: String,
    pub order_ref: String,
    pub order_sys_id: String,
    pub trade_id: String,
    pub direction: CtpDirection,
    pub offset_flag: CtpOffsetFlag,
    pub hedge_flag: CtpHedgeFlag,
    pub price: f64,
    pub volume: i32,
    pub trading_day: String,
    pub trade_date: String,
    pub trade_time: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DepthMarketData {
    pub trading_day: String,
    pub action_day: String,
    pub instrument_id: String,
    pub exchange_id: String,
    pub update_time: String,
    pub update_millisec: i32,
    pub last_price: f64,
    pub pre_settlement_price: f64,
    pub pre_close_price: f64,
    pub pre_open_interest: f64,
    pub open_price: f64,
    pub highest_price: f64,
    pub lowest_price: f64,
    pub volume: i32,
    pub turnover: f64,
    pub open_interest: f64,
    pub close_price: f64,
    pub settlement_price: f64,
    pub upper_limit_price: f64,
    pub lower_limit_price: f64,
    pub average_price: f64,
    pub bid_prices: [f64; 5],
    pub bid_volumes: [i32; 5],
    pub ask_prices: [f64; 5],
    pub ask_volumes: [i32; 5],
}

/// All normalized, UTF-8 events emitted by a `CtpGateway` over a bounded `crossbeam-channel`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CtpEvent {
    TraderFrontConnected,
    TraderFrontDisconnected {
        reason: i32,
    },
    TraderHeartBeatWarning {
        time_lapse: i32,
    },
    MdFrontConnected,
    MdFrontDisconnected {
        reason: i32,
    },
    MdHeartBeatWarning {
        time_lapse: i32,
    },
    RspAuthenticate {
        broker_id: String,
        user_id: String,
        app_id: String,
        request_id: i32,
        error: Option<CtpErrorInfo>,
    },
    RspTraderLogin {
        data: Option<LoginInfo>,
        request_id: i32,
        error: Option<CtpErrorInfo>,
    },
    RspMdLogin {
        data: Option<LoginInfo>,
        request_id: i32,
        error: Option<CtpErrorInfo>,
    },
    RspPasswordUpdate {
        broker_id: String,
        user_id: String,
        request_id: i32,
        error: Option<CtpErrorInfo>,
    },
    RspQrySettlementInfo {
        trading_day: String,
        settlement_id: i32,
        sequence_no: i32,
        content: String,
        request_id: i32,
        is_last: bool,
        error: Option<CtpErrorInfo>,
    },
    RspSettlementInfoConfirm {
        broker_id: String,
        investor_id: String,
        confirm_date: String,
        confirm_time: String,
        request_id: i32,
        error: Option<CtpErrorInfo>,
    },
    RspQryInstrument {
        data: Option<InstrumentInfo>,
        request_id: i32,
        is_last: bool,
        error: Option<CtpErrorInfo>,
    },
    RspQryTradingAccount {
        data: Option<TradingAccountInfo>,
        request_id: i32,
        is_last: bool,
        error: Option<CtpErrorInfo>,
    },
    RspQryInvestorPosition {
        data: Option<InvestorPositionInfo>,
        request_id: i32,
        is_last: bool,
        error: Option<CtpErrorInfo>,
    },
    RspQryInvestorPositionDetail {
        data: Option<InvestorPositionDetailInfo>,
        request_id: i32,
        is_last: bool,
        error: Option<CtpErrorInfo>,
    },
    RspQryOrder {
        data: Option<OrderInfo>,
        request_id: i32,
        is_last: bool,
        error: Option<CtpErrorInfo>,
    },
    RspQryTrade {
        data: Option<TradeInfo>,
        request_id: i32,
        is_last: bool,
        error: Option<CtpErrorInfo>,
    },
    RspOrderInsert {
        instrument_id: String,
        exchange_id: String,
        order_ref: String,
        request_id: i32,
        error: Option<CtpErrorInfo>,
    },
    ErrRtnOrderInsert {
        instrument_id: String,
        exchange_id: String,
        order_ref: String,
        error: Option<CtpErrorInfo>,
    },
    RspOrderAction {
        instrument_id: String,
        exchange_id: String,
        order_ref: String,
        order_sys_id: String,
        request_id: i32,
        error: Option<CtpErrorInfo>,
    },
    ErrRtnOrderAction {
        instrument_id: String,
        exchange_id: String,
        order_ref: String,
        order_sys_id: String,
        status_msg: String,
        error: Option<CtpErrorInfo>,
    },
    RtnOrder(OrderInfo),
    RtnTrade(TradeInfo),
    RspSubMarketData {
        instrument_id: String,
        request_id: i32,
        is_last: bool,
        error: Option<CtpErrorInfo>,
    },
    RspUnSubMarketData {
        instrument_id: String,
        request_id: i32,
        is_last: bool,
        error: Option<CtpErrorInfo>,
    },
    RtnDepthMarketData(DepthMarketData),
    RspError {
        source: CtpApiSource,
        request_id: i32,
        error: CtpErrorInfo,
    },
}
