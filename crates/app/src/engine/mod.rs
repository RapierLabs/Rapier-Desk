pub mod brokers;
pub mod state;
pub mod types;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use rapier_core::{
    AppConfig, AppConfigStore, AutoOffsetPriority, ConfigFormat, Direction, OrderPlan, OrderStatus,
    PricingMode, default_app_data_dir, parse_brokers_xml_file, plan_order, plan_reverse_position,
};
use rapier_ctp_bridge::{
    AuthenticateRequest, CtpConnectionConfig, CtpDirection, CtpEvent, CtpGateway, CtpHedgeFlag,
    CtpOrderPriceType, LoginRequest as BridgeLoginRequest, NativeCtpGateway, OrderActionRequest,
    OrderInsertRequest as BridgeOrderInsertRequest, PasswordUpdateRequest, QueryFilter,
    QueryRateLimiter, SimConfig, SimCtpGateway,
};

use crate::engine::brokers::{builtin_simulation_broker, is_simulation_broker};
use crate::engine::state::{
    EngineState, dir_to_ctp, offset_to_ctp, shanghai_clock_str, shanghai_trading_day_str,
};
use crate::engine::types::{
    EngineCommand, LoginCommand, NoticeLevel, OrderSubmitCommand, SessionPhase, UiSnapshot,
    format_price,
};

/// Simulation market data tick cadence (180ms for lively, readable terminal updates).
const SIM_TICK_INTERVAL: Duration = Duration::from_millis(180);

enum ActiveGateway {
    Sim(Arc<SimCtpGateway>),
    Native(Box<NativeCtpGateway>),
}

impl ActiveGateway {
    fn as_gateway(&self) -> &dyn CtpGateway {
        match self {
            Self::Sim(g) => g.as_ref(),
            Self::Native(g) => g.as_ref(),
        }
    }

