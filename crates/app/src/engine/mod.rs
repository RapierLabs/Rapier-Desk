pub mod brokers;
pub mod state;
pub mod types;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};
use rapier_core::{
    AppConfig, AppConfigStore, AutoOffsetPriority, ConfigFormat, CredentialStore, Direction,
    KeyringCredentialStore, OrderPlan, OrderStatus, PricingMode, SavedCredentials,
    default_app_data_dir, parse_brokers_xml_file, plan_order, plan_reverse_position,
};
use rapier_ctp_bridge::{
    AuthenticateRequest, CtpConnectionConfig, CtpDirection, CtpEvent, CtpGateway, CtpHedgeFlag,
    CtpOrderPriceType, LoginRequest as BridgeLoginRequest, NativeCtpGateway, OrderActionRequest,
    OrderInsertRequest as BridgeOrderInsertRequest, PasswordUpdateRequest, QueryFilter,
    QueryRateLimiter, SimConfig, SimCtpGateway,
};

use crate::engine::brokers::{
    SIM_BROKER_ID, builtin_simulation_broker, default_brokers_xml_path, is_simulation_broker,
};
use crate::engine::state::{
    EngineState, dir_to_ctp, make_order_key, offset_to_ctp, shanghai_clock_str,
    shanghai_trading_day_str,
};
use crate::engine::types::{
    EngineCommand, LoadedCredentialsResult, LoginCommand, NoticeLevel, OrderSubmitCommand,
    SessionPhase, UiSnapshot, format_price,
};

/// Simulation market data tick cadence (180ms for lively, readable terminal updates).
const SIM_TICK_INTERVAL: Duration = Duration::from_millis(180);

/// Periodic CTP `ReqQryTradingAccount` sync cadence (rate-limited by `QueryRateLimiter`).
const ACCOUNT_POLL_INTERVAL: Duration = Duration::from_secs(5);

/// Maximum wait for an in-flight CTP query before recovering the queue.
const IN_FLIGHT_QUERY_TIMEOUT: Duration = Duration::from_secs(12);

/// Maximum retry attempts for CTP ErrorID 90 ("query not ready").
const MAX_QUERY_RETRIES: u8 = 5;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    in_flight_query: Option<(QueuedQuery, Instant)>,
    query_retries: HashMap<QueuedQuery, u8>,
    config_store: Option<AppConfigStore>,
    credential_store: Box<dyn CredentialStore>,
    /// Tracks whether we are receiving a fresh position/detail query batch to replace stale rows.
    receiving_positions: bool,
    receiving_position_details: bool,
    sim_seeded: bool,
    /// Tracks whether the market-data front has completed `RspMdLogin`.
    md_logged_in: bool,
    /// Instruments desired for market-data subscription (retained across MD reconnects).
    desired_subscriptions: HashSet<String>,
    /// Instruments already subscribed to market data on the active MD connection.
    subscribed_instruments: HashSet<String>,
}

impl EngineRuntime {
    fn new(config: &AppConfig) -> Self {
        Self::new_with_credential_store(config, Box::new(KeyringCredentialStore::new()))
    }

    fn new_with_credential_store(
        config: &AppConfig,
        credential_store: Box<dyn CredentialStore>,
    ) -> Self {
        let mut state = EngineState::new();
        let xml_path = config
            .brokers_xml_path
            .clone()
            .filter(|p| p.is_file())
            .or_else(default_brokers_xml_path);
        if let Some(path) = xml_path {
            match parse_brokers_xml_file(&path) {
                Ok(parsed) if !parsed.is_empty() => {
                    let count = parsed.len();
                    let mut list = parsed;
                    list.push(builtin_simulation_broker());
                    state.brokers = list;
                    tracing::info!(
                        path = %path.display(),
                        brokers = count,
                        "Loaded brokers XML on startup"
                    );
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!(
                        path = %path.display(),
                        error = %err,
                        "Failed to parse default brokers XML on startup"
                    );
                }
            }
        }
        let config_store = default_app_data_dir().ok().map(AppConfigStore::new);
        Self {
            state,
            gateway: None,
            pending_login: None,
            query_queue: VecDeque::new(),
            query_limiter: QueryRateLimiter::new(0.9, 1.0),
            in_flight_query: None,
            query_retries: HashMap::new(),
            config_store,
            credential_store,
            receiving_positions: false,
            receiving_position_details: false,
            sim_seeded: false,
            md_logged_in: false,
            desired_subscriptions: HashSet::new(),
            subscribed_instruments: HashSet::new(),
        }
    }

    fn publish_loaded_credentials(
        &mut self,
        broker_id: String,
        credentials: Option<SavedCredentials>,
    ) {
        self.state.credentials_seq += 1;
        self.state.loaded_credentials = Some(LoadedCredentialsResult {
            seq: self.state.credentials_seq,
            broker_id,
            credentials,
        });
        self.state.dirty = true;
    }

    fn subscribe_new_instruments(&mut self, ids: &[String]) -> usize {
        let mut seen = HashSet::new();
        let mut to_sub = Vec::new();
        for id in ids {
            if id.is_empty() {
                continue;
            }
            self.desired_subscriptions.insert(id.clone());
            if !self.subscribed_instruments.contains(id.as_str()) && seen.insert(id.as_str()) {
                to_sub.push(id.clone());
            }
        }
        if to_sub.is_empty() || !self.md_logged_in {
            return 0;
        }
        if let Some(active) = &self.gateway {
            if let Err(err) = active.as_gateway().subscribe_market_data(&to_sub) {
                tracing::warn!(error = %err, count = to_sub.len(), "subscribe_market_data failed");
                return 0;
            }
            for id in &to_sub {
                self.subscribed_instruments.insert(id.clone());
            }
            if let Some(sim) = active.as_sim() {
                let _ = sim.step_ticks();
            }
            return to_sub.len();
        }
        0
    }

