use std::ffi::{CString, c_char, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};

use crossbeam_channel::Receiver;

use crate::BridgeError;
use crate::encoding::to_cstring;
use crate::events::CtpEvent;
use crate::ffi::{
    self, CallbackContext, CtpMdHandle, CtpReqAuthenticate, CtpReqOrderAction, CtpReqOrderInsert,
    CtpReqUserLogin, CtpReqUserPasswordUpdate, CtpTraderHandle,
};
use crate::gateway::CtpGateway;
use crate::rate_limit::QueryRateLimiter;
use crate::types::{
    AuthenticateRequest, CtpConnectionConfig, CtpOrderPriceType, LoginRequest, OrderActionRequest,
    OrderInsertRequest, PasswordUpdateRequest, QueryFilter,
};

struct NativeHandles {
    trader: *mut CtpTraderHandle,
    md: *mut CtpMdHandle,
    /// Heap-allocated callback context; freed only AFTER both native handles are destroyed.
    callback_ctx: *mut CallbackContext,
}

// SAFETY: CTP Trader/MD API methods are thread-safe to invoke under mutex synchronization,
// and `NativeHandles` is strictly protected by a `Mutex`.
unsafe impl Send for NativeHandles {}

impl NativeHandles {
    fn empty() -> Self {
        Self {
            trader: std::ptr::null_mut(),
            md: std::ptr::null_mut(),
            callback_ctx: std::ptr::null_mut(),
        }
    }

    fn is_connected(&self) -> bool {
        !self.trader.is_null() || !self.md.is_null()
    }

    fn destroy(&mut self) {
        if !self.trader.is_null() {
            // SAFETY: `self.trader` was created by `ctp_trader_create` and is destroyed once.
            unsafe { ffi::ctp_trader_destroy(self.trader) };
            self.trader = std::ptr::null_mut();
        }
        if !self.md.is_null() {
            // SAFETY: `self.md` was created by `ctp_md_create` and is destroyed once.
            unsafe { ffi::ctp_md_destroy(self.md) };
            self.md = std::ptr::null_mut();
        }
        if !self.callback_ctx.is_null() {
            // SAFETY: Both native APIs have unregistered their SPIs and released before freeing ctx.
            let _ = unsafe { Box::from_raw(self.callback_ctx) };
            self.callback_ctx = std::ptr::null_mut();
        }
    }
}

impl Drop for NativeHandles {
    fn drop(&mut self) {
        self.destroy();
    }
}

/// Native in-process SFIT CTP gateway backed by `cpp/shim.cpp`.
pub struct NativeCtpGateway {
    config: CtpConnectionConfig,
    handles: Mutex<NativeHandles>,
    event_tx: crossbeam_channel::Sender<CtpEvent>,
    event_rx: Receiver<CtpEvent>,
    request_id: AtomicI32,
    rate_limiter: QueryRateLimiter,
}

impl NativeCtpGateway {
    pub fn new(config: CtpConnectionConfig) -> Self {
        let cap = config.event_channel_capacity.max(64);
        let (event_tx, event_rx) = crossbeam_channel::bounded(cap);
        let rate_limiter = QueryRateLimiter::new(config.query_rate_per_sec, 1.0);
        Self {
            config,
            handles: Mutex::new(NativeHandles::empty()),
            event_tx,
            event_rx,
            request_id: AtomicI32::new(1),
            rate_limiter,
        }
    }

    fn next_request_id(&self) -> i32 {
        self.request_id.fetch_add(1, Ordering::Relaxed)
    }

    fn check_ctp_ret(operation: &'static str, code: i32) -> Result<(), BridgeError> {
        if code == 0 {
            Ok(())
        } else {
            Err(BridgeError::RequestFailed { operation, code })
        }
    }

    fn trader_ptr(handles: &NativeHandles) -> Result<*mut CtpTraderHandle, BridgeError> {
        if handles.trader.is_null() {
            Err(BridgeError::NotConnected)
        } else {
            Ok(handles.trader)
        }
    }