    fn as_sim(&self) -> Option<&Arc<SimCtpGateway>> {
        match self {
            Self::Sim(g) => Some(g),
            Self::Native(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QueuedQuery {
    SettlementInfo,
    Instruments,
    TradingAccount,
    Positions,
    PositionDetails,
    Orders,
    Trades,
}

/// Spawn the dedicated background trading engine thread.
///
/// Communicates with the GPUI main thread strictly via bounded `crossbeam-channel`s:
/// - `cmd_tx` (UI -> Engine): bounded(256)
/// - `snap_rx` (Engine -> UI): bounded(4), latest-wins coalescing
pub fn spawn_engine(config: AppConfig) -> (Sender<EngineCommand>, Receiver<UiSnapshot>) {
    let (cmd_tx, cmd_rx) = bounded::<EngineCommand>(256);
    let (snap_tx, snap_rx) = bounded::<UiSnapshot>(4);

    std::thread::Builder::new()
        .name("rapier-engine".to_owned())
        .spawn(move || {
            run_engine_loop(cmd_rx, snap_tx, config);
        })
        .expect("failed to spawn rapier-engine thread");

    (cmd_tx, snap_rx)
}

fn push_snapshot_latest(
    tx: &Sender<UiSnapshot>,
    deferred: &mut Option<UiSnapshot>,
    snap: UiSnapshot,
) {
    match tx.try_send(snap) {
        Ok(()) => {}
        Err(TrySendError::Full(unsent)) => {
            *deferred = Some(unsent);
        }
        Err(TrySendError::Disconnected(_)) => {}
    }
}

struct EngineRuntime {
    state: EngineState,
    gateway: Option<ActiveGateway>,
    pending_login: Option<LoginCommand>,
    query_queue: VecDeque<QueuedQuery>,
    query_limiter: QueryRateLimiter,
    config_store: Option<AppConfigStore>,
    /// Tracks whether we are receiving a fresh position/detail query batch to replace stale rows.
    receiving_positions: bool,
    receiving_position_details: bool,
    sim_seeded: bool,
}

impl EngineRuntime {
    fn new(config: &AppConfig) -> Self {
        let mut state = EngineState::new();
        if let Some(path) = &config.brokers_xml_path
            && let Ok(parsed) = parse_brokers_xml_file(path)
        {
            state.brokers = vec![builtin_simulation_broker()];
            state.brokers.extend(parsed);
        }
        let config_store = default_app_data_dir().ok().map(AppConfigStore::new);
        Self {
            state,
            gateway: None,
            pending_login: None,
            query_queue: VecDeque::new(),
            query_limiter: QueryRateLimiter::default_ctp(),
            config_store,
            receiving_positions: false,
            receiving_position_details: false,
            sim_seeded: false,
        }
    }

    fn enqueue_query(&mut self, q: QueuedQuery) {
        if !self.query_queue.contains(&q) {
            self.query_queue.push_back(q);
        }
    }

    fn pump_queries(&mut self) {
        let Some(active) = &self.gateway else {
            return;
        };
        let is_sim = active.as_sim().is_some();

        while let Some(&next_q) = self.query_queue.front() {
            // For Live CTP, strictly obey SFIT's ~1 req/sec token-bucket rate limiter.
            if !is_sim && self.query_limiter.try_acquire().is_err() {
                break;
            }
            self.query_queue.pop_front();
            let gw = active.as_gateway();
            let res = match next_q {
                QueuedQuery::SettlementInfo => {
                    self.state.settlement_buf.clear();
                    gw.query_settlement_info(None)
                }
                QueuedQuery::Instruments => gw.query_instruments(&QueryFilter::default()),
                QueuedQuery::TradingAccount => gw.query_trading_account(),
                QueuedQuery::Positions => {
                    self.receiving_positions = false;
                    gw.query_positions(&QueryFilter::default())
                }
                QueuedQuery::PositionDetails => {
                    self.receiving_position_details = false;
                    gw.query_position_details(&QueryFilter::default())
                }
                QueuedQuery::Orders => gw.query_orders(&QueryFilter::default()),
                QueuedQuery::Trades => gw.query_trades(&QueryFilter::default()),
            };
            if let Err(err) = res {
                tracing::warn!(?next_q, error = %err, "Queued CTP query failed");
                if matches!(err, rapier_ctp_bridge::BridgeError::RateLimited { .. }) {
                    self.query_queue.push_front(next_q);
                    break;
                }
            }
        }
    }

    fn handle_command(&mut self, cmd: EngineCommand) -> bool {
        match cmd {
            EngineCommand::Login(req) => self.start_login(req),
            EngineCommand::SubmitPasswordChange {
                old_password,
                new_password,
            } => self.handle_password_change(old_password, new_password),
            EngineCommand::ConfirmSettlement => self.handle_confirm_settlement(),
            EngineCommand::Disconnect => self.handle_disconnect(),
            EngineCommand::SubmitOrder(req) => self.handle_submit_order(req),
            EngineCommand::CancelOrder { order_ref } => self.handle_cancel_order(&order_ref),
            EngineCommand::CancelByContract { instrument_id } => {
                self.handle_cancel_by_contract(&instrument_id)
            }
            EngineCommand::CancelAll => self.handle_cancel_all(),
            EngineCommand::ReversePosition {
                instrument_id,
                direction,
                auto_priority,
            } => self.handle_reverse_position(&instrument_id, direction, auto_priority),
            EngineCommand::CloseAllPositions { auto_priority } => {
                self.handle_close_all(auto_priority)
            }
            EngineCommand::LoadBrokersXml { path } => self.handle_load_brokers_xml(&path),
            EngineCommand::SaveConfig(cfg) => {
                if let Some(store) = &self.config_store
                    && let Err(err) = store.save(&cfg, ConfigFormat::Toml)
                {
                    tracing::warn!(error = %err, "Failed to persist config.toml on engine thread");
                }
            }
            EngineCommand::Shutdown => {
                self.handle_disconnect();
                return false;
            }
        }
        true
    }

    fn start_login(&mut self, req: LoginCommand) {
        self.handle_disconnect();
        self.state.reset_session_data();
        self.sim_seeded = false;

        let is_sim = is_simulation_broker(&req.broker);
        self.state.account.broker_id = req.broker.broker_id.clone();
        self.state.account.broker_name = req.broker.broker_name.clone();
        self.state.account.snapshot.account_id = req.user_id.clone();
        self.state.account.is_simulation = is_sim;
        self.state.phase = SessionPhase::Connecting;

        tracing::info!(
            broker_id = %req.broker.broker_id,
            user_id = %req.user_id,
            app_id = %req.app_id,
            is_sim,
            "Initiating CtpGateway connection"
        );

        let active = if is_sim {
            let sim_cfg = SimConfig {
                broker_id: req.broker.broker_id.clone(),
                user_id: req.user_id.clone(),
                password: req.password.clone(),
                trading_day: shanghai_trading_day_str(),
                initial_balance: 1_000_000.0,
                commission_per_lot: 4.0,
                event_channel_capacity: 8192,
                enforce_rate_limit: false,
                query_rate_per_sec: 1.0,
                seed: 20261218,
            };
            ActiveGateway::Sim(Arc::new(SimCtpGateway::new(sim_cfg)))
        } else {
            let trade_fronts = req
                .broker
                .servers
                .first()
                .map(|s| s.trading_fronts.clone())
                .unwrap_or_default();
            let md_fronts = req
                .broker
                .servers
                .first()
                .map(|s| s.market_data_fronts.clone())
                .unwrap_or_default();
            let flow_dir = default_app_data_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("rapier-desk"))
                .join("ctp-flow");
            let _ = std::fs::create_dir_all(&flow_dir);
            let conn_cfg = CtpConnectionConfig {
                broker_id: req.broker.broker_id.clone(),
                user_id: req.user_id.clone(),
                password: req.password.clone(),
                app_id: req.app_id.clone(),
                auth_code: req.auth_code.clone(),
                user_product_info: "RapierDesk".to_owned(),
                trade_fronts,
                md_fronts,
                flow_path: format!("{}/", flow_dir.display()),
                ..CtpConnectionConfig::default()
            };
            ActiveGateway::Native(Box::new(NativeCtpGateway::new(conn_cfg)))
        };

        self.pending_login = Some(req);
        if let Err(err) = active.as_gateway().connect() {
            self.state.phase = SessionPhase::Disconnected;
            self.state
                .push_notice(NoticeLevel::Error, format!("Connect failed: {err}"));
            return;
        }
        self.gateway = Some(active);
    }

    fn handle_password_change(&mut self, old_password: String, new_password: String) {
        if new_password.len() < 6 {
            self.state.push_notice(
                NoticeLevel::Error,
                "New password must be at least 6 characters",
            );
            return;
        }
        if new_password == old_password {
            self.state.push_notice(
                NoticeLevel::Error,
                "New password must differ from current password",
            );
            return;
        }
        if let Some(active) = &self.gateway {
            let req = PasswordUpdateRequest {
                broker_id: self.state.account.broker_id.clone(),
                user_id: self.state.account.snapshot.account_id.clone(),
                old_password,
                new_password: new_password.clone(),
            };
            if let Err(err) = active.as_gateway().update_password(&req) {
                self.state
                    .push_notice(NoticeLevel::Error, format!("Password update failed: {err}"));
            } else if let Some(login) = self.pending_login.as_mut() {
                login.password = new_password;
                login.simulate_password_change = false;
            }
        }
    }

    fn handle_confirm_settlement(&mut self) {
        if let Some(active) = &self.gateway
            && let Err(err) = active.as_gateway().confirm_settlement_info()
        {
            self.state.push_notice(
                NoticeLevel::Error,
                format!("Settlement confirm failed: {err}"),
            );
        }
    }

    fn handle_disconnect(&mut self) {
        if let Some(active) = self.gateway.take() {
            let _ = active.as_gateway().disconnect();
        }
        self.pending_login = None;
        self.query_queue.clear();
        self.state.phase = SessionPhase::Disconnected;
        self.state.account.md_connected = false;
        self.state.account.td_connected = false;
        self.state.pending_guard.clear();
        self.state
            .push_notice(NoticeLevel::Info, "Disconnected from trading session");
    }

    fn handle_submit_order(&mut self, req: OrderSubmitCommand) {
        self.state.last_processed_client_token = self
            .state
            .last_processed_client_token
            .max(req.client_token);

        if !self.state.phase.is_ready() {
            self.state.push_notice(
                NoticeLevel::Error,
                "Order entry disabled until settlement is confirmed",
            );
            return;
        }

        let Some(inst) = self.state.instruments.get(&req.instrument_id).cloned() else {
            self.state.push_notice(
                NoticeLevel::Error,
                format!("Unknown instrument {}", req.instrument_id),
            );
            return;
        };
        let Some(quote) = self.state.quote(&req.instrument_id).cloned() else {
            self.state.push_notice(
                NoticeLevel::Error,
                format!("No market data for {}", req.instrument_id),
            );
            return;
        };

        if let Err(err) = self.state.pending_guard.try_begin(&req.instrument_id) {
            self.state
                .push_notice(NoticeLevel::Warning, format!("{err}"));
            return;
        }

        let core_pricing = req.pricing_mode.to_core_mode(
            req.limit_price,
            quote.tick.last_price,
            inst.price_tick,
        );
        let intent = req.offset_mode.to_intent(req.auto_priority);
        let opp_pos = self
            .state
            .position_summary(&req.instrument_id, req.direction.opposite())
            .cloned();
        let max_vol = (req.max_order_volume > 0).then_some(req.max_order_volume);

        let plan = match plan_order(
            &inst,
            &quote.tick,
            req.direction,
            core_pricing,
            req.slippage_ticks,
            intent,
            req.volume,
            opp_pos.as_ref(),
            max_vol,
        ) {
            Ok(p) => p,
            Err(err) => {
                self.state.pending_guard.complete(&req.instrument_id);
                tracing::warn!(instrument_id = %req.instrument_id, error = %err, "Pre-trade guardrail rejected order");
                self.state
                    .push_notice(NoticeLevel::Error, format!("{err}"));
                return;
            }
        };

        self.dispatch_order_plan(&inst, &plan);
    }

    fn dispatch_order_plan(&mut self, inst: &rapier_core::Instrument, plan: &OrderPlan) {
        let Some(active) = &self.gateway else {
            self.state.pending_guard.complete(&inst.instrument_id);
            return;
        };
        let limit_price = inst.ticks_to_price(plan.limit_price_ticks);

        for slice in &plan.slices {
            let order_ref = self.state.order_ref_gen.next_ref();
            let ctp_req = BridgeOrderInsertRequest {
                instrument_id: inst.instrument_id.clone(),
                exchange_id: inst.exchange.as_code().to_owned(),
                order_ref: order_ref.clone(),
                direction: dir_to_ctp(slice.direction),
                offset_flag: offset_to_ctp(slice.offset),
                hedge_flag: CtpHedgeFlag::Speculation,
                order_price_type: CtpOrderPriceType::LimitPrice,
                limit_price,
                volume: slice.volume,
            };

            tracing::info!(
                order_ref = %order_ref,
                instrument_id = %inst.instrument_id,
                ?slice.direction,
                ?slice.offset,
                limit_price,
                volume = slice.volume,
                "Submitting ReqOrderInsert via CtpGateway"
            );

            // Track local Pending row immediately until RtnOrder arrives.
            self.state.orders_by_ref.insert(
                order_ref.clone(),
                rapier_core::Order {
                    order_ref: order_ref.clone(),
                    front_id: self.state.front_id,
                    session_id: self.state.session_id,
                    order_sys_id: None,
                    instrument_id: inst.instrument_id.clone(),
                    exchange: inst.exchange.clone(),
                    direction: slice.direction,
                    offset: slice.offset,
                    limit_price_ticks: plan.limit_price_ticks,
                    price_tick: inst.price_tick,
                    volume_total_original: slice.volume,
                    volume_traded: 0,
                    status: OrderStatus::PendingSubmit,
                    status_msg: "Submitted to gateway".to_owned(),
                    insert_time: shanghai_clock_str(),
                    trading_day: self.state.account.snapshot.trading_day.clone(),
                },
            );

            if let Err(err) = active.as_gateway().insert_order(&ctp_req) {
                self.state.pending_guard.complete(&inst.instrument_id);
                if let Some(o) = self.state.orders_by_ref.get_mut(&order_ref) {
                    o.status = OrderStatus::Rejected;
                    o.status_msg = format!("{err}");
                }
                tracing::warn!(order_ref = %order_ref, error = %err, "ReqOrderInsert failed");
                self.state
                    .push_notice(NoticeLevel::Error, format!("Order #{order_ref} failed: {err}"));
            } else {
                self.state.push_notice(
                    NoticeLevel::Info,
                    format!(
                        "Order #{order_ref} {:?} {:?} {} x{} @ {}",
                        slice.direction,
                        slice.offset,
                        inst.instrument_id,
                        slice.volume,
                        format_price(limit_price, inst.price_tick)
                    ),
                );
            }
        }
        self.state.dirty = true;
    }

    fn handle_cancel_order(&mut self, order_ref: &str) {
        let Some(ord) = self.state.orders_by_ref.get(order_ref).cloned() else {
            return;
        };
        if !ord.is_working() {
            return;
        }
        let Some(active) = &self.gateway else {
            return;
        };
        let req = OrderActionRequest {
            instrument_id: ord.instrument_id.clone(),
            exchange_id: ord.exchange.as_code().to_owned(),
            order_ref: ord.order_ref.clone(),
            order_sys_id: ord.order_sys_id.unwrap_or_default(),
            front_id: ord.front_id,
            session_id: ord.session_id,
        };
        tracing::info!(order_ref = %order_ref, instrument_id = %ord.instrument_id, "Submitting ReqOrderAction cancel");
        if let Err(err) = active.as_gateway().cancel_order(&req) {
            self.state
                .push_notice(NoticeLevel::Error, format!("Cancel failed: {err}"));
        }
    }

    fn handle_cancel_by_contract(&mut self, instrument_id: &str) {
        let refs: Vec<String> = self
            .state
            .orders_by_ref
            .values()
            .filter(|o| o.instrument_id == instrument_id && o.is_working())
            .map(|o| o.order_ref.clone())
            .collect();
        let count = refs.len();
        for r in refs {
            self.handle_cancel_order(&r);
        }
        self.state.push_notice(
            NoticeLevel::Warning,
            format!("Requested cancel for {count} working order(s) on {instrument_id}"),
        );
    }

    fn handle_cancel_all(&mut self) {
        let refs: Vec<String> = self
            .state
            .orders_by_ref
            .values()
            .filter(|o| o.is_working())
            .map(|o| o.order_ref.clone())
            .collect();
        let count = refs.len();
        for r in refs {
            self.handle_cancel_order(&r);
        }
        self.state.push_notice(
            NoticeLevel::Warning,
            format!("Requested cancel for all {count} working order(s)"),
        );
    }

    fn handle_reverse_position(
        &mut self,
        instrument_id: &str,
        direction: Direction,
        auto_priority: AutoOffsetPriority,
    ) {
        let Some(pos) = self.state.position_summary(instrument_id, direction).cloned() else {
            self.state.push_notice(
                NoticeLevel::Warning,
                format!("No {:?} position to reverse on {instrument_id}", direction),
            );
            return;
        };
        let Some(inst) = self.state.instruments.get(instrument_id).cloned() else {
            return;
        };
        let Some(quote) = self.state.quote(instrument_id).cloned() else {
            return;
        };

        let slices = plan_reverse_position(&pos, auto_priority);
        if slices.is_empty() {
            self.state.push_notice(
                NoticeLevel::Warning,
                format!("No available volume to reverse on {instrument_id}"),
            );
            return;
        }
        let price_ticks = match rapier_core::resolve_order_price(
            PricingMode::Counterparty,
            direction.opposite(),
            1,
            &inst,
            &quote.tick,
        ) {
            Ok(t) => t,
            Err(err) => {
                self.state
                    .push_notice(NoticeLevel::Error, format!("{err}"));
                return;
            }
        };
        let plan = OrderPlan {
            instrument_id: instrument_id.to_owned(),
            limit_price_ticks: price_ticks,
            slices,
        };
        self.dispatch_order_plan(&inst, &plan);
    }

    fn handle_close_all(&mut self, auto_priority: AutoOffsetPriority) {
        self.handle_cancel_all();
        let positions: Vec<rapier_core::PositionSummary> =
            self.state.position_summaries.values().cloned().collect();
        if positions.is_empty() {
            self.state
                .push_notice(NoticeLevel::Info, "No open positions to close");
            return;
        }
        for pos in positions {
            let Some(inst) = self.state.instruments.get(&pos.instrument_id).cloned() else {
                continue;
            };
            let Some(quote) = self.state.quote(&pos.instrument_id).cloned() else {
                continue;
            };
            let slices = rapier_core::plan_close_position(&pos, auto_priority);
            if slices.is_empty() {
                continue;
            }
            let Ok(price_ticks) = rapier_core::resolve_order_price(
                PricingMode::Counterparty,
                pos.direction.opposite(),
                2,
                &inst,
                &quote.tick,
            ) else {
                continue;
            };
            let plan = OrderPlan {
                instrument_id: pos.instrument_id.clone(),
                limit_price_ticks: price_ticks,
                slices,
            };
            self.dispatch_order_plan(&inst, &plan);
        }
    }

    fn handle_load_brokers_xml(&mut self, path: &str) {
        match parse_brokers_xml_file(Path::new(path)) {
            Ok(parsed) => {
                let count = parsed.len();
                self.state.brokers = vec![builtin_simulation_broker()];
                self.state.brokers.extend(parsed);
                self.state.push_notice(
                    NoticeLevel::Success,
                    format!("Loaded {count} broker(s) from {path}"),
                );
            }
            Err(err) => {
                self.state
                    .push_notice(NoticeLevel::Error, format!("XML load error: {err}"));
            }
        }
    }

    fn drain_gateway_events(&mut self) {
        let mut batch = Vec::new();
        if let Some(active) = &self.gateway {
            let rx = active.as_gateway().events();
            while let Ok(ev) = rx.try_recv() {
                batch.push(ev);
                if batch.len() >= 512 {
                    break;
                }
            }
        }
        for ev in batch {
            self.handle_ctp_event(ev);
        }
    }

    fn handle_ctp_event(&mut self, ev: CtpEvent) {
        match ev {
            CtpEvent::TraderFrontConnected => {
                self.state.account.td_connected = true;
                self.state.phase = SessionPhase::Authenticating;
                if let (Some(active), Some(login)) = (&self.gateway, &self.pending_login) {
                    let auth_req = AuthenticateRequest {
                        broker_id: login.broker.broker_id.clone(),
                        user_id: login.user_id.clone(),
                        app_id: login.app_id.clone(),
                        auth_code: login.auth_code.clone(),
                        user_product_info: "RapierDesk".to_owned(),
                    };
                    let _ = active.as_gateway().authenticate(&auth_req);
                }
                self.state.dirty = true;
            }
            CtpEvent::MdFrontConnected => {
                self.state.account.md_connected = true;
                if let (Some(active), Some(login)) = (&self.gateway, &self.pending_login) {
                    let md_req = BridgeLoginRequest {
                        broker_id: login.broker.broker_id.clone(),
                        user_id: login.user_id.clone(),
                        password: login.password.clone(),
                        user_product_info: "RapierDesk".to_owned(),
                    };
                    let _ = active.as_gateway().login_md(&md_req);
                }
                self.state.dirty = true;
            }
            CtpEvent::TraderFrontDisconnected { reason } => {
                self.state.account.td_connected = false;
                self.state.push_notice(
                    NoticeLevel::Warning,
                    format!("Trade front disconnected (reason={reason})"),
                );
            }
            CtpEvent::MdFrontDisconnected { reason } => {
                self.state.account.md_connected = false;
                self.state.push_notice(
                    NoticeLevel::Warning,
                    format!("MD front disconnected (reason={reason})"),
                );
            }
            CtpEvent::RspAuthenticate { error, .. } => {
                if let Some(err) = error {
                    self.state.phase = SessionPhase::Disconnected;
                    self.state.push_notice(
                        NoticeLevel::Error,
                        format!("Auth failed ({}): {}", err.error_id, err.error_msg),
                    );
                    return;
                }
                self.state.phase = SessionPhase::LoggingIn;
                if let (Some(active), Some(login)) = (&self.gateway, &self.pending_login) {
                    let td_req = BridgeLoginRequest {
                        broker_id: login.broker.broker_id.clone(),
                        user_id: login.user_id.clone(),
                        password: login.password.clone(),
                        user_product_info: "RapierDesk".to_owned(),
                    };
                    let _ = active.as_gateway().login_trader(&td_req);
                }
                self.state.dirty = true;
            }
            CtpEvent::RspTraderLogin { data, error, .. } => {
                if let Some(err) = error {
                    // CTP ErrorID 140/141: weak/first-login password change required
                    if err.error_id == 140 || err.error_id == 141 {
                        self.state.phase = SessionPhase::PasswordChangeRequired {
                            reason: err.error_msg,
                        };
                        self.state.dirty = true;
                        return;
                    }
                    self.state.phase = SessionPhase::Disconnected;
                    self.state.push_notice(
                        NoticeLevel::Error,
                        format!("Login failed ({}): {}", err.error_id, err.error_msg),
                    );
                    return;
                }
                if let Some(info) = data {
                    self.state.front_id = info.front_id;
                    self.state.session_id = info.session_id;
                    self.state.account.snapshot.trading_day = info.trading_day.clone();
                    if let Ok(max_ref) = info.max_order_ref.trim().parse::<u64>() {
                        self.state.order_ref_gen.advance_to(max_ref);
                    }
                }
                if self
                    .pending_login
                    .as_ref()
                    .is_some_and(|l| l.simulate_password_change)
                {
                    self.state.phase = SessionPhase::PasswordChangeRequired {
                        reason: "Broker policy requires updating your initial password before trading."
                            .to_owned(),
                    };
                    self.state.dirty = true;
                } else {
                    self.enqueue_query(QueuedQuery::SettlementInfo);
                }
            }
            CtpEvent::RspMdLogin { error, .. } => {
                if let Some(err) = error {
                    self.state.push_notice(
                        NoticeLevel::Warning,
                        format!("MD login error ({}): {}", err.error_id, err.error_msg),
                    );
                }
            }
            CtpEvent::RspPasswordUpdate { error, .. } => {
                if let Some(err) = error {
                    self.state.push_notice(
                        NoticeLevel::Error,
                        format!("Password update rejected ({}): {}", err.error_id, err.error_msg),
                    );
                } else {
                    self.state
                        .push_notice(NoticeLevel::Success, "Password updated successfully");
                    self.enqueue_query(QueuedQuery::SettlementInfo);
                }
            }
            CtpEvent::RspQrySettlementInfo {
                trading_day,
                content,
                is_last,
                error,
                ..
            } => {
                if let Some(err) = error {
                    self.state.push_notice(
                        NoticeLevel::Error,
                        format!("Settlement query error ({}): {}", err.error_id, err.error_msg),
                    );
                    return;
                }
                if !trading_day.is_empty() {
                    self.state.settlement_day = trading_day;
                }
                self.state.settlement_buf.push_str(&content);
                if is_last {
                    let day = if self.state.settlement_day.is_empty() {
                        self.state.account.snapshot.trading_day.clone()
                    } else {
                        self.state.settlement_day.clone()
                    };
                    let text = if self.state.settlement_buf.trim().is_empty() {
                        format!("No prior settlement records for trading day {day}.")
                    } else {
                        self.state.settlement_buf.clone()
                    };
                    self.state.phase = SessionPhase::SettlementPending {
                        content: text,
                        trading_day: day,
                    };
                    self.state.dirty = true;
                }
            }
            CtpEvent::RspSettlementInfoConfirm { error, .. } => {
                if let Some(err) = error {
                    self.state.push_notice(
                        NoticeLevel::Error,
                        format!("Settlement confirm error ({}): {}", err.error_id, err.error_msg),
                    );
                    return;
                }
                // In simulation mode, seed realistic Yesterday SHFE/CFFEX positions + a resting working order
                // through SimCtpGateway's official API so the workspace immediately displays rich multi-day state.
                if !self.sim_seeded
                    && let Some(sim) = self.gateway.as_ref().and_then(ActiveGateway::as_sim)
                {
                    self.sim_seeded = true;
                    let _ = sim.seed_yesterday_position("rb2510", CtpDirection::Buy, 3, 3438.0);
                    let _ = sim.seed_yesterday_position("au2506", CtpDirection::Buy, 1, 617.80);
                    let _ = sim.seed_yesterday_position("IF2506", CtpDirection::Sell, 1, 3930.0);
                    let resting_ref = self.state.order_ref_gen.next_ref();
                    let _ = sim.insert_order(&BridgeOrderInsertRequest {
                        instrument_id: "rb2510".to_owned(),
                        exchange_id: "SHFE".to_owned(),
                        order_ref: resting_ref,
                        direction: CtpDirection::Buy,
                        offset_flag: rapier_ctp_bridge::CtpOffsetFlag::Open,
                        hedge_flag: CtpHedgeFlag::Speculation,
                        order_price_type: CtpOrderPriceType::LimitPrice,
                        limit_price: 3410.0,
                        volume: 2,
                    });
                }

                self.state.phase = SessionPhase::Ready;
                self.enqueue_query(QueuedQuery::Instruments);
                self.enqueue_query(QueuedQuery::TradingAccount);
                self.enqueue_query(QueuedQuery::Positions);
                self.enqueue_query(QueuedQuery::PositionDetails);
                self.enqueue_query(QueuedQuery::Orders);
                self.enqueue_query(QueuedQuery::Trades);

                self.state.push_notice(
                    NoticeLevel::Success,
                    format!(
                        "Settlement confirmed ({}) — syncing contracts & account",
                        self.state.account.snapshot.trading_day
                    ),
                );
            }
            CtpEvent::RspQryInstrument {
                data,
                is_last,
                error,
                ..
            } => {
                if let Some(err) = error {
                    tracing::warn!(error_id = err.error_id, msg = %err.error_msg, "RspQryInstrument error");
                    return;
                }
                if let Some(info) = data {
                    self.state.ingest_instrument(info);
                }
                if is_last {
                    let ids: Vec<String> = self.state.instruments.keys().cloned().collect();
                    let count = ids.len();
                    if let Some(active) = &self.gateway
                        && !ids.is_empty()
                    {
                        let _ = active.as_gateway().subscribe_market_data(&ids);
                    }
                    if let Some(sim) = self.gateway.as_ref().and_then(ActiveGateway::as_sim) {
                        let _ = sim.step_ticks();
                    }
                    self.state.push_notice(
                        NoticeLevel::Success,
                        format!("Synced {count} contract(s) and subscribed market data"),
                    );
                }
            }
            CtpEvent::RspQryTradingAccount { data, error, .. } => {
                if let Some(err) = error {
                    tracing::warn!(error_id = err.error_id, msg = %err.error_msg, "RspQryTradingAccount error");
                    return;
                }
                if let Some(acc) = data {
                    self.state.ingest_trading_account(acc);
                }
            }
            CtpEvent::RspQryInvestorPosition {
                data,
                is_last,
                error,
                ..
            } => {
                if let Some(err) = error {
                    tracing::warn!(error_id = err.error_id, msg = %err.error_msg, "RspQryInvestorPosition error");
                    return;
                }
                if !self.receiving_positions {
                    self.state.position_summaries.clear();
                    self.receiving_positions = true;
                }
                if let Some(pos) = data {
                    self.state.ingest_position(pos);
                }
                if is_last {
                    self.receiving_positions = false;
                }
            }
            CtpEvent::RspQryInvestorPositionDetail {
                data,
                is_last,
                error,
                ..
            } => {
                if let Some(err) = error {
                    tracing::warn!(error_id = err.error_id, msg = %err.error_msg, "RspQryInvestorPositionDetail error");
                    return;
                }
                if !self.receiving_position_details {
                    self.state.position_details.clear();
                    self.receiving_position_details = true;
                }
                if let Some(detail) = data {
                    self.state.ingest_position_detail(detail);
                }
                if is_last {
                    self.receiving_position_details = false;
                }
            }
            CtpEvent::RspQryOrder { data, .. } => {
                if let Some(ord) = data {
                    self.state.ingest_order(ord);
                }
            }
            CtpEvent::RspQryTrade { data, .. } => {
                if let Some(trade) = data {
                    self.state.ingest_trade(trade);
                }
            }
            CtpEvent::RtnDepthMarketData(md) => {
                self.state.ingest_depth_market_data(md);
            }
            CtpEvent::RtnOrder(ord) => {
                tracing::info!(
                    order_ref = %ord.order_ref,
                    instrument_id = %ord.instrument_id,
                    status = ?ord.order_status,
                    traded = ord.volume_traded,
                    orig = ord.volume_total_original,
                    msg = %ord.status_msg,
                    "RtnOrder"
                );
                self.state.ingest_order(ord);
                self.enqueue_query(QueuedQuery::TradingAccount);
                self.enqueue_query(QueuedQuery::Positions);
            }
            CtpEvent::RtnTrade(trade) => {
                tracing::info!(
                    trade_id = %trade.trade_id,
                    order_ref = %trade.order_ref,
                    instrument_id = %trade.instrument_id,
                    price = trade.price,
                    volume = trade.volume,
                    "RtnTrade"
                );
                let msg = format!(
                    "Filled #{} {} {:?} x{} @ {:.2}",
                    trade.order_ref, trade.instrument_id, trade.direction, trade.volume, trade.price
                );
                self.state.ingest_trade(trade);
                self.state.push_notice(NoticeLevel::Success, msg);
                self.enqueue_query(QueuedQuery::TradingAccount);
                self.enqueue_query(QueuedQuery::Positions);
                self.enqueue_query(QueuedQuery::PositionDetails);
            }
            CtpEvent::RspOrderInsert {
                instrument_id,
                order_ref,
                error,
                ..
            }
            | CtpEvent::ErrRtnOrderInsert {
                instrument_id,
                order_ref,
                error,
                ..
            } => {
                self.state.pending_guard.complete(&instrument_id);
                if let Some(err) = error {
                    tracing::warn!(
                        order_ref = %order_ref,
                        instrument_id = %instrument_id,
                        error_id = err.error_id,
                        error_msg = %err.error_msg,
                        "Order rejected by CTP"
                    );
                    if let Some(o) = self.state.orders_by_ref.get_mut(&order_ref) {
                        o.status = OrderStatus::Rejected;
                        o.status_msg = format!("[{}] {}", err.error_id, err.error_msg);
                    }
                    self.state.push_notice(
                        NoticeLevel::Error,
                        format!("Order #{order_ref} rejected: {}", err.error_msg),
                    );
                }
            }
            CtpEvent::RspOrderAction {
                order_ref, error, ..
            }
            | CtpEvent::ErrRtnOrderAction {
                order_ref, error, ..
            } => {
                if let Some(err) = error {
                    self.state.push_notice(
                        NoticeLevel::Error,
                        format!("Cancel #{order_ref} failed: {}", err.error_msg),
                    );
                }
            }
            CtpEvent::RspError { source, error, .. } => {
                tracing::warn!(?source, error_id = error.error_id, msg = %error.error_msg, "CTP RspError");
                self.state.push_notice(
                    NoticeLevel::Error,
                    format!("[{source:?} {}] {}", error.error_id, error.error_msg),
                );
            }
            CtpEvent::TraderHeartBeatWarning { .. }
            | CtpEvent::MdHeartBeatWarning { .. }
            | CtpEvent::RspSubMarketData { .. }
            | CtpEvent::RspUnSubMarketData { .. } => {}
        }
    }
}

fn run_engine_loop(
    cmd_rx: Receiver<EngineCommand>,
    snap_tx: Sender<UiSnapshot>,
    config: AppConfig,
) {
    let ui_flush_interval = Duration::from_millis(config.effective_ui_refresh_ms());
    tracing::info!(
        flush_ms = config.effective_ui_refresh_ms(),
        "Background trading engine thread started"
    );

    let mut rt = EngineRuntime::new(&config);
    let mut deferred_snap: Option<UiSnapshot> = None;

    let init_snap = rt.state.build_snapshot();
    push_snapshot_latest(&snap_tx, &mut deferred_snap, init_snap);

    let mut last_flush = Instant::now();
    let mut last_sim_tick = Instant::now();

    loop {
        let next_flush_in = ui_flush_interval.saturating_sub(last_flush.elapsed());
        let wait_timeout = next_flush_in.min(Duration::from_millis(8));

        match cmd_rx.recv_timeout(wait_timeout) {
            Ok(cmd) => {
                if !rt.handle_command(cmd) {
                    break;
                }
                while let Ok(more_cmd) = cmd_rx.try_recv() {
                    if !rt.handle_command(more_cmd) {
                        tracing::info!("Background trading engine thread stopped");
                        return;
                    }
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        }

        // Pump rate-limited queries and drain gateway CtpEvent channel.
        rt.pump_queries();
        rt.drain_gateway_events();

        // Advance SimCtpGateway market ticks on background thread.
        if rt.state.phase.is_ready()
            && last_sim_tick.elapsed() >= SIM_TICK_INTERVAL
            && let Some(sim) = rt.gateway.as_ref().and_then(ActiveGateway::as_sim)
        {
            let _ = sim.step_ticks();
            last_sim_tick = Instant::now();
            rt.drain_gateway_events();
        }

        // Flush coalesced dirty state to UI on fixed 16-33ms cadence.
        if last_flush.elapsed() >= ui_flush_interval {
            if rt.state.dirty {
                let snap = rt.state.build_snapshot();
                deferred_snap = None;
                push_snapshot_latest(&snap_tx, &mut deferred_snap, snap);
            } else if let Some(unsent) = deferred_snap.take() {
                push_snapshot_latest(&snap_tx, &mut deferred_snap, unsent);
            }
            last_flush = Instant::now();
        }
    }

    tracing::info!("Background trading engine thread stopped");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::types::{OffsetMode, TicketPricingMode};

    #[test]
    fn end_to_end_sim_ctp_gateway_pipeline() {
        let mut rt = EngineRuntime::new(&AppConfig::default());

        rt.handle_command(EngineCommand::Login(LoginCommand {
            broker: builtin_simulation_broker(),
            user_id: "88001234".to_owned(),
            password: "sim-password".to_owned(),
            app_id: "rapier_desk_mvp".to_owned(),
            auth_code: "0000000000000000".to_owned(),
            simulate_password_change: false,
        }));

        for _ in 0..8 {
            rt.pump_queries();
            rt.drain_gateway_events();
        }
        assert!(matches!(
            rt.state.phase,
            SessionPhase::SettlementPending { .. }
        ));

        // Confirm settlement -> Ready -> instruments, account, positions, and market data flow through CtpEvent.
        rt.handle_command(EngineCommand::ConfirmSettlement);
        for _ in 0..10 {
            rt.pump_queries();
            rt.drain_gateway_events();
        }
        assert!(rt.state.phase.is_ready());
        assert!(!rt.state.quotes.is_empty());
        assert!(!rt.state.position_summaries.is_empty());

        // Submit an aggressive Counterparty Buy order on rb2510 through core order_engine + SimCtpGateway.
        let trades_before = rt.state.trades_by_id.len();
        rt.handle_command(EngineCommand::SubmitOrder(OrderSubmitCommand {
            client_token: 42,
            instrument_id: "rb2510".to_owned(),
            direction: Direction::Buy,
            offset_mode: OffsetMode::Open,
            auto_priority: AutoOffsetPriority::CloseYesterdayFirst,
            pricing_mode: TicketPricingMode::Counterparty,
            limit_price: None,
            slippage_ticks: 1,
            volume: 1,
            max_order_volume: 50,
        }));
        for _ in 0..8 {
            rt.pump_queries();
            rt.drain_gateway_events();
        }
        let snap = rt.state.build_snapshot();
        assert_eq!(snap.last_processed_client_token, 42);
        assert!(snap.trades.len() > trades_before);
    }
}
