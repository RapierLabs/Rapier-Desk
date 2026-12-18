use std::ffi::{c_char, c_void};
use std::panic::{self, AssertUnwindSafe, UnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};

use crossbeam_channel::{Sender, TrySendError};

use crate::encoding::{cstr_ptr_to_utf8, sanitize_ctp_double};
use crate::events::{
    CtpErrorInfo, CtpEvent, DepthMarketData, InstrumentInfo, InvestorPositionDetailInfo,
    InvestorPositionInfo, LoginInfo, OrderInfo, TradeInfo, TradingAccountInfo,
};
use crate::types::{
    CtpApiSource, CtpDirection, CtpHedgeFlag, CtpOffsetFlag, CtpOrderPriceType, CtpOrderStatus,
    CtpPosiDirection, CtpPositionDate,
};

/* ---- Opaque Handles ---- */

#[repr(C)]
pub struct CtpTraderHandle {
    _private: [u8; 0],
}

#[repr(C)]
pub struct CtpMdHandle {
    _private: [u8; 0],
}

/* ---- Pure C ABI Callback & Request Structs (mirroring cpp/shim.h) ---- */

#[repr(C)]
pub struct CtpRspInfo {
    pub error_id: i32,
    pub error_msg: *const c_char,
}

#[repr(C)]
pub struct CtpRspAuthenticate {
    pub broker_id: *const c_char,
    pub user_id: *const c_char,
    pub app_id: *const c_char,
    pub app_type: c_char,
}

#[repr(C)]
pub struct CtpRspUserLogin {
    pub trading_day: *const c_char,
    pub login_time: *const c_char,
    pub broker_id: *const c_char,
    pub user_id: *const c_char,
    pub system_name: *const c_char,
    pub front_id: i32,
    pub session_id: i32,
    pub max_order_ref: *const c_char,
    pub shfe_time: *const c_char,
    pub dce_time: *const c_char,
    pub czce_time: *const c_char,
    pub ffex_time: *const c_char,
    pub ine_time: *const c_char,
    pub gfex_time: *const c_char,
}

#[repr(C)]
pub struct CtpUserPasswordUpdate {
    pub broker_id: *const c_char,
    pub user_id: *const c_char,
}

#[repr(C)]
pub struct CtpSettlementInfo {
    pub trading_day: *const c_char,
    pub settlement_id: i32,
    pub broker_id: *const c_char,
    pub investor_id: *const c_char,
    pub sequence_no: i32,
    pub content: *const c_char,
}

#[repr(C)]
pub struct CtpSettlementInfoConfirm {
    pub broker_id: *const c_char,
    pub investor_id: *const c_char,
    pub confirm_date: *const c_char,
    pub confirm_time: *const c_char,
    pub settlement_id: i32,
}

#[repr(C)]
pub struct CtpInstrument {
    pub instrument_id: *const c_char,
    pub exchange_id: *const c_char,
    pub instrument_name: *const c_char,
    pub product_id: *const c_char,
    pub product_class: c_char,
    pub volume_multiple: i32,
    pub price_tick: f64,
    pub long_margin_ratio: f64,
    pub short_margin_ratio: f64,
    pub max_market_order_volume: i32,
    pub min_market_order_volume: i32,
    pub max_limit_order_volume: i32,
    pub min_limit_order_volume: i32,
    pub is_trading: i32,
    pub expire_date: *const c_char,
}