    fn md_ptr(handles: &NativeHandles) -> Result<*mut CtpMdHandle, BridgeError> {
        if handles.md.is_null() {
            Err(BridgeError::NotConnected)
        } else {
            Ok(handles.md)
        }
    }
}

impl CtpGateway for NativeCtpGateway {
    fn connect(&self) -> Result<(), BridgeError> {
        let mut handles = self.handles.lock().expect("native handles mutex poisoned");
        if handles.is_connected() {
            return Err(BridgeError::AlreadyConnected);
        }

        let flow_path = to_cstring(&self.config.flow_path)?;
        let trade_fronts: Vec<CString> = self
            .config
            .trade_fronts
            .iter()
            .map(|f| to_cstring(f))
            .collect::<Result<_, _>>()?;
        let md_fronts: Vec<CString> = self
            .config
            .md_fronts
            .iter()
            .map(|f| to_cstring(f))
            .collect::<Result<_, _>>()?;

        let ctx_box = Box::new(CallbackContext::new(self.event_tx.clone()));
        let ctx_ptr = Box::into_raw(ctx_box);
        let user_data = ctx_ptr as *mut c_void;

        let trader_cbs = ffi::build_trader_callbacks();
        let md_cbs = ffi::build_md_callbacks();

        // SAFETY: Valid C strings, callback tables, and heap-pinned `ctx_ptr`.
        let trader = unsafe {
            ffi::ctp_trader_create(
                flow_path.as_ptr(),
                self.config.is_production_mode,
                &trader_cbs,
                user_data,
            )
        };
        if trader.is_null() {
            let _ = unsafe { Box::from_raw(ctx_ptr) };
            return Err(BridgeError::Internal(
                "ctp_trader_create returned null".to_string(),
            ));
        }

        let md = unsafe {
            ffi::ctp_md_create(
                flow_path.as_ptr(),
                false,
                false,
                self.config.is_production_mode,
                &md_cbs,
                user_data,
            )
        };
        if md.is_null() {
            unsafe { ffi::ctp_trader_destroy(trader) };
            let _ = unsafe { Box::from_raw(ctx_ptr) };
            return Err(BridgeError::Internal(
                "ctp_md_create returned null".to_string(),
            ));
        }

        let resume = self.config.resume_type as i32;
        unsafe {
            ffi::ctp_trader_subscribe_topics(trader, resume, resume);
            for front in &trade_fronts {
                ffi::ctp_trader_register_front(trader, front.as_ptr());
            }
            for front in &md_fronts {
                ffi::ctp_md_register_front(md, front.as_ptr());
            }
            ffi::ctp_trader_init(trader);
            ffi::ctp_md_init(md);
        }

        handles.trader = trader;
        handles.md = md;
        handles.callback_ctx = ctx_ptr;
        Ok(())
    }

    fn disconnect(&self) -> Result<(), BridgeError> {
        let mut handles = self.handles.lock().expect("native handles mutex poisoned");
        handles.destroy();
        Ok(())
    }

    fn authenticate(&self, req: &AuthenticateRequest) -> Result<i32, BridgeError> {
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&req.broker_id)?;
        let user = to_cstring(&req.user_id)?;
        let product = to_cstring(&req.user_product_info)?;
        let auth_code = to_cstring(&req.auth_code)?;
        let app_id = to_cstring(&req.app_id)?;