    fn flush_desired_subscriptions(&mut self) -> usize {
        let mut pending: Vec<String> = self
            .desired_subscriptions
            .iter()
            .filter(|id| !self.subscribed_instruments.contains(id.as_str()))
            .cloned()
            .collect();
        pending.sort();
        self.subscribe_new_instruments(&pending)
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

        if let Some((cur, started)) = self.in_flight_query {
            if started.elapsed() < IN_FLIGHT_QUERY_TIMEOUT {
                return;
            }
            tracing::warn!(query = ?cur, "In-flight CTP query timed out; clearing lock");
            self.in_flight_query = None;
        }

        if let Some(&next_q) = self.query_queue.front() {
            // For Live CTP, strictly obey SFIT's ~1 req/sec token-bucket rate limiter.
            if !is_sim && self.query_limiter.try_acquire().is_err() {
                return;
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
            match res {
                Ok(_) => {
                    self.in_flight_query = Some((next_q, Instant::now()));
                }
                Err(err) => {
                    tracing::warn!(?next_q, error = %err, "Queued CTP query failed");
                    let should_retry = matches!(
                        err,
                        rapier_ctp_bridge::BridgeError::RateLimited { .. }
                            | rapier_ctp_bridge::BridgeError::RequestFailed { code: -2 | -3, .. }
                    );
                    if should_retry {
                        self.query_queue.push_front(next_q);
                    }
                }
            }
        }
    }

    fn finish_in_flight_query(
        &mut self,
        q: QueuedQuery,
        is_last: bool,
        error: Option<&rapier_ctp_bridge::CtpErrorInfo>,
    ) {
        if (error.is_some() || is_last) && self.in_flight_query.is_some_and(|(cur, _)| cur == q) {
            self.in_flight_query = None;
        }
        if let Some(err) = error {
            if err.error_id == 90 {
                let retries = self.query_retries.entry(q).or_insert(0);
                *retries += 1;
                if *retries <= MAX_QUERY_RETRIES {
                    tracing::warn!(
                        query = ?q,
                        attempt = *retries,
                        "CTP query returned ErrorID 90 (not ready); re-enqueueing"
                    );
                    self.enqueue_query(q);
                } else {
                    tracing::warn!(
                        query = ?q,
                        attempts = *retries,
                        "CTP query exceeded max ErrorID 90 retries"
                    );
                }
            }
        } else if is_last {
            self.query_retries.remove(&q);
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
            EngineCommand::CancelOrder {
                front_id,
                session_id,
                order_ref,
                order_sys_id,
            } => self.handle_cancel_order(front_id, session_id, &order_ref, &order_sys_id),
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
            EngineCommand::RefreshAccount => {
                if self.state.phase.is_ready() {
                    self.enqueue_query(QueuedQuery::TradingAccount);
                    self.enqueue_query(QueuedQuery::Positions);
                    self.enqueue_query(QueuedQuery::PositionDetails);
                    self.enqueue_query(QueuedQuery::Orders);
                    self.enqueue_query(QueuedQuery::Trades);
                    self.state.push_notice(
                        NoticeLevel::Info,
                        "正在向柜台查询最新资金、持仓、委托与成交...",
                    );
                }
            }
            EngineCommand::SelectChartContract { instrument_id } => {
                self.state.ensure_chart_series(&instrument_id);
                if self.state.phase.is_ready() {
                    self.subscribe_new_instruments(&[instrument_id]);
                }
            }
            EngineCommand::LoadBrokersXml { path } => self.handle_load_brokers_xml(&path),
            EngineCommand::LoadCredentials { broker_id } => {
                if broker_id.trim().is_empty() || broker_id == SIM_BROKER_ID {
                    self.publish_loaded_credentials(broker_id, None);
                } else {
                    match self.credential_store.load(&broker_id) {
                        Ok(creds) => self.publish_loaded_credentials(broker_id, creds),
                        Err(err) => {
                            tracing::warn!(
                                broker_id = %broker_id,
                                error = %err,
                                "Failed to load credentials from OS keychain"
                            );
                            self.publish_loaded_credentials(broker_id, None);
                        }
                    }
                }
            }
            EngineCommand::SaveCredentials {
                broker_id,
                credentials,
            } => {
                if broker_id != SIM_BROKER_ID
                    && !credentials.is_empty()
                    && let Err(err) = self.credential_store.save(&broker_id, &credentials)
                {
                    tracing::warn!(
                        broker_id = %broker_id,
                        error = %err,
                        "Failed to save credentials to OS keychain"
                    );
                    self.state.push_notice(
                        NoticeLevel::Warning,
                        format!("保存凭据到系统钥匙串失败: {err}"),
                    );
                }
            }
            EngineCommand::DeleteCredentials { broker_id } => {
                if broker_id != SIM_BROKER_ID {
                    match self.credential_store.delete(&broker_id) {
                        Ok(()) => {
                            self.publish_loaded_credentials(broker_id, None);
                            self.state.push_notice(
                                NoticeLevel::Info,
                                "已从系统钥匙串清除该期货公司的凭据",
                            );
                        }
                        Err(err) => {
                            tracing::warn!(
                                broker_id = %broker_id,
                                error = %err,
                                "Failed to delete credentials from OS keychain"
                            );
                        }
                    }
                }
            }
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
        self.md_logged_in = false;
        self.desired_subscriptions.clear();
        self.subscribed_instruments.clear();

        let is_sim = is_simulation_broker(&req.broker);
        if !is_sim {
            if req.user_id.trim().is_empty() {
                self.state
                    .push_notice(NoticeLevel::Error, "请输入用户名 / 资金账号 (User ID)");
                return;
            }
            if req.password.is_empty() {
                self.state
                    .push_notice(NoticeLevel::Error, "请输入交易密码 (Password)");
                return;
            }
            if req.auth_code.trim().is_empty() {
                self.state
                    .push_notice(NoticeLevel::Error, "请输入授权码 (AuthCode)");
                return;
            }

            if req.remember_credentials {
                let creds = SavedCredentials {
                    user_id: req.user_id.clone(),
                    password: req.password.clone(),
                    app_id: req.app_id.clone(),
                    auth_code: req.auth_code.clone(),
                };
                if let Err(err) = self.credential_store.save(&req.broker.broker_id, &creds) {
                    tracing::warn!(
                        broker_id = %req.broker.broker_id,
                        error = %err,
                        "Failed to save credentials to OS keychain on login"
                    );
                }
            } else if let Err(err) = self.credential_store.delete(&req.broker.broker_id) {
                tracing::warn!(
                    broker_id = %req.broker.broker_id,
                    error = %err,
                    "Failed to delete credentials from OS keychain on login"
                );
            }
        }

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
            let selected_server = req
                .broker
                .servers
                .get(req.server_idx)
                .or_else(|| req.broker.servers.first());
            let trade_fronts = selected_server
                .map(|s| s.trading_fronts.clone())
                .unwrap_or_default();
            let md_fronts = selected_server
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
        self.in_flight_query = None;
        self.query_retries.clear();
        self.md_logged_in = false;
        self.desired_subscriptions.clear();
        self.subscribed_instruments.clear();
        self.state.phase = SessionPhase::Disconnected;
        self.state.account.md_connected = false;
        self.state.account.td_connected = false;
        self.state.pending_guard.clear();
        self.state
            .push_notice(NoticeLevel::Info, "Disconnected from trading session");
    }

    fn handle_submit_order(&mut self, req: OrderSubmitCommand) {
        self.state.last_processed_client_token =
            self.state.last_processed_client_token.max(req.client_token);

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

        let core_pricing =
            req.pricing_mode
                .to_core_mode(req.limit_price, quote.tick.last_price, inst.price_tick);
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
                self.state.push_notice(NoticeLevel::Error, format!("{err}"));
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
            let order_key = make_order_key(
                self.state.front_id,
                self.state.session_id,
                &order_ref,
                inst.exchange.as_code(),
                None,
            );
            self.state.orders.insert(
                order_key.clone(),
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
                if let Some(o) = self.state.orders.get_mut(&order_key) {
                    o.status = OrderStatus::Rejected;
                    o.status_msg = format!("{err}");
                }
                tracing::warn!(order_ref = %order_ref, error = %err, "ReqOrderInsert failed");
                self.state.push_notice(
                    NoticeLevel::Error,
                    format!("Order #{order_ref} failed: {err}"),
                );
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

    fn handle_cancel_order(
        &mut self,
        front_id: i32,
        session_id: i32,
        order_ref: &str,
        order_sys_id: &str,
    ) {
        let trimmed_ref = order_ref.trim();
        let trimmed_sys = order_sys_id.trim();
        let key = make_order_key(
            front_id,
            session_id,
            trimmed_ref,
            "",
            (!trimmed_sys.is_empty()).then_some(trimmed_sys),
        );
        let ord = self.state.orders.get(&key).cloned().or_else(|| {
            if !trimmed_sys.is_empty() {
                self.state
                    .orders
                    .values()
                    .find(|o| o.order_sys_id.as_deref() == Some(trimmed_sys))
                    .cloned()
            } else {
                None
            }
        });
        let Some(ord) = ord else {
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
        tracing::info!(
            front_id = ord.front_id,
            session_id = ord.session_id,
            order_ref = %ord.order_ref,
            instrument_id = %ord.instrument_id,
            "Submitting ReqOrderAction cancel"
        );
        if let Err(err) = active.as_gateway().cancel_order(&req) {
            self.state
                .push_notice(NoticeLevel::Error, format!("Cancel failed: {err}"));
        }
    }

    fn handle_cancel_by_contract(&mut self, instrument_id: &str) {
        let targets: Vec<(i32, i32, String, String)> = self
            .state
            .orders
            .values()
            .filter(|o| o.instrument_id == instrument_id && o.is_working())
            .map(|o| {
                (
                    o.front_id,
                    o.session_id,
                    o.order_ref.clone(),
                    o.order_sys_id.clone().unwrap_or_default(),
                )
            })
            .collect();
        let count = targets.len();
        for (front_id, session_id, order_ref, order_sys_id) in targets {
            self.handle_cancel_order(front_id, session_id, &order_ref, &order_sys_id);
        }
        self.state.push_notice(
            NoticeLevel::Warning,
            format!("Requested cancel for {count} working order(s) on {instrument_id}"),
        );
    }

    fn handle_cancel_all(&mut self) {
        let targets: Vec<(i32, i32, String, String)> = self
            .state
            .orders
            .values()
            .filter(|o| o.is_working())
            .map(|o| {
                (
                    o.front_id,
                    o.session_id,
                    o.order_ref.clone(),
                    o.order_sys_id.clone().unwrap_or_default(),
                )
            })
            .collect();
        let count = targets.len();
        for (front_id, session_id, order_ref, order_sys_id) in targets {
            self.handle_cancel_order(front_id, session_id, &order_ref, &order_sys_id);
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
        let Some(pos) = self
            .state
            .position_summary(instrument_id, direction)
            .cloned()
        else {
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
                self.state.push_notice(NoticeLevel::Error, format!("{err}"));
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
                let mut list = parsed;
                list.push(builtin_simulation_broker());
                self.state.brokers = list;
                self.state.push_notice(
                    NoticeLevel::Success,
                    format!("已加载 {count} 家期货公司 ({path})"),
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
                if batch.len() >= 4096 {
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
                self.md_logged_in = false;
                self.subscribed_instruments.clear();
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
                        reason:
                            "Broker policy requires updating your initial password before trading."
                                .to_owned(),
                    };
                    self.state.dirty = true;
                } else {
                    self.enqueue_query(QueuedQuery::SettlementInfo);
                }
            }
            CtpEvent::RspMdLogin { error, .. } => {
                if let Some(err) = error {
                    self.md_logged_in = false;
                    self.state.push_notice(
                        NoticeLevel::Warning,
                        format!("MD login error ({}): {}", err.error_id, err.error_msg),
                    );
                } else {
                    self.md_logged_in = true;
                    let flushed = self.flush_desired_subscriptions();
                    if flushed > 0 {
                        tracing::info!(
                            resubscribed = flushed,
                            "Flushed queued market data subscriptions after MD login"
                        );
                    }
                }
            }
            CtpEvent::RspPasswordUpdate { error, .. } => {
                if let Some(err) = error {
                    self.state.push_notice(
                        NoticeLevel::Error,
                        format!(
                            "Password update rejected ({}): {}",
                            err.error_id, err.error_msg
                        ),
                    );
                } else {
                    if let Some(login) = &self.pending_login
                        && !is_simulation_broker(&login.broker)
                        && login.remember_credentials
                    {
                        let creds = SavedCredentials {
                            user_id: login.user_id.clone(),
                            password: login.password.clone(),
                            app_id: login.app_id.clone(),
                            auth_code: login.auth_code.clone(),
                        };
                        if let Err(err) =
                            self.credential_store.save(&login.broker.broker_id, &creds)
                        {
                            tracing::warn!(
                                broker_id = %login.broker.broker_id,
                                error = %err,
                                "Failed to update password in OS keychain"
                            );
                        }
                    }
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
                self.finish_in_flight_query(QueuedQuery::SettlementInfo, is_last, error.as_ref());
                if let Some(err) = error {
                    self.state.push_notice(
                        NoticeLevel::Error,
                        format!(
                            "Settlement query error ({}): {}",
                            err.error_id, err.error_msg
                        ),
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
                        format!(
                            "Settlement confirm error ({}): {}",
                            err.error_id, err.error_msg
                        ),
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
                    let filled_ref = self.state.order_ref_gen.next_ref();
                    let _ = sim.insert_order(&BridgeOrderInsertRequest {
                        instrument_id: "rb2510".to_owned(),
                        exchange_id: "SHFE".to_owned(),
                        order_ref: filled_ref,
                        direction: CtpDirection::Buy,
                        offset_flag: rapier_ctp_bridge::CtpOffsetFlag::Open,
                        hedge_flag: CtpHedgeFlag::Speculation,
                        order_price_type: CtpOrderPriceType::LimitPrice,
                        limit_price: 3500.0,
                        volume: 1,
                    });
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
                self.enqueue_query(QueuedQuery::Trades);
                self.enqueue_query(QueuedQuery::Positions);
                self.enqueue_query(QueuedQuery::PositionDetails);
                self.enqueue_query(QueuedQuery::TradingAccount);
                self.enqueue_query(QueuedQuery::Orders);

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
                self.finish_in_flight_query(QueuedQuery::Instruments, is_last, error.as_ref());
                if let Some(err) = error {
                    tracing::warn!(error_id = err.error_id, msg = %err.error_msg, "RspQryInstrument error");
                    return;
                }
                if let Some(info) = data {
                    self.state.ingest_instrument(info);
                }
                if is_last {
                    let count = self.state.instruments.len();
                    self.state.push_notice(
                        NoticeLevel::Success,
                        format!(
                            "Synced {count} contract(s); awaiting trades & positions for auto-subscription"
                        ),
                    );
                }
            }
            CtpEvent::RspQryTradingAccount {
                data,
                is_last,
                error,
                ..
            } => {
                self.finish_in_flight_query(QueuedQuery::TradingAccount, is_last, error.as_ref());
                if let Some(err) = error {
                    tracing::warn!(error_id = err.error_id, msg = %err.error_msg, "RspQryTradingAccount error");
                    return;
                }
                if let Some(acc) = data {
                    tracing::debug!(
                        account_id = %acc.account_id,
                        balance = acc.balance,
                        available = acc.available,
                        curr_margin = acc.curr_margin,
                        close_profit = acc.close_profit,
                        position_profit = acc.position_profit,
                        commission = acc.commission,
                        "RspQryTradingAccount ingested"
                    );
                    self.state.ingest_trading_account(acc);
                }
            }
            CtpEvent::RspQryInvestorPosition {
                data,
                is_last,
                error,
                ..
            } => {
                self.finish_in_flight_query(QueuedQuery::Positions, is_last, error.as_ref());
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
                    let mut held_ids: Vec<String> = self
                        .state
                        .position_summaries
                        .values()
                        .filter(|p| p.total_volume > 0 && !p.instrument_id.is_empty())
                        .map(|p| p.instrument_id.clone())
                        .collect();
                    held_ids.sort();
                    held_ids.dedup();
                    let newly_sub = self.subscribe_new_instruments(&held_ids);
                    if newly_sub > 0 {
                        tracing::info!(
                            held_contracts = held_ids.len(),
                            newly_subscribed = newly_sub,
                            "Subscribed market data for held position contracts"
                        );
                        self.state.push_notice(
                            NoticeLevel::Success,
                            format!(
                                "已默认订阅持仓合约行情 {} 个 ({})",
                                held_ids.len(),
                                held_ids.join(", ")
                            ),
                        );
                    }
                }
            }
            CtpEvent::RspQryInvestorPositionDetail {
                data,
                is_last,
                error,
                ..
            } => {
                self.finish_in_flight_query(QueuedQuery::PositionDetails, is_last, error.as_ref());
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
                    let mut detail_ids: Vec<String> = self
                        .state
                        .position_details
                        .iter()
                        .filter(|d| d.volume > 0 && !d.instrument_id.is_empty())
                        .map(|d| d.instrument_id.clone())
                        .collect();
                    detail_ids.sort();
                    detail_ids.dedup();
                    self.subscribe_new_instruments(&detail_ids);
                }
            }
            CtpEvent::RspQryOrder {
                data,
                is_last,
                error,
                ..
            } => {
                self.finish_in_flight_query(QueuedQuery::Orders, is_last, error.as_ref());
                if let Some(err) = error {
                    tracing::warn!(error_id = err.error_id, msg = %err.error_msg, "RspQryOrder error");
                    return;
                }
                if let Some(ord) = data {
                    self.state.ingest_order(ord);
                }
                if is_last {
                    tracing::info!(
                        orders = self.state.orders.len(),
                        "Synced orders via RspQryOrder"
                    );
                }
            }
            CtpEvent::RspQryTrade {
                data,
                is_last,
                error,
                ..
            } => {
                self.finish_in_flight_query(QueuedQuery::Trades, is_last, error.as_ref());
                if let Some(err) = error {
                    tracing::warn!(error_id = err.error_id, msg = %err.error_msg, "RspQryTrade error");
                    return;
                }
                if let Some(trade) = data {
                    self.state.ingest_trade(trade);
                }
                if is_last {
                    let mut traded_ids: Vec<String> = self
                        .state
                        .trades
                        .values()
                        .filter(|t| !t.instrument_id.is_empty())
                        .map(|t| t.instrument_id.clone())
                        .collect();
                    traded_ids.sort();
                    traded_ids.dedup();

                    let newly_sub = self.subscribe_new_instruments(&traded_ids);
                    let total_traded = traded_ids.len();
                    if total_traded > 0 {
                        tracing::info!(
                            traded_contracts = total_traded,
                            newly_subscribed = newly_sub,
                            "Subscribed market data for traded contracts"
                        );
                        self.state.push_notice(
                            NoticeLevel::Success,
                            format!(
                                "已默认订阅成交合约行情 {total_traded} 个 ({})",
                                traded_ids.join(", ")
                            ),
                        );
                    }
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
                let traded_inst = trade.instrument_id.clone();
                let msg = format!(
                    "Filled #{} {} {:?} x{} @ {:.2}",
                    trade.order_ref,
                    trade.instrument_id,
                    trade.direction,
                    trade.volume,
                    trade.price
                );
                self.state.ingest_trade(trade);
                self.subscribe_new_instruments(&[traded_inst]);
                self.state.push_notice(NoticeLevel::Success, msg);
                self.enqueue_query(QueuedQuery::TradingAccount);
                self.enqueue_query(QueuedQuery::Positions);
                self.enqueue_query(QueuedQuery::PositionDetails);
            }
            CtpEvent::RspOrderInsert {
                instrument_id,
                exchange_id,
                order_ref,
                error,
                ..
            }
            | CtpEvent::ErrRtnOrderInsert {
                instrument_id,
                exchange_id,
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
                    let key = make_order_key(
                        self.state.front_id,
                        self.state.session_id,
                        &order_ref,
                        &exchange_id,
                        None,
                    );
                    if let Some(o) = self.state.orders.get_mut(&key) {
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
    let mut last_account_poll = Instant::now();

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

        // Periodically query authoritative CTP TradingAccount (respects token-bucket rate limiter).
        if rt.state.phase.is_ready() && last_account_poll.elapsed() >= ACCOUNT_POLL_INTERVAL {
            rt.enqueue_query(QueuedQuery::TradingAccount);
            last_account_poll = Instant::now();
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
        let store = Box::new(rapier_core::MemoryCredentialStore::new());
        let mut rt = EngineRuntime::new_with_credential_store(&AppConfig::default(), store);

        rt.handle_command(EngineCommand::Login(LoginCommand {
            broker: builtin_simulation_broker(),
            server_idx: 0,
            user_id: "88001234".to_owned(),
            password: "sim-password".to_owned(),
            app_id: "rapier_desk_mvp".to_owned(),
            auth_code: "0000000000000000".to_owned(),
            remember_credentials: false,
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

        // Confirm settlement -> Ready -> instruments, trades, positions, account, and market data flow through CtpEvent.
        rt.handle_command(EngineCommand::ConfirmSettlement);
        for _ in 0..10 {
            rt.pump_queries();
            rt.drain_gateway_events();
        }
        assert!(rt.state.phase.is_ready());
        assert!(!rt.state.quotes.is_empty());
        assert!(!rt.state.position_summaries.is_empty());
        // Startup auto-subscription subscribes all traded & held contracts (rb2510, au2506, IF2506), not untraded contracts (m2509).
        assert_eq!(rt.subscribed_instruments.len(), 3);
        assert!(rt.subscribed_instruments.contains("rb2510"));
        assert!(rt.subscribed_instruments.contains("au2506"));
        assert!(rt.subscribed_instruments.contains("IF2506"));
        assert!(!rt.subscribed_instruments.contains("m2509"));

        // Submit an aggressive Counterparty Buy order on rb2510 through core order_engine + SimCtpGateway.
        let trades_before = rt.state.trades.len();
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

    #[test]
    fn trading_account_query_and_tick_floating_pnl_calculation() {
        let store = Box::new(rapier_core::MemoryCredentialStore::new());
        let mut rt = EngineRuntime::new_with_credential_store(&AppConfig::default(), store);

        rt.handle_command(EngineCommand::Login(LoginCommand {
            broker: builtin_simulation_broker(),
            server_idx: 0,
            user_id: "88001234".to_owned(),
            password: "sim-password".to_owned(),
            app_id: "rapier_desk_mvp".to_owned(),
            auth_code: "0000000000000000".to_owned(),
            remember_credentials: false,
            simulate_password_change: false,
        }));
        for _ in 0..8 {
            rt.pump_queries();
            rt.drain_gateway_events();
        }
        rt.handle_command(EngineCommand::ConfirmSettlement);
        for _ in 0..10 {
            rt.pump_queries();
            rt.drain_gateway_events();
        }

        // Baseline after authoritative RspQryTradingAccount + RspQryInvestorPosition:
        // rb2510 has 3 yesterday long + 1 today long = 4 lots (multiplier = 10).
        let base_equity = rt.state.account.snapshot.dynamic_equity;
        let base_available = rt.state.account.snapshot.available;
        let base_pos_profit = rt.state.account.snapshot.position_profit;
        let base_rb_price = *rt
            .state
            .position_baseline_prices
            .get("rb2510")
            .expect("rb2510 baseline price should be anchored");

        // Push a +10 tick move on rb2510: 4 lots * 10 multiplier * +10 = +400.0 PnL delta.
        let sim = rt.gateway.as_ref().and_then(ActiveGateway::as_sim).unwrap();
        let _ = sim.set_market_price("rb2510", base_rb_price + 10.0);
        rt.drain_gateway_events();

        assert!(
            (rt.state.account.snapshot.position_profit - (base_pos_profit + 400.0)).abs() < 1e-6
        );
        assert!((rt.state.account.snapshot.dynamic_equity - (base_equity + 400.0)).abs() < 1e-6);
        assert!((rt.state.account.snapshot.available - (base_available + 400.0)).abs() < 1e-6);

        // Manual RefreshAccount command re-queries authoritative TradingAccount and re-anchors baseline.
        rt.handle_command(EngineCommand::RefreshAccount);
        for _ in 0..6 {
            rt.pump_queries();
            rt.drain_gateway_events();
        }
        let anchored_price = *rt.state.position_baseline_prices.get("rb2510").unwrap();
        assert!((anchored_price - (base_rb_price + 10.0)).abs() < 1e-6);
    }

    #[test]
    fn md_reconnect_resubscribes_traded_and_held_contracts() {
        let store = Box::new(rapier_core::MemoryCredentialStore::new());
        let mut rt = EngineRuntime::new_with_credential_store(&AppConfig::default(), store);

        rt.handle_command(EngineCommand::Login(LoginCommand {
            broker: builtin_simulation_broker(),
            server_idx: 0,
            user_id: "88001234".to_owned(),
            password: "sim-password".to_owned(),
            app_id: "rapier_desk_mvp".to_owned(),
            auth_code: "0000000000000000".to_owned(),
            remember_credentials: false,
            simulate_password_change: false,
        }));
        for _ in 0..8 {
            rt.pump_queries();
            rt.drain_gateway_events();
        }
        rt.handle_command(EngineCommand::ConfirmSettlement);
        for _ in 0..10 {
            rt.pump_queries();
            rt.drain_gateway_events();
        }
        assert_eq!(rt.subscribed_instruments.len(), 3);

        // Simulate MD front disconnect: active subscriptions cleared, desired set retained.
        rt.handle_ctp_event(CtpEvent::MdFrontDisconnected { reason: 4097 });
        assert!(!rt.md_logged_in);
        assert!(rt.subscribed_instruments.is_empty());
        assert_eq!(rt.desired_subscriptions.len(), 3);

        // Simulate successful MD re-login: all 3 desired contracts are automatically re-subscribed.
        rt.handle_ctp_event(CtpEvent::RspMdLogin {
            request_id: 99,
            data: None,
            error: None,
        });
        assert!(rt.md_logged_in);
        assert_eq!(rt.subscribed_instruments.len(), 3);
        assert!(rt.subscribed_instruments.contains("rb2510"));
        assert!(rt.subscribed_instruments.contains("au2506"));
        assert!(rt.subscribed_instruments.contains("IF2506"));
    }

    #[test]
    fn keychain_commands_save_load_delete_and_password_update() {
        let store = Arc::new(rapier_core::MemoryCredentialStore::new());
        let store_ref = store.clone();
        struct SharedStore(Arc<rapier_core::MemoryCredentialStore>);
        impl CredentialStore for SharedStore {
            fn load(
                &self,
                broker_id: &str,
            ) -> Result<Option<SavedCredentials>, rapier_core::CoreError> {
                self.0.load(broker_id)
            }
            fn save(
                &self,
                broker_id: &str,
                creds: &SavedCredentials,
            ) -> Result<(), rapier_core::CoreError> {
                self.0.save(broker_id, creds)
            }
            fn delete(&self, broker_id: &str) -> Result<(), rapier_core::CoreError> {
                self.0.delete(broker_id)
            }
        }

        let mut rt = EngineRuntime::new_with_credential_store(
            &AppConfig::default(),
            Box::new(SharedStore(store)),
        );

        // Simulation login never writes credentials to keychain even if remember_credentials=true.
        rt.handle_command(EngineCommand::Login(LoginCommand {
            broker: builtin_simulation_broker(),
            server_idx: 0,
            user_id: "88001234".to_owned(),
            password: "sim-password".to_owned(),
            app_id: "rapier_desk_mvp".to_owned(),
            auth_code: "0000000000000000".to_owned(),
            remember_credentials: true,
            simulate_password_change: false,
        }));
        assert_eq!(store_ref.load(SIM_BROKER_ID).unwrap(), None);

        // SaveCredentials & LoadCredentials roundtrip via UiSnapshot.
        let creds = SavedCredentials {
            user_id: "123456".to_owned(),
            password: "OldPassword!1".to_owned(),
            app_id: "simnow_client_test".to_owned(),
            auth_code: "0000000000000000".to_owned(),
        };
        rt.handle_command(EngineCommand::SaveCredentials {
            broker_id: "9999".to_owned(),
            credentials: creds.clone(),
        });
        rt.handle_command(EngineCommand::LoadCredentials {
            broker_id: "9999".to_owned(),
        });
        let snap1 = rt.state.build_snapshot();
        let loaded = snap1
            .loaded_credentials
            .expect("loaded_credentials should be populated");
        assert_eq!(loaded.broker_id, "9999");
        assert_eq!(loaded.credentials, Some(creds));

        // Password update refreshes saved password in keychain for non-simulation broker.
        rt.pending_login = Some(LoginCommand {
            broker: rapier_core::BrokerConfig {
                broker_id: "9999".to_owned(),
                broker_name: "SimNow".to_owned(),
                broker_ename: Some("simnow".to_owned()),
                servers: Vec::new(),
            },
            server_idx: 0,
            user_id: "123456".to_owned(),
            password: "NewPassword!2".to_owned(),
            app_id: "simnow_client_test".to_owned(),
            auth_code: "0000000000000000".to_owned(),
            remember_credentials: true,
            simulate_password_change: false,
        });
        rt.handle_ctp_event(CtpEvent::RspPasswordUpdate {
            request_id: 7,
            broker_id: "9999".to_owned(),
            user_id: "123456".to_owned(),
            error: None,
        });
        assert_eq!(
            store_ref.load("9999").unwrap().unwrap().password,
            "NewPassword!2"
        );

        // DeleteCredentials clears keychain and publishes None.
        rt.handle_command(EngineCommand::DeleteCredentials {
            broker_id: "9999".to_owned(),
        });
        assert_eq!(store_ref.load("9999").unwrap(), None);
        let snap2 = rt.state.build_snapshot();
        let cleared = snap2.loaded_credentials.unwrap();
        assert!(cleared.seq > loaded.seq);
        assert_eq!(cleared.credentials, None);
    }

    #[test]
    fn zero_volume_positions_are_hidden_and_partial_yd_closes_stay_accurate() {
        use rapier_ctp_bridge::events::InvestorPositionInfo;
        use rapier_ctp_bridge::types::{CtpPosiDirection, CtpPositionDate};

        let mut state = EngineState::new();
        let base_pos = |inst: &str,
                        pos_date: CtpPositionDate,
                        position: i32,
                        today_position: i32,
                        yd_position: i32| InvestorPositionInfo {
            instrument_id: inst.to_owned(),
            exchange_id: "SHFE".to_owned(),
            broker_id: "9999".to_owned(),
            investor_id: "123456".to_owned(),
            posi_direction: CtpPosiDirection::Long,
            hedge_flag: CtpHedgeFlag::Speculation,
            position_date: pos_date,
            yd_position,
            position,
            today_position,
            long_frozen: 0,
            short_frozen: 0,
            open_volume: today_position,
            close_volume: 0,
            position_cost: 0.0,
            open_cost: f64::from(position.max(0)) * 3500.0,
            use_margin: 0.0,
            frozen_margin: 0.0,
            frozen_commission: 0.0,
            commission: 0.0,
            close_profit: 0.0,
            position_profit: 0.0,
            pre_settlement_price: 3500.0,
            settlement_price: 3500.0,
            trading_day: "20261231".to_owned(),
        };

        // 1. Fully closed yesterday position still carries static yd_position = 3, position = 0 -> must be hidden.
        state.ingest_position(base_pos("rb2510", CtpPositionDate::History, 0, 0, 3));
        assert!(state.position_summaries.is_empty());

        // 2. Partially closed yesterday position: position = 2 remaining out of start-of-day yd_position = 5.
        state.ingest_position(base_pos("au2506", CtpPositionDate::History, 2, 0, 5));
        let au = state.position_summary("au2506", Direction::Buy).unwrap();
        assert_eq!(au.total_volume, 2);
        assert_eq!(au.yesterday_volume, 2);
        assert_eq!(au.today_volume, 0);

        // 3. Merged row carrying both today and yesterday lots under PositionDate::Today.
        state.ingest_position(base_pos("cu2507", CtpPositionDate::Today, 4, 1, 3));
        let cu = state.position_summary("cu2507", Direction::Buy).unwrap();
        assert_eq!(cu.total_volume, 4);
        assert_eq!(cu.today_volume, 1);
        assert_eq!(cu.yesterday_volume, 3);

        // 4. Snapshot defense-in-depth hides any mutated 0-volume row.
        state
            .position_summaries
            .get_mut(&("au2506".to_owned(), 0))
            .unwrap()
            .total_volume = 0;
        let snap = state.build_snapshot();
        assert_eq!(snap.position_summaries.len(), 1);
        assert_eq!(snap.position_summaries[0].instrument_id, "cu2507");
    }

    #[test]
    fn cross_session_orders_do_not_collide_and_sort_chronologically_across_night_and_day() {
        use rapier_ctp_bridge::events::OrderInfo;
        use rapier_ctp_bridge::types::CtpOrderStatus;

        let mut state = EngineState::new();
        let make_order =
            |front_id: i32, session_id: i32, order_ref: &str, sys_id: &str, insert_time: &str| {
                OrderInfo {
                    broker_id: "9999".to_owned(),
                    investor_id: "123456".to_owned(),
                    instrument_id: "rb2510".to_owned(),
                    exchange_id: "SHFE".to_owned(),
                    order_ref: order_ref.to_owned(),
                    order_sys_id: sys_id.to_owned(),
                    order_local_id: String::new(),
                    order_price_type: CtpOrderPriceType::LimitPrice,
                    direction: CtpDirection::Buy,
                    offset_flag: rapier_ctp_bridge::CtpOffsetFlag::Open,
                    hedge_flag: CtpHedgeFlag::Speculation,
                    limit_price: 3450.0,
                    volume_total_original: 1,
                    volume_traded: 0,
                    volume_total: 1,
                    order_status: CtpOrderStatus::NoTradeQueueing,
                    front_id,
                    session_id,
                    request_id: 0,
                    trading_day: "20261231".to_owned(),
                    insert_date: "20261231".to_owned(),
                    insert_time: insert_time.to_owned(),
                    update_time: String::new(),
                    cancel_time: String::new(),
                    status_msg: "Working".to_owned(),
                }
            };

        // Four orders across evening, post-midnight, morning, and afternoon sharing the same order_ref "1"
        state.ingest_order(make_order(1, 100, "1", "1001", "21:05:00"));
        state.ingest_order(make_order(1, 101, "1", "1002", "00:15:00"));
        state.ingest_order(make_order(2, 200, "1", "1003", "09:02:00"));
        state.ingest_order(make_order(2, 201, " 1 ", " 1004 ", "14:55:00"));

        let snap = state.build_snapshot();
        assert_eq!(snap.all_orders.len(), 4);
        assert_eq!(snap.active_orders.len(), 4);
        let times: Vec<&str> = snap
            .all_orders
            .iter()
            .map(|o| o.insert_time.as_str())
            .collect();
        assert_eq!(times, vec!["14:55:00", "09:02:00", "00:15:00", "21:05:00"]);

        // Update existing order via RspQryOrder carrying the same exchange + order_sys_id (different front/session zeroed)
        state.ingest_order(make_order(0, 0, "", "1002", "00:15:00"));
        let snap2 = state.build_snapshot();
        assert_eq!(snap2.all_orders.len(), 4);
    }

    #[test]
    fn trades_dedup_per_exchange_and_direction_and_sort_chronologically() {
        use rapier_ctp_bridge::events::TradeInfo;

        let mut state = EngineState::new();
        let make_trade =
            |exchange: &str, trade_id: &str, dir: CtpDirection, trade_time: &str| TradeInfo {
                broker_id: "9999".to_owned(),
                investor_id: "123456".to_owned(),
                instrument_id: "rb2510".to_owned(),
                exchange_id: exchange.to_owned(),
                order_ref: " 1 ".to_owned(),
                order_sys_id: "100".to_owned(),
                trade_id: trade_id.to_owned(),
                direction: dir,
                offset_flag: rapier_ctp_bridge::CtpOffsetFlag::Open,
                hedge_flag: CtpHedgeFlag::Speculation,
                price: 3450.0,
                volume: 1,
                trading_day: "20261231".to_owned(),
                trade_date: "20261231".to_owned(),
                trade_time: trade_time.to_owned(),
            };

        // Self-trade on SHFE (same trade_id on Buy and Sell) + evening/post-midnight/day trades
        state.ingest_trade(make_trade("SHFE", " 500 ", CtpDirection::Buy, "21:10:00"));
        state.ingest_trade(make_trade("SHFE", "500", CtpDirection::Sell, "21:10:00"));
        state.ingest_trade(make_trade("DCE", "500", CtpDirection::Buy, "01:05:00"));
        state.ingest_trade(make_trade("SHFE", "501", CtpDirection::Buy, "09:30:00"));

        // Duplicate Buy on SHFE trade_id "500" must overwrite in place, not duplicate
        state.ingest_trade(make_trade("SHFE", "500", CtpDirection::Buy, "21:10:00"));

        let snap = state.build_snapshot();
        assert_eq!(snap.trades.len(), 4);
        assert_eq!(snap.trades[0].trade_time, "09:30:00");
        assert_eq!(snap.trades[1].trade_time, "01:05:00");
        assert_eq!(snap.trades[2].trade_time, "21:10:00");
        assert_eq!(snap.trades[3].trade_time, "21:10:00");
    }

    #[test]
    fn query_queue_retries_on_ctp_error_90_and_serializes_in_flight() {
        let mut rt = EngineRuntime::new_with_credential_store(
            &AppConfig::default(),
            Box::new(rapier_core::MemoryCredentialStore::new()),
        );
        rt.in_flight_query = Some((QueuedQuery::Orders, Instant::now()));

        rt.handle_ctp_event(CtpEvent::RspQryOrder {
            data: None,
            request_id: 1,
            is_last: true,
            error: Some(rapier_ctp_bridge::CtpErrorInfo {
                error_id: 90,
                error_msg: "CTP:查询未就绪，请稍后重试".to_owned(),
            }),
        });

        assert!(rt.in_flight_query.is_none());
        assert_eq!(rt.query_queue.front(), Some(&QueuedQuery::Orders));
        assert_eq!(rt.query_retries.get(&QueuedQuery::Orders), Some(&1));

        // Successful completion clears retry counter and in-flight slot
        rt.in_flight_query = Some((QueuedQuery::Orders, Instant::now()));
        rt.handle_ctp_event(CtpEvent::RspQryOrder {
            data: None,
            request_id: 2,
            is_last: true,
            error: None,
        });
        assert!(rt.in_flight_query.is_none());
        assert!(!rt.query_retries.contains_key(&QueuedQuery::Orders));
    }
}