#[repr(C)]
pub struct CtpTradingAccount {
    pub broker_id: *const c_char,
    pub account_id: *const c_char,
    pub trading_day: *const c_char,
    pub currency_id: *const c_char,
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

#[repr(C)]
pub struct CtpInvestorPosition {
    pub instrument_id: *const c_char,
    pub exchange_id: *const c_char,
    pub broker_id: *const c_char,
    pub investor_id: *const c_char,
    pub posi_direction: c_char,
    pub hedge_flag: c_char,
    pub position_date: c_char,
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
    pub trading_day: *const c_char,
}

#[repr(C)]
pub struct CtpInvestorPositionDetail {
    pub instrument_id: *const c_char,
    pub exchange_id: *const c_char,
    pub broker_id: *const c_char,
    pub investor_id: *const c_char,
    pub hedge_flag: c_char,
    pub direction: c_char,
    pub open_date: *const c_char,
    pub trade_id: *const c_char,
    pub volume: i32,
    pub open_price: f64,
    pub trading_day: *const c_char,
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

#[repr(C)]
pub struct CtpOrder {
    pub broker_id: *const c_char,
    pub investor_id: *const c_char,
    pub instrument_id: *const c_char,
    pub exchange_id: *const c_char,
    pub order_ref: *const c_char,
    pub order_sys_id: *const c_char,
    pub order_local_id: *const c_char,
    pub order_price_type: c_char,
    pub direction: c_char,
    pub offset_flag: c_char,
    pub hedge_flag: c_char,
    pub limit_price: f64,
    pub volume_total_original: i32,
    pub volume_traded: i32,
    pub volume_total: i32,
    pub order_status: c_char,
    pub order_submit_status: c_char,
    pub front_id: i32,
    pub session_id: i32,
    pub request_id: i32,
    pub trading_day: *const c_char,
    pub insert_date: *const c_char,
    pub insert_time: *const c_char,
    pub update_time: *const c_char,
    pub cancel_time: *const c_char,
    pub status_msg: *const c_char,
}

#[repr(C)]
pub struct CtpTrade {
    pub broker_id: *const c_char,
    pub investor_id: *const c_char,
    pub instrument_id: *const c_char,
    pub exchange_id: *const c_char,
    pub order_ref: *const c_char,
    pub order_sys_id: *const c_char,
    pub trade_id: *const c_char,
    pub direction: c_char,
    pub offset_flag: c_char,
    pub hedge_flag: c_char,
    pub price: f64,
    pub volume: i32,
    pub trading_day: *const c_char,
    pub trade_date: *const c_char,
    pub trade_time: *const c_char,
}

#[repr(C)]
pub struct CtpInputOrderRsp {
    pub instrument_id: *const c_char,
    pub exchange_id: *const c_char,
    pub order_ref: *const c_char,
    pub direction: c_char,
    pub offset_flag: c_char,
    pub limit_price: f64,
    pub volume_total_original: i32,
    pub request_id: i32,
}

#[repr(C)]
pub struct CtpOrderActionRsp {
    pub instrument_id: *const c_char,
    pub exchange_id: *const c_char,
    pub order_ref: *const c_char,
    pub order_sys_id: *const c_char,
    pub front_id: i32,
    pub session_id: i32,
    pub request_id: i32,
    pub status_msg: *const c_char,
}

#[repr(C)]
pub struct CtpDepthMarketData {
    pub trading_day: *const c_char,
    pub action_day: *const c_char,
    pub instrument_id: *const c_char,
    pub exchange_id: *const c_char,
    pub update_time: *const c_char,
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

#[repr(C)]
pub struct CtpReqAuthenticate {
    pub broker_id: *const c_char,
    pub user_id: *const c_char,
    pub user_product_info: *const c_char,
    pub auth_code: *const c_char,
    pub app_id: *const c_char,
}

#[repr(C)]
pub struct CtpReqUserLogin {
    pub broker_id: *const c_char,
    pub user_id: *const c_char,
    pub password: *const c_char,
    pub user_product_info: *const c_char,
}

#[repr(C)]
pub struct CtpReqUserPasswordUpdate {
    pub broker_id: *const c_char,
    pub user_id: *const c_char,
    pub old_password: *const c_char,
    pub new_password: *const c_char,
}

#[repr(C)]
pub struct CtpReqOrderInsert {
    pub broker_id: *const c_char,
    pub investor_id: *const c_char,
    pub instrument_id: *const c_char,
    pub exchange_id: *const c_char,
    pub order_ref: *const c_char,
    pub order_price_type: c_char,
    pub direction: c_char,
    pub offset_flag: c_char,
    pub hedge_flag: c_char,
    pub limit_price: f64,
    pub volume_total_original: i32,
    pub time_condition: c_char,
    pub volume_condition: c_char,
    pub min_volume: i32,
    pub contingent_condition: c_char,
    pub stop_price: f64,
    pub force_close_reason: c_char,
    pub is_auto_suspend: i32,
    pub user_force_close: i32,
    pub request_id: i32,
}

#[repr(C)]
pub struct CtpReqOrderAction {
    pub broker_id: *const c_char,
    pub investor_id: *const c_char,
    pub instrument_id: *const c_char,
    pub exchange_id: *const c_char,
    pub order_ref: *const c_char,
    pub order_sys_id: *const c_char,
    pub front_id: i32,
    pub session_id: i32,
    pub action_flag: c_char,
    pub limit_price: f64,
    pub volume_change: i32,
    pub user_id: *const c_char,
    pub request_id: i32,
}

#[repr(C)]
pub struct CtpTraderCallbacks {
    pub on_front_connected: Option<unsafe extern "C" fn(*mut c_void)>,
    pub on_front_disconnected: Option<unsafe extern "C" fn(*mut c_void, i32)>,
    pub on_heart_beat_warning: Option<unsafe extern "C" fn(*mut c_void, i32)>,
    pub on_rsp_authenticate: Option<
        unsafe extern "C" fn(*mut c_void, *const CtpRspAuthenticate, *const CtpRspInfo, i32, bool),
    >,
    pub on_rsp_user_login: Option<
        unsafe extern "C" fn(*mut c_void, *const CtpRspUserLogin, *const CtpRspInfo, i32, bool),
    >,
    pub on_rsp_user_password_update: Option<
        unsafe extern "C" fn(
            *mut c_void,
            *const CtpUserPasswordUpdate,
            *const CtpRspInfo,
            i32,
            bool,
        ),
    >,
    pub on_rsp_qry_settlement_info: Option<
        unsafe extern "C" fn(*mut c_void, *const CtpSettlementInfo, *const CtpRspInfo, i32, bool),
    >,
    pub on_rsp_settlement_info_confirm: Option<
        unsafe extern "C" fn(
            *mut c_void,
            *const CtpSettlementInfoConfirm,
            *const CtpRspInfo,
            i32,
            bool,
        ),
    >,
    pub on_rsp_qry_instrument: Option<
        unsafe extern "C" fn(*mut c_void, *const CtpInstrument, *const CtpRspInfo, i32, bool),
    >,
    pub on_rsp_qry_trading_account: Option<
        unsafe extern "C" fn(*mut c_void, *const CtpTradingAccount, *const CtpRspInfo, i32, bool),
    >,
    pub on_rsp_qry_investor_position: Option<
        unsafe extern "C" fn(*mut c_void, *const CtpInvestorPosition, *const CtpRspInfo, i32, bool),
    >,
    pub on_rsp_qry_investor_position_detail: Option<
        unsafe extern "C" fn(
            *mut c_void,
            *const CtpInvestorPositionDetail,
            *const CtpRspInfo,
            i32,
            bool,
        ),
    >,
    pub on_rsp_qry_order:
        Option<unsafe extern "C" fn(*mut c_void, *const CtpOrder, *const CtpRspInfo, i32, bool)>,
    pub on_rsp_qry_trade:
        Option<unsafe extern "C" fn(*mut c_void, *const CtpTrade, *const CtpRspInfo, i32, bool)>,
    pub on_rsp_order_insert: Option<
        unsafe extern "C" fn(*mut c_void, *const CtpInputOrderRsp, *const CtpRspInfo, i32, bool),
    >,
    pub on_err_rtn_order_insert:
        Option<unsafe extern "C" fn(*mut c_void, *const CtpInputOrderRsp, *const CtpRspInfo)>,
    pub on_rsp_order_action: Option<
        unsafe extern "C" fn(*mut c_void, *const CtpOrderActionRsp, *const CtpRspInfo, i32, bool),
    >,
    pub on_err_rtn_order_action:
        Option<unsafe extern "C" fn(*mut c_void, *const CtpOrderActionRsp, *const CtpRspInfo)>,
    pub on_rtn_order: Option<unsafe extern "C" fn(*mut c_void, *const CtpOrder)>,
    pub on_rtn_trade: Option<unsafe extern "C" fn(*mut c_void, *const CtpTrade)>,
    pub on_rsp_error: Option<unsafe extern "C" fn(*mut c_void, *const CtpRspInfo, i32, bool)>,
}

#[repr(C)]
pub struct CtpMdCallbacks {
    pub on_front_connected: Option<unsafe extern "C" fn(*mut c_void)>,
    pub on_front_disconnected: Option<unsafe extern "C" fn(*mut c_void, i32)>,
    pub on_heart_beat_warning: Option<unsafe extern "C" fn(*mut c_void, i32)>,
    pub on_rsp_user_login: Option<
        unsafe extern "C" fn(*mut c_void, *const CtpRspUserLogin, *const CtpRspInfo, i32, bool),
    >,
    pub on_rsp_sub_market_data:
        Option<unsafe extern "C" fn(*mut c_void, *const c_char, *const CtpRspInfo, i32, bool)>,
    pub on_rsp_unsub_market_data:
        Option<unsafe extern "C" fn(*mut c_void, *const c_char, *const CtpRspInfo, i32, bool)>,
    pub on_rtn_depth_market_data:
        Option<unsafe extern "C" fn(*mut c_void, *const CtpDepthMarketData)>,
    pub on_rsp_error: Option<unsafe extern "C" fn(*mut c_void, *const CtpRspInfo, i32, bool)>,
}

unsafe extern "C" {
    pub fn ctp_trader_api_version() -> *const c_char;
    pub fn ctp_md_api_version() -> *const c_char;

    pub fn ctp_trader_create(
        flow_path: *const c_char,
        is_production_mode: bool,
        callbacks: *const CtpTraderCallbacks,
        user_data: *mut c_void,
    ) -> *mut CtpTraderHandle;
    pub fn ctp_trader_register_front(handle: *mut CtpTraderHandle, front_addr: *const c_char);
    pub fn ctp_trader_subscribe_topics(
        handle: *mut CtpTraderHandle,
        private_resume_type: i32,
        public_resume_type: i32,
    );
    pub fn ctp_trader_init(handle: *mut CtpTraderHandle);
    pub fn ctp_trader_destroy(handle: *mut CtpTraderHandle);

    pub fn ctp_trader_req_authenticate(
        handle: *mut CtpTraderHandle,
        req: *const CtpReqAuthenticate,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_user_login(
        handle: *mut CtpTraderHandle,
        req: *const CtpReqUserLogin,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_user_password_update(
        handle: *mut CtpTraderHandle,
        req: *const CtpReqUserPasswordUpdate,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_qry_settlement_info(
        handle: *mut CtpTraderHandle,
        broker_id: *const c_char,
        investor_id: *const c_char,
        trading_day: *const c_char,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_settlement_info_confirm(
        handle: *mut CtpTraderHandle,
        broker_id: *const c_char,
        investor_id: *const c_char,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_qry_instrument(
        handle: *mut CtpTraderHandle,
        instrument_id: *const c_char,
        exchange_id: *const c_char,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_qry_trading_account(
        handle: *mut CtpTraderHandle,
        broker_id: *const c_char,
        investor_id: *const c_char,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_qry_investor_position(
        handle: *mut CtpTraderHandle,
        broker_id: *const c_char,
        investor_id: *const c_char,
        instrument_id: *const c_char,
        exchange_id: *const c_char,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_qry_investor_position_detail(
        handle: *mut CtpTraderHandle,
        broker_id: *const c_char,
        investor_id: *const c_char,
        instrument_id: *const c_char,
        exchange_id: *const c_char,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_qry_order(
        handle: *mut CtpTraderHandle,
        broker_id: *const c_char,
        investor_id: *const c_char,
        instrument_id: *const c_char,
        exchange_id: *const c_char,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_qry_trade(
        handle: *mut CtpTraderHandle,
        broker_id: *const c_char,
        investor_id: *const c_char,
        instrument_id: *const c_char,
        exchange_id: *const c_char,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_order_insert(
        handle: *mut CtpTraderHandle,
        req: *const CtpReqOrderInsert,
        request_id: i32,
    ) -> i32;
    pub fn ctp_trader_req_order_action(
        handle: *mut CtpTraderHandle,
        req: *const CtpReqOrderAction,
        request_id: i32,
    ) -> i32;

    pub fn ctp_md_create(
        flow_path: *const c_char,
        is_using_udp: bool,
        is_multicast: bool,
        is_production_mode: bool,
        callbacks: *const CtpMdCallbacks,
        user_data: *mut c_void,
    ) -> *mut CtpMdHandle;
    pub fn ctp_md_register_front(handle: *mut CtpMdHandle, front_addr: *const c_char);
    pub fn ctp_md_init(handle: *mut CtpMdHandle);
    pub fn ctp_md_destroy(handle: *mut CtpMdHandle);
    pub fn ctp_md_req_user_login(
        handle: *mut CtpMdHandle,
        req: *const CtpReqUserLogin,
        request_id: i32,
    ) -> i32;
    pub fn ctp_md_subscribe_market_data(
        handle: *mut CtpMdHandle,
        instruments: *const *const c_char,
        count: i32,
    ) -> i32;
    pub fn ctp_md_unsubscribe_market_data(
        handle: *mut CtpMdHandle,
        instruments: *const *const c_char,
        count: i32,
    ) -> i32;
}

/// Guard for `extern "C"` callback entry points so panics never unwind across FFI.
/// Returns `true` if the closure completed normally, `false` if a panic was caught.
pub fn guard_callback<F: FnOnce() + UnwindSafe>(f: F) -> bool {
    match panic::catch_unwind(f) {
        Ok(()) => true,
        Err(payload) => {
            tracing::error!(?payload, "panic caught at CTP FFI callback boundary");
            false
        }
    }
}

pub fn trader_api_version() -> String {
    // SAFETY: `ctp_trader_api_version` returns a static NUL-terminated C string from CTP SDK.
    unsafe { cstr_ptr_to_utf8(ctp_trader_api_version()) }
}

pub fn md_api_version() -> String {
    // SAFETY: `ctp_md_api_version` returns a static NUL-terminated C string from CTP SDK.
    unsafe { cstr_ptr_to_utf8(ctp_md_api_version()) }
}

/// Shared callback context passed as `user_data` to both Trader and MD SPIs.
pub struct CallbackContext {
    tx: Sender<CtpEvent>,
    dropped_events: AtomicU64,
}

impl CallbackContext {
    pub fn new(tx: Sender<CtpEvent>) -> Self {
        Self {
            tx,
            dropped_events: AtomicU64::new(0),
        }
    }

    /// Non-blocking push into the bounded channel so CTP callback threads never stall.
    pub fn try_emit(&self, event: CtpEvent) {
        match self.tx.try_send(event) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) => {
                let total = self.dropped_events.fetch_add(1, Ordering::Relaxed) + 1;
                if total == 1 || total.is_multiple_of(1000) {
                    tracing::warn!(
                        dropped_events = total,
                        "CTP event channel full; dropping event to avoid blocking SDK thread"
                    );
                }
            }
            Err(TrySendError::Disconnected(_)) => {
                tracing::debug!("CTP event receiver disconnected");
            }
        }
    }

    pub fn dropped_events(&self) -> u64 {
        self.dropped_events.load(Ordering::Relaxed)
    }
}

/* ---- Conversion Helpers ---- */

unsafe fn decode_rsp_info(ptr: *const CtpRspInfo) -> Option<CtpErrorInfo> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` is non-null and valid for callback duration.
    let info = unsafe { &*ptr };
    if info.error_id == 0 {
        None
    } else {
        Some(CtpErrorInfo {
            error_id: info.error_id,
            error_msg: unsafe { cstr_ptr_to_utf8(info.error_msg) },
        })
    }
}

unsafe fn decode_login(ptr: *const CtpRspUserLogin) -> Option<LoginInfo> {
    if ptr.is_null() {
        return None;
    }
    let d = unsafe { &*ptr };
    Some(LoginInfo {
        trading_day: unsafe { cstr_ptr_to_utf8(d.trading_day) },
        login_time: unsafe { cstr_ptr_to_utf8(d.login_time) },
        broker_id: unsafe { cstr_ptr_to_utf8(d.broker_id) },
        user_id: unsafe { cstr_ptr_to_utf8(d.user_id) },
        system_name: unsafe { cstr_ptr_to_utf8(d.system_name) },
        front_id: d.front_id,
        session_id: d.session_id,
        max_order_ref: unsafe { cstr_ptr_to_utf8(d.max_order_ref) },
        shfe_time: unsafe { cstr_ptr_to_utf8(d.shfe_time) },
        dce_time: unsafe { cstr_ptr_to_utf8(d.dce_time) },
        czce_time: unsafe { cstr_ptr_to_utf8(d.czce_time) },
        ffex_time: unsafe { cstr_ptr_to_utf8(d.ffex_time) },
        ine_time: unsafe { cstr_ptr_to_utf8(d.ine_time) },
        gfex_time: unsafe { cstr_ptr_to_utf8(d.gfex_time) },
    })
}

unsafe fn decode_order(ptr: *const CtpOrder) -> Option<OrderInfo> {
    if ptr.is_null() {
        return None;
    }
    let d = unsafe { &*ptr };
    Some(OrderInfo {
        broker_id: unsafe { cstr_ptr_to_utf8(d.broker_id) },
        investor_id: unsafe { cstr_ptr_to_utf8(d.investor_id) },
        instrument_id: unsafe { cstr_ptr_to_utf8(d.instrument_id) },
        exchange_id: unsafe { cstr_ptr_to_utf8(d.exchange_id) },
        order_ref: unsafe { cstr_ptr_to_utf8(d.order_ref) },
        order_sys_id: unsafe { cstr_ptr_to_utf8(d.order_sys_id) },
        order_local_id: unsafe { cstr_ptr_to_utf8(d.order_local_id) },
        order_price_type: CtpOrderPriceType::from_ctp_char(d.order_price_type as u8),
        direction: CtpDirection::from_ctp_char(d.direction as u8),
        offset_flag: CtpOffsetFlag::from_ctp_char(d.offset_flag as u8),
        hedge_flag: CtpHedgeFlag::from_ctp_char(d.hedge_flag as u8),
        limit_price: sanitize_ctp_double(d.limit_price),
        volume_total_original: d.volume_total_original,
        volume_traded: d.volume_traded,
        volume_total: d.volume_total,
        order_status: CtpOrderStatus::from_ctp_char(d.order_status as u8),
        front_id: d.front_id,
        session_id: d.session_id,
        request_id: d.request_id,
        trading_day: unsafe { cstr_ptr_to_utf8(d.trading_day) },
        insert_date: unsafe { cstr_ptr_to_utf8(d.insert_date) },
        insert_time: unsafe { cstr_ptr_to_utf8(d.insert_time) },
        update_time: unsafe { cstr_ptr_to_utf8(d.update_time) },
        cancel_time: unsafe { cstr_ptr_to_utf8(d.cancel_time) },
        status_msg: unsafe { cstr_ptr_to_utf8(d.status_msg) },
    })
}

unsafe fn decode_trade(ptr: *const CtpTrade) -> Option<TradeInfo> {
    if ptr.is_null() {
        return None;
    }
    let d = unsafe { &*ptr };
    Some(TradeInfo {
        broker_id: unsafe { cstr_ptr_to_utf8(d.broker_id) },
        investor_id: unsafe { cstr_ptr_to_utf8(d.investor_id) },
        instrument_id: unsafe { cstr_ptr_to_utf8(d.instrument_id) },
        exchange_id: unsafe { cstr_ptr_to_utf8(d.exchange_id) },
        order_ref: unsafe { cstr_ptr_to_utf8(d.order_ref) },
        order_sys_id: unsafe { cstr_ptr_to_utf8(d.order_sys_id) },
        trade_id: unsafe { cstr_ptr_to_utf8(d.trade_id) },
        direction: CtpDirection::from_ctp_char(d.direction as u8),
        offset_flag: CtpOffsetFlag::from_ctp_char(d.offset_flag as u8),
        hedge_flag: CtpHedgeFlag::from_ctp_char(d.hedge_flag as u8),
        price: sanitize_ctp_double(d.price),
        volume: d.volume,
        trading_day: unsafe { cstr_ptr_to_utf8(d.trading_day) },
        trade_date: unsafe { cstr_ptr_to_utf8(d.trade_date) },
        trade_time: unsafe { cstr_ptr_to_utf8(d.trade_time) },
    })
}

#[inline]
unsafe fn ctx_ref<'a>(user_data: *mut c_void) -> Option<&'a CallbackContext> {
    if user_data.is_null() {
        None
    } else {
        // SAFETY: `user_data` points to an alive `CallbackContext` owned by `NativeCtpGateway`.
        Some(unsafe { &*(user_data as *const CallbackContext) })
    }
}

/* ---- Trader extern "C" Callbacks (all wrapped in catch_unwind) ---- */

unsafe extern "C" fn cb_trader_front_connected(user_data: *mut c_void) {
    guard_callback(AssertUnwindSafe(|| {
        if let Some(ctx) = unsafe { ctx_ref(user_data) } {
            ctx.try_emit(CtpEvent::TraderFrontConnected);
        }
    }));
}

unsafe extern "C" fn cb_trader_front_disconnected(user_data: *mut c_void, reason: i32) {
    guard_callback(AssertUnwindSafe(|| {
        if let Some(ctx) = unsafe { ctx_ref(user_data) } {
            ctx.try_emit(CtpEvent::TraderFrontDisconnected { reason });
        }
    }));
}

unsafe extern "C" fn cb_trader_heartbeat_warning(user_data: *mut c_void, time_lapse: i32) {
    guard_callback(AssertUnwindSafe(|| {
        if let Some(ctx) = unsafe { ctx_ref(user_data) } {
            ctx.try_emit(CtpEvent::TraderHeartBeatWarning { time_lapse });
        }
    }));
}

unsafe extern "C" fn cb_trader_rsp_authenticate(
    user_data: *mut c_void,
    data: *const CtpRspAuthenticate,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    _is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let (broker_id, user_id, app_id) = if data.is_null() {
            (String::new(), String::new(), String::new())
        } else {
            let d = unsafe { &*data };
            (
                unsafe { cstr_ptr_to_utf8(d.broker_id) },
                unsafe { cstr_ptr_to_utf8(d.user_id) },
                unsafe { cstr_ptr_to_utf8(d.app_id) },
            )
        };
        ctx.try_emit(CtpEvent::RspAuthenticate {
            broker_id,
            user_id,
            app_id,
            request_id,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_user_login(
    user_data: *mut c_void,
    data: *const CtpRspUserLogin,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    _is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        ctx.try_emit(CtpEvent::RspTraderLogin {
            data: unsafe { decode_login(data) },
            request_id,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_password_update(
    user_data: *mut c_void,
    data: *const CtpUserPasswordUpdate,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    _is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let (broker_id, user_id) = if data.is_null() {
            (String::new(), String::new())
        } else {
            let d = unsafe { &*data };
            (
                unsafe { cstr_ptr_to_utf8(d.broker_id) },
                unsafe { cstr_ptr_to_utf8(d.user_id) },
            )
        };
        ctx.try_emit(CtpEvent::RspPasswordUpdate {
            broker_id,
            user_id,
            request_id,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_qry_settlement_info(
    user_data: *mut c_void,
    data: *const CtpSettlementInfo,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let (trading_day, settlement_id, sequence_no, content) = if data.is_null() {
            (String::new(), 0, 0, String::new())
        } else {
            let d = unsafe { &*data };
            (
                unsafe { cstr_ptr_to_utf8(d.trading_day) },
                d.settlement_id,
                d.sequence_no,
                unsafe { cstr_ptr_to_utf8(d.content) },
            )
        };
        ctx.try_emit(CtpEvent::RspQrySettlementInfo {
            trading_day,
            settlement_id,
            sequence_no,
            content,
            request_id,
            is_last,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_settlement_info_confirm(
    user_data: *mut c_void,
    data: *const CtpSettlementInfoConfirm,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    _is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let (broker_id, investor_id, confirm_date, confirm_time) = if data.is_null() {
            (String::new(), String::new(), String::new(), String::new())
        } else {
            let d = unsafe { &*data };
            (
                unsafe { cstr_ptr_to_utf8(d.broker_id) },
                unsafe { cstr_ptr_to_utf8(d.investor_id) },
                unsafe { cstr_ptr_to_utf8(d.confirm_date) },
                unsafe { cstr_ptr_to_utf8(d.confirm_time) },
            )
        };
        ctx.try_emit(CtpEvent::RspSettlementInfoConfirm {
            broker_id,
            investor_id,
            confirm_date,
            confirm_time,
            request_id,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_qry_instrument(
    user_data: *mut c_void,
    data: *const CtpInstrument,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let decoded = if data.is_null() {
            None
        } else {
            let d = unsafe { &*data };
            Some(InstrumentInfo {
                instrument_id: unsafe { cstr_ptr_to_utf8(d.instrument_id) },
                exchange_id: unsafe { cstr_ptr_to_utf8(d.exchange_id) },
                instrument_name: unsafe { cstr_ptr_to_utf8(d.instrument_name) },
                product_id: unsafe { cstr_ptr_to_utf8(d.product_id) },
                product_class: (d.product_class as u8) as char,
                volume_multiple: d.volume_multiple,
                price_tick: sanitize_ctp_double(d.price_tick),
                long_margin_ratio: sanitize_ctp_double(d.long_margin_ratio),
                short_margin_ratio: sanitize_ctp_double(d.short_margin_ratio),
                max_market_order_volume: d.max_market_order_volume,
                min_market_order_volume: d.min_market_order_volume,
                max_limit_order_volume: d.max_limit_order_volume,
                min_limit_order_volume: d.min_limit_order_volume,
                is_trading: d.is_trading != 0,
                expire_date: unsafe { cstr_ptr_to_utf8(d.expire_date) },
            })
        };
        ctx.try_emit(CtpEvent::RspQryInstrument {
            data: decoded,
            request_id,
            is_last,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_qry_trading_account(
    user_data: *mut c_void,
    data: *const CtpTradingAccount,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let decoded = if data.is_null() {
            None
        } else {
            let d = unsafe { &*data };
            Some(TradingAccountInfo {
                broker_id: unsafe { cstr_ptr_to_utf8(d.broker_id) },
                account_id: unsafe { cstr_ptr_to_utf8(d.account_id) },
                trading_day: unsafe { cstr_ptr_to_utf8(d.trading_day) },
                currency_id: unsafe { cstr_ptr_to_utf8(d.currency_id) },
                pre_balance: sanitize_ctp_double(d.pre_balance),
                deposit: sanitize_ctp_double(d.deposit),
                withdraw: sanitize_ctp_double(d.withdraw),
                frozen_margin: sanitize_ctp_double(d.frozen_margin),
                frozen_cash: sanitize_ctp_double(d.frozen_cash),
                frozen_commission: sanitize_ctp_double(d.frozen_commission),
                curr_margin: sanitize_ctp_double(d.curr_margin),
                commission: sanitize_ctp_double(d.commission),
                close_profit: sanitize_ctp_double(d.close_profit),
                position_profit: sanitize_ctp_double(d.position_profit),
                balance: sanitize_ctp_double(d.balance),
                available: sanitize_ctp_double(d.available),
                withdraw_quota: sanitize_ctp_double(d.withdraw_quota),
                exchange_margin: sanitize_ctp_double(d.exchange_margin),
            })
        };
        ctx.try_emit(CtpEvent::RspQryTradingAccount {
            data: decoded,
            request_id,
            is_last,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_qry_investor_position(
    user_data: *mut c_void,
    data: *const CtpInvestorPosition,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let decoded = if data.is_null() {
            None
        } else {
            let d = unsafe { &*data };
            Some(InvestorPositionInfo {
                instrument_id: unsafe { cstr_ptr_to_utf8(d.instrument_id) },
                exchange_id: unsafe { cstr_ptr_to_utf8(d.exchange_id) },
                broker_id: unsafe { cstr_ptr_to_utf8(d.broker_id) },
                investor_id: unsafe { cstr_ptr_to_utf8(d.investor_id) },
                posi_direction: CtpPosiDirection::from_ctp_char(d.posi_direction as u8),
                hedge_flag: CtpHedgeFlag::from_ctp_char(d.hedge_flag as u8),
                position_date: CtpPositionDate::from_ctp_char(d.position_date as u8),
                yd_position: d.yd_position,
                position: d.position,
                today_position: d.today_position,
                long_frozen: d.long_frozen,
                short_frozen: d.short_frozen,
                open_volume: d.open_volume,
                close_volume: d.close_volume,
                position_cost: sanitize_ctp_double(d.position_cost),
                open_cost: sanitize_ctp_double(d.open_cost),
                use_margin: sanitize_ctp_double(d.use_margin),
                frozen_margin: sanitize_ctp_double(d.frozen_margin),
                frozen_commission: sanitize_ctp_double(d.frozen_commission),
                commission: sanitize_ctp_double(d.commission),
                close_profit: sanitize_ctp_double(d.close_profit),
                position_profit: sanitize_ctp_double(d.position_profit),
                pre_settlement_price: sanitize_ctp_double(d.pre_settlement_price),
                settlement_price: sanitize_ctp_double(d.settlement_price),
                trading_day: unsafe { cstr_ptr_to_utf8(d.trading_day) },
            })
        };
        ctx.try_emit(CtpEvent::RspQryInvestorPosition {
            data: decoded,
            request_id,
            is_last,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_qry_investor_position_detail(
    user_data: *mut c_void,
    data: *const CtpInvestorPositionDetail,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let decoded = if data.is_null() {
            None
        } else {
            let d = unsafe { &*data };
            Some(InvestorPositionDetailInfo {
                instrument_id: unsafe { cstr_ptr_to_utf8(d.instrument_id) },
                exchange_id: unsafe { cstr_ptr_to_utf8(d.exchange_id) },
                broker_id: unsafe { cstr_ptr_to_utf8(d.broker_id) },
                investor_id: unsafe { cstr_ptr_to_utf8(d.investor_id) },
                hedge_flag: CtpHedgeFlag::from_ctp_char(d.hedge_flag as u8),
                direction: CtpDirection::from_ctp_char(d.direction as u8),
                open_date: unsafe { cstr_ptr_to_utf8(d.open_date) },
                trade_id: unsafe { cstr_ptr_to_utf8(d.trade_id) },
                volume: d.volume,
                open_price: sanitize_ctp_double(d.open_price),
                trading_day: unsafe { cstr_ptr_to_utf8(d.trading_day) },
                close_profit_by_date: sanitize_ctp_double(d.close_profit_by_date),
                close_profit_by_trade: sanitize_ctp_double(d.close_profit_by_trade),
                position_profit_by_date: sanitize_ctp_double(d.position_profit_by_date),
                position_profit_by_trade: sanitize_ctp_double(d.position_profit_by_trade),
                margin: sanitize_ctp_double(d.margin),
                exch_margin: sanitize_ctp_double(d.exch_margin),
                last_settlement_price: sanitize_ctp_double(d.last_settlement_price),
                settlement_price: sanitize_ctp_double(d.settlement_price),
                close_volume: d.close_volume,
                close_amount: sanitize_ctp_double(d.close_amount),
            })
        };
        ctx.try_emit(CtpEvent::RspQryInvestorPositionDetail {
            data: decoded,
            request_id,
            is_last,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_qry_order(
    user_data: *mut c_void,
    data: *const CtpOrder,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        ctx.try_emit(CtpEvent::RspQryOrder {
            data: unsafe { decode_order(data) },
            request_id,
            is_last,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_qry_trade(
    user_data: *mut c_void,
    data: *const CtpTrade,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        ctx.try_emit(CtpEvent::RspQryTrade {
            data: unsafe { decode_trade(data) },
            request_id,
            is_last,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_order_insert(
    user_data: *mut c_void,
    data: *const CtpInputOrderRsp,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    _is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let (instrument_id, exchange_id, order_ref) = if data.is_null() {
            (String::new(), String::new(), String::new())
        } else {
            let d = unsafe { &*data };
            (
                unsafe { cstr_ptr_to_utf8(d.instrument_id) },
                unsafe { cstr_ptr_to_utf8(d.exchange_id) },
                unsafe { cstr_ptr_to_utf8(d.order_ref) },
            )
        };
        ctx.try_emit(CtpEvent::RspOrderInsert {
            instrument_id,
            exchange_id,
            order_ref,
            request_id,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_err_rtn_order_insert(
    user_data: *mut c_void,
    data: *const CtpInputOrderRsp,
    rsp_info: *const CtpRspInfo,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let (instrument_id, exchange_id, order_ref) = if data.is_null() {
            (String::new(), String::new(), String::new())
        } else {
            let d = unsafe { &*data };
            (
                unsafe { cstr_ptr_to_utf8(d.instrument_id) },
                unsafe { cstr_ptr_to_utf8(d.exchange_id) },
                unsafe { cstr_ptr_to_utf8(d.order_ref) },
            )
        };
        ctx.try_emit(CtpEvent::ErrRtnOrderInsert {
            instrument_id,
            exchange_id,
            order_ref,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rsp_order_action(
    user_data: *mut c_void,
    data: *const CtpOrderActionRsp,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    _is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let (instrument_id, exchange_id, order_ref, order_sys_id) = if data.is_null() {
            (String::new(), String::new(), String::new(), String::new())
        } else {
            let d = unsafe { &*data };
            (
                unsafe { cstr_ptr_to_utf8(d.instrument_id) },
                unsafe { cstr_ptr_to_utf8(d.exchange_id) },
                unsafe { cstr_ptr_to_utf8(d.order_ref) },
                unsafe { cstr_ptr_to_utf8(d.order_sys_id) },
            )
        };
        ctx.try_emit(CtpEvent::RspOrderAction {
            instrument_id,
            exchange_id,
            order_ref,
            order_sys_id,
            request_id,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_err_rtn_order_action(
    user_data: *mut c_void,
    data: *const CtpOrderActionRsp,
    rsp_info: *const CtpRspInfo,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        let (instrument_id, exchange_id, order_ref, order_sys_id, status_msg) = if data.is_null() {
            (
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            )
        } else {
            let d = unsafe { &*data };
            (
                unsafe { cstr_ptr_to_utf8(d.instrument_id) },
                unsafe { cstr_ptr_to_utf8(d.exchange_id) },
                unsafe { cstr_ptr_to_utf8(d.order_ref) },
                unsafe { cstr_ptr_to_utf8(d.order_sys_id) },
                unsafe { cstr_ptr_to_utf8(d.status_msg) },
            )
        };
        ctx.try_emit(CtpEvent::ErrRtnOrderAction {
            instrument_id,
            exchange_id,
            order_ref,
            order_sys_id,
            status_msg,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_trader_rtn_order(user_data: *mut c_void, data: *const CtpOrder) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        if let Some(order) = unsafe { decode_order(data) } {
            ctx.try_emit(CtpEvent::RtnOrder(order));
        }
    }));
}

unsafe extern "C" fn cb_trader_rtn_trade(user_data: *mut c_void, data: *const CtpTrade) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        if let Some(trade) = unsafe { decode_trade(data) } {
            ctx.try_emit(CtpEvent::RtnTrade(trade));
        }
    }));
}

unsafe extern "C" fn cb_trader_rsp_error(
    user_data: *mut c_void,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    _is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        if let Some(error) = unsafe { decode_rsp_info(rsp_info) } {
            ctx.try_emit(CtpEvent::RspError {
                source: CtpApiSource::Trader,
                request_id,
                error,
            });
        }
    }));
}

/* ---- Market Data extern "C" Callbacks (all wrapped in catch_unwind) ---- */

unsafe extern "C" fn cb_md_front_connected(user_data: *mut c_void) {
    guard_callback(AssertUnwindSafe(|| {
        if let Some(ctx) = unsafe { ctx_ref(user_data) } {
            ctx.try_emit(CtpEvent::MdFrontConnected);
        }
    }));
}

unsafe extern "C" fn cb_md_front_disconnected(user_data: *mut c_void, reason: i32) {
    guard_callback(AssertUnwindSafe(|| {
        if let Some(ctx) = unsafe { ctx_ref(user_data) } {
            ctx.try_emit(CtpEvent::MdFrontDisconnected { reason });
        }
    }));
}

unsafe extern "C" fn cb_md_heartbeat_warning(user_data: *mut c_void, time_lapse: i32) {
    guard_callback(AssertUnwindSafe(|| {
        if let Some(ctx) = unsafe { ctx_ref(user_data) } {
            ctx.try_emit(CtpEvent::MdHeartBeatWarning { time_lapse });
        }
    }));
}

unsafe extern "C" fn cb_md_rsp_user_login(
    user_data: *mut c_void,
    data: *const CtpRspUserLogin,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    _is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        ctx.try_emit(CtpEvent::RspMdLogin {
            data: unsafe { decode_login(data) },
            request_id,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_md_rsp_sub_market_data(
    user_data: *mut c_void,
    instrument_id: *const c_char,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        ctx.try_emit(CtpEvent::RspSubMarketData {
            instrument_id: unsafe { cstr_ptr_to_utf8(instrument_id) },
            request_id,
            is_last,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_md_rsp_unsub_market_data(
    user_data: *mut c_void,
    instrument_id: *const c_char,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        ctx.try_emit(CtpEvent::RspUnSubMarketData {
            instrument_id: unsafe { cstr_ptr_to_utf8(instrument_id) },
            request_id,
            is_last,
            error: unsafe { decode_rsp_info(rsp_info) },
        });
    }));
}

unsafe extern "C" fn cb_md_rtn_depth_market_data(
    user_data: *mut c_void,
    data: *const CtpDepthMarketData,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        if data.is_null() {
            return;
        }
        let d = unsafe { &*data };
        let tick = DepthMarketData {
            trading_day: unsafe { cstr_ptr_to_utf8(d.trading_day) },
            action_day: unsafe { cstr_ptr_to_utf8(d.action_day) },
            instrument_id: unsafe { cstr_ptr_to_utf8(d.instrument_id) },
            exchange_id: unsafe { cstr_ptr_to_utf8(d.exchange_id) },
            update_time: unsafe { cstr_ptr_to_utf8(d.update_time) },
            update_millisec: d.update_millisec,
            last_price: sanitize_ctp_double(d.last_price),
            pre_settlement_price: sanitize_ctp_double(d.pre_settlement_price),
            pre_close_price: sanitize_ctp_double(d.pre_close_price),
            pre_open_interest: sanitize_ctp_double(d.pre_open_interest),
            open_price: sanitize_ctp_double(d.open_price),
            highest_price: sanitize_ctp_double(d.highest_price),
            lowest_price: sanitize_ctp_double(d.lowest_price),
            volume: d.volume,
            turnover: sanitize_ctp_double(d.turnover),
            open_interest: sanitize_ctp_double(d.open_interest),
            close_price: sanitize_ctp_double(d.close_price),
            settlement_price: sanitize_ctp_double(d.settlement_price),
            upper_limit_price: sanitize_ctp_double(d.upper_limit_price),
            lower_limit_price: sanitize_ctp_double(d.lower_limit_price),
            average_price: sanitize_ctp_double(d.average_price),
            bid_prices: d.bid_prices.map(sanitize_ctp_double),
            bid_volumes: d.bid_volumes,
            ask_prices: d.ask_prices.map(sanitize_ctp_double),
            ask_volumes: d.ask_volumes,
        };
        ctx.try_emit(CtpEvent::RtnDepthMarketData(tick));
    }));
}

unsafe extern "C" fn cb_md_rsp_error(
    user_data: *mut c_void,
    rsp_info: *const CtpRspInfo,
    request_id: i32,
    _is_last: bool,
) {
    guard_callback(AssertUnwindSafe(|| {
        let Some(ctx) = (unsafe { ctx_ref(user_data) }) else {
            return;
        };
        if let Some(error) = unsafe { decode_rsp_info(rsp_info) } {
            ctx.try_emit(CtpEvent::RspError {
                source: CtpApiSource::Md,
                request_id,
                error,
            });
        }
    }));
}

pub fn build_trader_callbacks() -> CtpTraderCallbacks {
    CtpTraderCallbacks {
        on_front_connected: Some(cb_trader_front_connected),
        on_front_disconnected: Some(cb_trader_front_disconnected),
        on_heart_beat_warning: Some(cb_trader_heartbeat_warning),
        on_rsp_authenticate: Some(cb_trader_rsp_authenticate),
        on_rsp_user_login: Some(cb_trader_rsp_user_login),
        on_rsp_user_password_update: Some(cb_trader_rsp_password_update),
        on_rsp_qry_settlement_info: Some(cb_trader_rsp_qry_settlement_info),
        on_rsp_settlement_info_confirm: Some(cb_trader_rsp_settlement_info_confirm),
        on_rsp_qry_instrument: Some(cb_trader_rsp_qry_instrument),
        on_rsp_qry_trading_account: Some(cb_trader_rsp_qry_trading_account),
        on_rsp_qry_investor_position: Some(cb_trader_rsp_qry_investor_position),
        on_rsp_qry_investor_position_detail: Some(cb_trader_rsp_qry_investor_position_detail),
        on_rsp_qry_order: Some(cb_trader_rsp_qry_order),
        on_rsp_qry_trade: Some(cb_trader_rsp_qry_trade),
        on_rsp_order_insert: Some(cb_trader_rsp_order_insert),
        on_err_rtn_order_insert: Some(cb_trader_err_rtn_order_insert),
        on_rsp_order_action: Some(cb_trader_rsp_order_action),
        on_err_rtn_order_action: Some(cb_trader_err_rtn_order_action),
        on_rtn_order: Some(cb_trader_rtn_order),
        on_rtn_trade: Some(cb_trader_rtn_trade),
        on_rsp_error: Some(cb_trader_rsp_error),
    }
}

pub fn build_md_callbacks() -> CtpMdCallbacks {
    CtpMdCallbacks {
        on_front_connected: Some(cb_md_front_connected),
        on_front_disconnected: Some(cb_md_front_disconnected),
        on_heart_beat_warning: Some(cb_md_heartbeat_warning),
        on_rsp_user_login: Some(cb_md_rsp_user_login),
        on_rsp_sub_market_data: Some(cb_md_rsp_sub_market_data),
        on_rsp_unsub_market_data: Some(cb_md_rsp_unsub_market_data),
        on_rtn_depth_market_data: Some(cb_md_rtn_depth_market_data),
        on_rsp_error: Some(cb_md_rsp_error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_callback_catches_panic_without_unwinding() {
        let ok = guard_callback(|| {
            panic!("simulated callback panic");
        });
        assert!(!ok, "panic should be caught and return false");

        let ok = guard_callback(|| {});
        assert!(ok, "normal execution should return true");
    }

    #[test]
    fn callback_context_drops_instead_of_blocking_when_full() {
        let (tx, rx) = crossbeam_channel::bounded(1);
        let ctx = CallbackContext::new(tx);
        ctx.try_emit(CtpEvent::TraderFrontConnected);
        ctx.try_emit(CtpEvent::MdFrontConnected); // channel full -> dropped non-blockingly

        assert_eq!(ctx.dropped_events(), 1);
        assert_eq!(rx.recv().unwrap(), CtpEvent::TraderFrontConnected);
        assert!(rx.try_recv().is_err());
    }
}