        let raw = CtpReqAuthenticate {
            broker_id: broker.as_ptr(),
            user_id: user.as_ptr(),
            user_product_info: product.as_ptr(),
            auth_code: auth_code.as_ptr(),
            app_id: app_id.as_ptr(),
        };
        let req_id = self.next_request_id();
        let ret = unsafe { ffi::ctp_trader_req_authenticate(trader, &raw, req_id) };
        Self::check_ctp_ret("ReqAuthenticate", ret)?;
        Ok(req_id)
    }

    fn login_trader(&self, req: &LoginRequest) -> Result<i32, BridgeError> {
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&req.broker_id)?;
        let user = to_cstring(&req.user_id)?;
        let password = to_cstring(&req.password)?;
        let product = to_cstring(&req.user_product_info)?;

        let raw = CtpReqUserLogin {
            broker_id: broker.as_ptr(),
            user_id: user.as_ptr(),
            password: password.as_ptr(),
            user_product_info: product.as_ptr(),
        };
        let req_id = self.next_request_id();
        let ret = unsafe { ffi::ctp_trader_req_user_login(trader, &raw, req_id) };
        Self::check_ctp_ret("ReqUserLogin(Trader)", ret)?;
        Ok(req_id)
    }

    fn login_md(&self, req: &LoginRequest) -> Result<i32, BridgeError> {
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let md = Self::md_ptr(&handles)?;

        let broker = to_cstring(&req.broker_id)?;
        let user = to_cstring(&req.user_id)?;
        let password = to_cstring(&req.password)?;
        let product = to_cstring(&req.user_product_info)?;

        let raw = CtpReqUserLogin {
            broker_id: broker.as_ptr(),
            user_id: user.as_ptr(),
            password: password.as_ptr(),
            user_product_info: product.as_ptr(),
        };
        let req_id = self.next_request_id();
        let ret = unsafe { ffi::ctp_md_req_user_login(md, &raw, req_id) };
        Self::check_ctp_ret("ReqUserLogin(MD)", ret)?;
        Ok(req_id)
    }

    fn update_password(&self, req: &PasswordUpdateRequest) -> Result<i32, BridgeError> {
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&req.broker_id)?;
        let user = to_cstring(&req.user_id)?;
        let old_pw = to_cstring(&req.old_password)?;
        let new_pw = to_cstring(&req.new_password)?;

        let raw = CtpReqUserPasswordUpdate {
            broker_id: broker.as_ptr(),
            user_id: user.as_ptr(),
            old_password: old_pw.as_ptr(),
            new_password: new_pw.as_ptr(),
        };
        let req_id = self.next_request_id();
        let ret = unsafe { ffi::ctp_trader_req_user_password_update(trader, &raw, req_id) };
        Self::check_ctp_ret("ReqUserPasswordUpdate", ret)?;
        Ok(req_id)
    }

    fn query_settlement_info(&self, trading_day: Option<&str>) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&self.config.broker_id)?;
        let investor = to_cstring(&self.config.user_id)?;
        let day = to_cstring(trading_day.unwrap_or(""))?;
        let req_id = self.next_request_id();
        let ret = unsafe {
            ffi::ctp_trader_req_qry_settlement_info(
                trader,
                broker.as_ptr(),
                investor.as_ptr(),
                day.as_ptr(),
                req_id,
            )
        };
        Self::check_ctp_ret("ReqQrySettlementInfo", ret)?;
        Ok(req_id)
    }

    fn confirm_settlement_info(&self) -> Result<i32, BridgeError> {
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&self.config.broker_id)?;
        let investor = to_cstring(&self.config.user_id)?;
        let req_id = self.next_request_id();
        let ret = unsafe {
            ffi::ctp_trader_req_settlement_info_confirm(
                trader,
                broker.as_ptr(),
                investor.as_ptr(),
                req_id,
            )
        };
        Self::check_ctp_ret("ReqSettlementInfoConfirm", ret)?;
        Ok(req_id)
    }

    fn query_instruments(&self, filter: &QueryFilter) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let inst = to_cstring(filter.instrument_id.as_deref().unwrap_or(""))?;
        let exch = to_cstring(filter.exchange_id.as_deref().unwrap_or(""))?;
        let req_id = self.next_request_id();
        let ret = unsafe {
            ffi::ctp_trader_req_qry_instrument(trader, inst.as_ptr(), exch.as_ptr(), req_id)
        };
        Self::check_ctp_ret("ReqQryInstrument", ret)?;
        Ok(req_id)
    }

    fn query_trading_account(&self) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&self.config.broker_id)?;
        let investor = to_cstring(&self.config.user_id)?;
        let req_id = self.next_request_id();
        let ret = unsafe {
            ffi::ctp_trader_req_qry_trading_account(
                trader,
                broker.as_ptr(),
                investor.as_ptr(),
                req_id,
            )
        };
        Self::check_ctp_ret("ReqQryTradingAccount", ret)?;
        Ok(req_id)
    }

    fn query_positions(&self, filter: &QueryFilter) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&self.config.broker_id)?;
        let investor = to_cstring(&self.config.user_id)?;
        let inst = to_cstring(filter.instrument_id.as_deref().unwrap_or(""))?;
        let exch = to_cstring(filter.exchange_id.as_deref().unwrap_or(""))?;
        let req_id = self.next_request_id();
        let ret = unsafe {
            ffi::ctp_trader_req_qry_investor_position(
                trader,
                broker.as_ptr(),
                investor.as_ptr(),
                inst.as_ptr(),
                exch.as_ptr(),
                req_id,
            )
        };
        Self::check_ctp_ret("ReqQryInvestorPosition", ret)?;
        Ok(req_id)
    }

    fn query_position_details(&self, filter: &QueryFilter) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&self.config.broker_id)?;
        let investor = to_cstring(&self.config.user_id)?;
        let inst = to_cstring(filter.instrument_id.as_deref().unwrap_or(""))?;
        let exch = to_cstring(filter.exchange_id.as_deref().unwrap_or(""))?;
        let req_id = self.next_request_id();
        let ret = unsafe {
            ffi::ctp_trader_req_qry_investor_position_detail(
                trader,
                broker.as_ptr(),
                investor.as_ptr(),
                inst.as_ptr(),
                exch.as_ptr(),
                req_id,
            )
        };
        Self::check_ctp_ret("ReqQryInvestorPositionDetail", ret)?;
        Ok(req_id)
    }

    fn query_orders(&self, filter: &QueryFilter) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&self.config.broker_id)?;
        let investor = to_cstring(&self.config.user_id)?;
        let inst = to_cstring(filter.instrument_id.as_deref().unwrap_or(""))?;
        let exch = to_cstring(filter.exchange_id.as_deref().unwrap_or(""))?;
        let req_id = self.next_request_id();
        let ret = unsafe {
            ffi::ctp_trader_req_qry_order(
                trader,
                broker.as_ptr(),
                investor.as_ptr(),
                inst.as_ptr(),
                exch.as_ptr(),
                req_id,
            )
        };
        Self::check_ctp_ret("ReqQryOrder", ret)?;
        Ok(req_id)
    }

    fn query_trades(&self, filter: &QueryFilter) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&self.config.broker_id)?;
        let investor = to_cstring(&self.config.user_id)?;
        let inst = to_cstring(filter.instrument_id.as_deref().unwrap_or(""))?;
        let exch = to_cstring(filter.exchange_id.as_deref().unwrap_or(""))?;
        let req_id = self.next_request_id();
        let ret = unsafe {
            ffi::ctp_trader_req_qry_trade(
                trader,
                broker.as_ptr(),
                investor.as_ptr(),
                inst.as_ptr(),
                exch.as_ptr(),
                req_id,
            )
        };
        Self::check_ctp_ret("ReqQryTrade", ret)?;
        Ok(req_id)
    }

    fn insert_order(&self, req: &OrderInsertRequest) -> Result<i32, BridgeError> {
        if req.volume <= 0 {
            return Err(BridgeError::InvalidInput(
                "order volume must be positive".to_string(),
            ));
        }

        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&self.config.broker_id)?;
        let investor = to_cstring(&self.config.user_id)?;
        let inst = to_cstring(&req.instrument_id)?;
        let exch = to_cstring(&req.exchange_id)?;
        let order_ref = to_cstring(&req.order_ref)?;
        let req_id = self.next_request_id();

        let (time_condition, limit_price) = match req.order_price_type {
            CtpOrderPriceType::AnyPrice => (b'1' as c_char, 0.0), // THOST_FTDC_TC_IOC
            CtpOrderPriceType::LimitPrice => (b'3' as c_char, req.limit_price), // THOST_FTDC_TC_GFD
        };

        let raw = CtpReqOrderInsert {
            broker_id: broker.as_ptr(),
            investor_id: investor.as_ptr(),
            instrument_id: inst.as_ptr(),
            exchange_id: exch.as_ptr(),
            order_ref: order_ref.as_ptr(),
            order_price_type: req.order_price_type.to_ctp_char() as c_char,
            direction: req.direction.to_ctp_char() as c_char,
            offset_flag: req.offset_flag.to_ctp_char() as c_char,
            hedge_flag: req.hedge_flag.to_ctp_char() as c_char,
            limit_price,
            volume_total_original: req.volume,
            time_condition,
            volume_condition: b'1' as c_char,     // THOST_FTDC_VC_AV
            min_volume: 1,
            contingent_condition: b'1' as c_char, // THOST_FTDC_CC_Immediately
            stop_price: 0.0,
            force_close_reason: b'0' as c_char,   // THOST_FTDC_FCC_NotForceClose
            is_auto_suspend: 0,
            user_force_close: 0,
            request_id: req_id,
        };
        let ret = unsafe { ffi::ctp_trader_req_order_insert(trader, &raw, req_id) };
        Self::check_ctp_ret("ReqOrderInsert", ret)?;
        Ok(req_id)
    }

    fn cancel_order(&self, req: &OrderActionRequest) -> Result<i32, BridgeError> {
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let trader = Self::trader_ptr(&handles)?;

        let broker = to_cstring(&self.config.broker_id)?;
        let investor = to_cstring(&self.config.user_id)?;
        let inst = to_cstring(&req.instrument_id)?;
        let exch = to_cstring(&req.exchange_id)?;
        let order_ref = to_cstring(&req.order_ref)?;
        let order_sys_id = to_cstring(&req.order_sys_id)?;
        let req_id = self.next_request_id();

        let raw = CtpReqOrderAction {
            broker_id: broker.as_ptr(),
            investor_id: investor.as_ptr(),
            instrument_id: inst.as_ptr(),
            exchange_id: exch.as_ptr(),
            order_ref: order_ref.as_ptr(),
            order_sys_id: order_sys_id.as_ptr(),
            front_id: req.front_id,
            session_id: req.session_id,
            action_flag: b'0' as c_char, // THOST_FTDC_AF_Delete
            limit_price: 0.0,
            volume_change: 0,
            user_id: investor.as_ptr(),
            request_id: req_id,
        };
        let ret = unsafe { ffi::ctp_trader_req_order_action(trader, &raw, req_id) };
        Self::check_ctp_ret("ReqOrderAction", ret)?;
        Ok(req_id)
    }

    fn subscribe_market_data(&self, instruments: &[String]) -> Result<(), BridgeError> {
        if instruments.is_empty() {
            return Ok(());
        }
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let md = Self::md_ptr(&handles)?;

        let c_strings: Vec<CString> = instruments
            .iter()
            .map(|s| to_cstring(s))
            .collect::<Result<_, _>>()?;
        let ptrs: Vec<*const c_char> = c_strings.iter().map(|s| s.as_ptr()).collect();
        let ret =
            unsafe { ffi::ctp_md_subscribe_market_data(md, ptrs.as_ptr(), ptrs.len() as i32) };
        Self::check_ctp_ret("SubscribeMarketData", ret)
    }

    fn unsubscribe_market_data(&self, instruments: &[String]) -> Result<(), BridgeError> {
        if instruments.is_empty() {
            return Ok(());
        }
        let handles = self.handles.lock().expect("native handles mutex poisoned");
        let md = Self::md_ptr(&handles)?;

        let c_strings: Vec<CString> = instruments
            .iter()
            .map(|s| to_cstring(s))
            .collect::<Result<_, _>>()?;
        let ptrs: Vec<*const c_char> = c_strings.iter().map(|s| s.as_ptr()).collect();
        let ret =
            unsafe { ffi::ctp_md_unsubscribe_market_data(md, ptrs.as_ptr(), ptrs.len() as i32) };
        Self::check_ctp_ret("UnSubscribeMarketData", ret)
    }

    fn events(&self) -> &Receiver<CtpEvent> {
        &self.event_rx
    }
}
