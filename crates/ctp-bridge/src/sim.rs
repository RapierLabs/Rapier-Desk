use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, Ordering};

use crossbeam_channel::{Receiver, Sender, TrySendError};

use crate::BridgeError;
use crate::events::{
    CtpErrorInfo, CtpEvent, DepthMarketData, InstrumentInfo, InvestorPositionDetailInfo,
    InvestorPositionInfo, LoginInfo, OrderInfo, TradeInfo, TradingAccountInfo,
};
use crate::gateway::CtpGateway;
use crate::rate_limit::QueryRateLimiter;
use crate::types::{
    AuthenticateRequest, CtpDirection, CtpHedgeFlag, CtpOffsetFlag, CtpOrderPriceType,
    CtpOrderStatus, CtpPosiDirection, CtpPositionDate, LoginRequest, OrderActionRequest,
    OrderInsertRequest, PasswordUpdateRequest, QueryFilter,
};

/// Configuration for the deterministic in-process `SimCtpGateway`.
#[derive(Debug, Clone)]
pub struct SimConfig {
    pub broker_id: String,
    pub user_id: String,
    pub password: String,
    pub trading_day: String,
    pub initial_balance: f64,
    pub commission_per_lot: f64,
    pub event_channel_capacity: usize,
    pub enforce_rate_limit: bool,
    pub query_rate_per_sec: f64,
    pub seed: u64,
}

impl Default for SimConfig {
    fn default() -> Self {
        Self {
            broker_id: "9999".to_string(),
            user_id: "sim_trader".to_string(),
            password: "sim".to_string(),
            trading_day: "20261218".to_string(),
            initial_balance: 1_000_000.0,
            commission_per_lot: 3.5,
            event_channel_capacity: 8192,
            enforce_rate_limit: false,
            query_rate_per_sec: 1.0,
            seed: 42,
        }
    }
}

#[derive(Debug, Clone)]
struct SimInstrument {
    info: InstrumentInfo,
    last_price: f64,
    pre_settlement: f64,
    open_price: f64,
    high_price: f64,
    low_price: f64,
    volume: i32,
    turnover: f64,
    open_interest: f64,
}

impl SimInstrument {
    fn upper_limit(&self) -> f64 {
        round_to_tick(self.pre_settlement * 1.08, self.info.price_tick)
    }

    fn lower_limit(&self) -> f64 {
        round_to_tick(self.pre_settlement * 0.92, self.info.price_tick)
    }

    fn to_depth_tick(&self, trading_day: &str, step: u64) -> DepthMarketData {
        let tick = self.info.price_tick;
        let bid1 = round_to_tick((self.last_price - tick).max(self.lower_limit()), tick);
        let ask1 = round_to_tick((self.last_price + tick).min(self.upper_limit()), tick);

        let mut bid_prices = [0.0; 5];
        let mut ask_prices = [0.0; 5];
        let mut bid_volumes = [0; 5];
        let mut ask_volumes = [0; 5];
        for i in 0..5 {
            bid_prices[i] = round_to_tick((bid1 - (i as f64) * tick).max(self.lower_limit()), tick);
            ask_prices[i] = round_to_tick((ask1 + (i as f64) * tick).min(self.upper_limit()), tick);
            bid_volumes[i] = 15 + ((step as i32 + i as i32 * 7) % 40);
            ask_volumes[i] = 12 + ((step as i32 + i as i32 * 11) % 35);
        }

        let sec = (step % 60) as u32;
        let min = ((step / 60) % 60) as u32;
        let ms = ((step % 2) * 500) as i32;

        DepthMarketData {
            trading_day: trading_day.to_string(),
            action_day: trading_day.to_string(),
            instrument_id: self.info.instrument_id.clone(),
            exchange_id: self.info.exchange_id.clone(),
            update_time: format!("09:{min:02}:{sec:02}"),
            update_millisec: ms,
            last_price: self.last_price,
            pre_settlement_price: self.pre_settlement,
            pre_close_price: self.pre_settlement,
            pre_open_interest: self.open_interest,
            open_price: self.open_price,
            highest_price: self.high_price,
            lowest_price: self.low_price,
            volume: self.volume,
            turnover: self.turnover,
            open_interest: self.open_interest,
            close_price: 0.0,
            settlement_price: 0.0,
            upper_limit_price: self.upper_limit(),
            lower_limit_price: self.lower_limit(),
            average_price: self.last_price * f64::from(self.info.volume_multiple),
            bid_prices,
            bid_volumes,
            ask_prices,
            ask_volumes,
        }
    }
}

#[derive(Debug, Clone)]
struct SimPosLot {
    instrument_id: String,
    exchange_id: String,
    direction: CtpDirection,
    open_date: String,
    trade_id: String,
    volume: i32,
    open_price: f64,
    is_today: bool,
}

#[derive(Debug, Clone)]
struct SimWorkingOrder {
    order: OrderInfo,
    frozen_margin: f64,
}

struct SimState {
    connected: bool,
    authenticated: bool,
    trader_logged_in: bool,
    md_logged_in: bool,
    settlement_confirmed: bool,
    password: String,
    front_id: i32,
    session_id: i32,
    next_order_sys_id: u64,
    next_trade_id: u64,
    tick_step: u64,
    rng_state: u64,

    // Account state
    pre_balance: f64,
    close_profit: f64,
    commission: f64,

    instruments: BTreeMap<String, SimInstrument>,
    subscribed: BTreeSet<String>,
    orders: Vec<OrderInfo>,
    working_orders: BTreeMap<String, SimWorkingOrder>,
    trades: Vec<TradeInfo>,
    pos_lots: Vec<SimPosLot>,
}

impl SimState {
    fn new(cfg: &SimConfig) -> Self {
        let mut instruments = BTreeMap::new();
        let specs = [
            ("rb2510", "SHFE", "螺纹钢2510", "rb", 10, 1.0, 0.10, 3450.0),
            ("au2506", "SHFE", "沪金2506", "au", 1000, 0.02, 0.10, 620.0),
            ("cu2506", "SHFE", "沪铜2506", "cu", 5, 10.0, 0.10, 76500.0),
            ("sc2506", "INE", "原油2506", "sc", 1000, 0.1, 0.12, 545.0),
            ("i2509", "DCE", "铁矿石2509", "i", 100, 0.5, 0.12, 785.0),
            ("m2509", "DCE", "豆粕2509", "m", 10, 1.0, 0.08, 2980.0),
            ("MA509", "CZCE", "甲醇509", "MA", 10, 1.0, 0.09, 2510.0),
            (
                "IF2506",
                "CFFEX",
                "沪深300股指2506",
                "IF",
                300,
                0.2,
                0.12,
                3920.0,
            ),
            (
                "IC2506",
                "CFFEX",
                "中证500股指2506",
                "IC",
                200,
                0.2,
                0.12,
                5850.0,
            ),
        ];

        for (id, exch, name, prod, mult, tick, margin, base) in specs {
            instruments.insert(
                id.to_string(),
                SimInstrument {
                    info: InstrumentInfo {
                        instrument_id: id.to_string(),
                        exchange_id: exch.to_string(),
                        instrument_name: name.to_string(),
                        product_id: prod.to_string(),
                        product_class: '1',
                        volume_multiple: mult,
                        price_tick: tick,
                        long_margin_ratio: margin,
                        short_margin_ratio: margin,
                        max_market_order_volume: 100,
                        min_market_order_volume: 1,
                        max_limit_order_volume: 500,
                        min_limit_order_volume: 1,
                        is_trading: true,
                        expire_date: "20261231".to_string(),
                    },
                    last_price: base,
                    pre_settlement: base,
                    open_price: base,
                    high_price: base,
                    low_price: base,
                    volume: 12000,
                    turnover: base * f64::from(mult) * 12000.0,
                    open_interest: 85000.0,
                },
            );
        }

        Self {
            connected: false,
            authenticated: false,
            trader_logged_in: false,
            md_logged_in: false,
            settlement_confirmed: false,
            password: cfg.password.clone(),
            front_id: 1,
            session_id: 10001,
            next_order_sys_id: 1,
            next_trade_id: 1,
            tick_step: 0,
            rng_state: cfg.seed.max(1),
            pre_balance: cfg.initial_balance,
            close_profit: 0.0,
            commission: 0.0,
            instruments,
            subscribed: BTreeSet::new(),
            orders: Vec::new(),
            working_orders: BTreeMap::new(),
            trades: Vec::new(),
            pos_lots: Vec::new(),
        }
    }

    fn next_rand(&mut self) -> u64 {
        // Deterministic LCG (Numerical Recipes constants).
        self.rng_state = self
            .rng_state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.rng_state >> 33
    }

    fn margin_for(&self, instrument_id: &str, price: f64, volume: i32, dir: CtpDirection) -> f64 {
        let Some(inst) = self.instruments.get(instrument_id) else {
            return 0.0;
        };
        let ratio = match dir {
            CtpDirection::Buy => inst.info.long_margin_ratio,
            CtpDirection::Sell => inst.info.short_margin_ratio,
        };
        price * f64::from(inst.info.volume_multiple) * f64::from(volume) * ratio
    }

    fn frozen_margin_total(&self) -> f64 {
        self.working_orders.values().map(|w| w.frozen_margin).sum()
    }

    fn position_profit_total(&self) -> f64 {
        let mut total = 0.0;
        for lot in &self.pos_lots {
            if let Some(inst) = self.instruments.get(&lot.instrument_id) {
                let sign = match lot.direction {
                    CtpDirection::Buy => 1.0,
                    CtpDirection::Sell => -1.0,
                };
                total += (inst.last_price - lot.open_price)
                    * sign
                    * f64::from(inst.info.volume_multiple)
                    * f64::from(lot.volume);
            }
        }
        total
    }

    fn curr_margin_total(&self) -> f64 {
        let mut total = 0.0;
        for lot in &self.pos_lots {
            if let Some(inst) = self.instruments.get(&lot.instrument_id) {
                total += self.margin_for(
                    &lot.instrument_id,
                    inst.last_price,
                    lot.volume,
                    lot.direction,
                );
            }
        }
        total
    }

    fn account_snapshot(&self, cfg: &SimConfig) -> TradingAccountInfo {
        let curr_margin = self.curr_margin_total();
        let frozen_margin = self.frozen_margin_total();
        let position_profit = self.position_profit_total();
        let balance = self.pre_balance + self.close_profit + position_profit - self.commission;
        let available = (balance - curr_margin - frozen_margin).max(0.0);

        TradingAccountInfo {
            broker_id: cfg.broker_id.clone(),
            account_id: cfg.user_id.clone(),
            trading_day: cfg.trading_day.clone(),
            currency_id: "CNY".to_string(),
            pre_balance: self.pre_balance,
            deposit: 0.0,
            withdraw: 0.0,
            frozen_margin,
            frozen_cash: 0.0,
            frozen_commission: 0.0,
            curr_margin,
            commission: self.commission,
            close_profit: self.close_profit,
            position_profit,
            balance,
            available,
            withdraw_quota: available,
            exchange_margin: curr_margin * 0.85,
        }
    }

    fn frozen_close_volume(
        &self,
        instrument_id: &str,
        pos_direction: CtpDirection,
        only_today: Option<bool>,
    ) -> i32 {
        let close_order_dir = opposite_dir(pos_direction);
        self.working_orders
            .values()
            .filter(|w| {
                w.order.instrument_id == instrument_id
                    && w.order.direction == close_order_dir
                    && matches!(
                        (only_today, w.order.offset_flag),
                        (Some(true), CtpOffsetFlag::CloseToday)
                            | (
                                Some(false),
                                CtpOffsetFlag::CloseYesterday | CtpOffsetFlag::Close
                            )
                            | (
                                None,
                                CtpOffsetFlag::Close
                                    | CtpOffsetFlag::CloseToday
                                    | CtpOffsetFlag::CloseYesterday
                            )
                    )
            })
            .map(|w| w.order.volume_total)
            .sum()
    }

    fn available_close_volume(
        &self,
        instrument_id: &str,
        exchange_id: &str,
        close_order_dir: CtpDirection,
        offset: CtpOffsetFlag,
    ) -> i32 {
        let pos_dir = opposite_dir(close_order_dir);
        let is_shfe_ine = matches!(exchange_id, "SHFE" | "INE");

        let only_today = match offset {
            CtpOffsetFlag::CloseToday => Some(true),
            CtpOffsetFlag::CloseYesterday => Some(false),
            CtpOffsetFlag::Close if is_shfe_ine => Some(false), // SHFE/INE generic Close targets yesterday
            _ => None,
        };

        let held: i32 = self
            .pos_lots
            .iter()
            .filter(|lot| {
                lot.instrument_id == instrument_id
                    && lot.direction == pos_dir
                    && only_today.is_none_or(|t| lot.is_today == t)
            })
            .map(|lot| lot.volume)
            .sum();

        let frozen = self.frozen_close_volume(instrument_id, pos_dir, only_today);
        (held - frozen).max(0)
    }

    fn build_position_summaries(
        &self,
        cfg: &SimConfig,
        filter: &QueryFilter,
    ) -> Vec<InvestorPositionInfo> {
        let mut grouped: BTreeMap<(String, String, CtpDirection), (i32, i32, f64)> =
            BTreeMap::new();

        for lot in &self.pos_lots {
            if let Some(inst) = &filter.instrument_id
                && !inst.is_empty()
                && inst != &lot.instrument_id
            {
                continue;
            }
            if let Some(exch) = &filter.exchange_id
                && !exch.is_empty()
                && exch != &lot.exchange_id
            {
                continue;
            }
            let entry = grouped
                .entry((
                    lot.instrument_id.clone(),
                    lot.exchange_id.clone(),
                    lot.direction,
                ))
                .or_insert((0, 0, 0.0));
            if lot.is_today {
                entry.0 += lot.volume;
            } else {
                entry.1 += lot.volume;
            }
            let mult = self
                .instruments
                .get(&lot.instrument_id)
                .map_or(1, |i| i.info.volume_multiple);
            entry.2 += lot.open_price * f64::from(lot.volume) * f64::from(mult);
        }

        let mut out = Vec::with_capacity(grouped.len());
        for ((inst_id, exch_id, dir), (today_vol, yd_vol, open_cost)) in grouped {
            let total_vol = today_vol + yd_vol;
            if total_vol <= 0 {
                continue;
            }
            let inst = self.instruments.get(&inst_id);
            let last_price = inst.map_or(0.0, |i| i.last_price);
            let pre_settle = inst.map_or(0.0, |i| i.pre_settlement);
            let mult = inst.map_or(1, |i| i.info.volume_multiple);
            let sign = match dir {
                CtpDirection::Buy => 1.0,
                CtpDirection::Sell => -1.0,
            };
            let pos_profit =
                (last_price * f64::from(total_vol) * f64::from(mult) - open_cost) * sign;
            let use_margin = self.margin_for(&inst_id, last_price, total_vol, dir);
            let frozen = self.frozen_close_volume(&inst_id, dir, None);
            let (long_frozen, short_frozen) = match dir {
                CtpDirection::Buy => (0, frozen),
                CtpDirection::Sell => (frozen, 0),
            };

            out.push(InvestorPositionInfo {
                instrument_id: inst_id,
                exchange_id: exch_id,
                broker_id: cfg.broker_id.clone(),
                investor_id: cfg.user_id.clone(),
                posi_direction: match dir {
                    CtpDirection::Buy => CtpPosiDirection::Long,
                    CtpDirection::Sell => CtpPosiDirection::Short,
                },
                hedge_flag: CtpHedgeFlag::Speculation,
                position_date: if today_vol > 0 {
                    CtpPositionDate::Today
                } else {
                    CtpPositionDate::History
                },
                yd_position: yd_vol,
                position: total_vol,
                today_position: today_vol,
                long_frozen,
                short_frozen,
                open_volume: today_vol,
                close_volume: 0,
                position_cost: open_cost,
                open_cost,
                use_margin,
                frozen_margin: 0.0,
                frozen_commission: 0.0,
                commission: 0.0,
                close_profit: 0.0,
                position_profit: pos_profit,
                pre_settlement_price: pre_settle,
                settlement_price: last_price,
                trading_day: cfg.trading_day.clone(),
            });
        }
        out
    }

    fn execute_fill(
        &mut self,
        cfg: &SimConfig,
        order: &mut OrderInfo,
        fill_price: f64,
    ) -> TradeInfo {
        let vol = order.volume_total;
        order.volume_traded += vol;
        order.volume_total = 0;
        order.order_status = CtpOrderStatus::AllTraded;
        order.status_msg = "全部成交".to_string();

        let trade_id = format!("SIMT{:08}", self.next_trade_id);
        self.next_trade_id += 1;

        let mult = self
            .instruments
            .get(&order.instrument_id)
            .map_or(1, |i| i.info.volume_multiple);
        self.commission += cfg.commission_per_lot * f64::from(vol);

        if order.offset_flag == CtpOffsetFlag::Open {
            self.pos_lots.push(SimPosLot {
                instrument_id: order.instrument_id.clone(),
                exchange_id: order.exchange_id.clone(),
                direction: order.direction,
                open_date: cfg.trading_day.clone(),
                trade_id: trade_id.clone(),
                volume: vol,
                open_price: fill_price,
                is_today: true,
            });
        } else {
            let pos_dir = opposite_dir(order.direction);
            let is_shfe_ine = matches!(order.exchange_id.as_str(), "SHFE" | "INE");
            let only_today = match order.offset_flag {
                CtpOffsetFlag::CloseToday => Some(true),
                CtpOffsetFlag::CloseYesterday => Some(false),
                CtpOffsetFlag::Close if is_shfe_ine => Some(false),
                _ => None,
            };

            let mut remaining = vol;
            for lot in &mut self.pos_lots {
                if remaining == 0 {
                    break;
                }
                if lot.instrument_id != order.instrument_id || lot.direction != pos_dir {
                    continue;
                }
                if let Some(t) = only_today
                    && lot.is_today != t
                {
                    continue;
                }
                let take = remaining.min(lot.volume);
                let sign = match pos_dir {
                    CtpDirection::Buy => 1.0,
                    CtpDirection::Sell => -1.0,
                };
                self.close_profit +=
                    (fill_price - lot.open_price) * sign * f64::from(mult) * f64::from(take);
                lot.volume -= take;
                remaining -= take;
            }
            self.pos_lots.retain(|l| l.volume > 0);
        }

        let trade = TradeInfo {
            broker_id: cfg.broker_id.clone(),
            investor_id: cfg.user_id.clone(),
            instrument_id: order.instrument_id.clone(),
            exchange_id: order.exchange_id.clone(),
            order_ref: order.order_ref.clone(),
            order_sys_id: order.order_sys_id.clone(),
            trade_id,
            direction: order.direction,
            offset_flag: order.offset_flag,
            hedge_flag: order.hedge_flag,
            price: fill_price,
            volume: vol,
            trading_day: cfg.trading_day.clone(),
            trade_date: cfg.trading_day.clone(),
            trade_time: "09:30:01".to_string(),
        };
        self.trades.push(trade.clone());

        if let Some(existing) = self
            .orders
            .iter_mut()
            .find(|o| o.order_sys_id == order.order_sys_id)
        {
            *existing = order.clone();
        } else {
            self.orders.push(order.clone());
        }

        trade
    }
}

/// Deterministic in-process CTP simulator implementing `CtpGateway`.
///
/// Supports the full trading lifecycle offline across macOS, Linux, and Windows:
/// connect -> authenticate -> login -> settlement query/confirm -> instrument sync ->
/// live simulated ticks -> order insert/cancel/fill -> position & account updates.
pub struct SimCtpGateway {
    config: SimConfig,
    state: Mutex<SimState>,
    event_tx: Sender<CtpEvent>,
    event_rx: Receiver<CtpEvent>,
    request_id: AtomicI32,
    rate_limiter: QueryRateLimiter,
}

impl SimCtpGateway {
    pub fn new(config: SimConfig) -> Self {
        let cap = config.event_channel_capacity.max(64);
        let (event_tx, event_rx) = crossbeam_channel::bounded(cap);
        let rate = if config.enforce_rate_limit {
            config.query_rate_per_sec
        } else {
            0.0
        };
        let state = SimState::new(&config);
        Self {
            config,
            state: Mutex::new(state),
            event_tx,
            event_rx,
            request_id: AtomicI32::new(1),
            rate_limiter: QueryRateLimiter::new(rate, 1.0),
        }
    }

    fn next_request_id(&self) -> i32 {
        self.request_id.fetch_add(1, Ordering::Relaxed)
    }

    fn emit(&self, event: CtpEvent) {
        if let Err(TrySendError::Full(_)) = self.event_tx.try_send(event) {
            tracing::warn!("SimCtpGateway event channel full; dropping event");
        }
    }

    /// Deterministically advance all subscribed instruments by one market-data step,
    /// emitting `RtnDepthMarketData` and matching any crossed resting limit orders.
    pub fn step_ticks(&self) -> Result<usize, BridgeError> {
        let mut events = Vec::new();
        {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            st.tick_step += 1;
            let step = st.tick_step;
            let subscribed: Vec<String> = st.subscribed.iter().cloned().collect();

            for inst_id in &subscribed {
                let r = st.next_rand();
                let delta_ticks: i32 = match r % 5 {
                    0 => -2,
                    1 => -1,
                    2 => 0,
                    3 => 1,
                    _ => 2,
                };
                if let Some(inst) = st.instruments.get_mut(inst_id) {
                    let tick = inst.info.price_tick;
                    let next = round_to_tick(
                        (inst.last_price + f64::from(delta_ticks) * tick)
                            .clamp(inst.lower_limit(), inst.upper_limit()),
                        tick,
                    );
                    inst.last_price = next;
                    inst.high_price = inst.high_price.max(next);
                    inst.low_price = inst.low_price.min(next);
                    let dvol = 10 + (r % 50) as i32;
                    inst.volume += dvol;
                    inst.turnover += next * f64::from(inst.info.volume_multiple) * f64::from(dvol);
                    events.push(CtpEvent::RtnDepthMarketData(
                        inst.to_depth_tick(&self.config.trading_day, step),
                    ));
                }
            }

            // Match resting working orders against updated prices.
            let matched_keys: Vec<(String, f64)> = st
                .working_orders
                .iter()
                .filter_map(|(key, w)| {
                    let inst = st.instruments.get(&w.order.instrument_id)?;
                    let crossed = match w.order.direction {
                        CtpDirection::Buy => inst.last_price <= w.order.limit_price,
                        CtpDirection::Sell => inst.last_price >= w.order.limit_price,
                    };
                    if crossed {
                        Some((key.clone(), w.order.limit_price))
                    } else {
                        None
                    }
                })
                .collect();

            for (key, fill_price) in matched_keys {
                if let Some(mut working) = st.working_orders.remove(&key) {
                    let trade = st.execute_fill(&self.config, &mut working.order, fill_price);
                    events.push(CtpEvent::RtnOrder(working.order));
                    events.push(CtpEvent::RtnTrade(trade));
                }
            }
        }

        let count = events.len();
        for ev in events {
            self.emit(ev);
        }
        Ok(count)
    }

    /// Deterministically set an instrument's market price, emit a tick, and match crossed orders.
    pub fn set_market_price(&self, instrument_id: &str, price: f64) -> Result<(), BridgeError> {
        let mut events = Vec::new();
        {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            st.tick_step += 1;
            let step = st.tick_step;
            let inst = st.instruments.get_mut(instrument_id).ok_or_else(|| {
                BridgeError::InvalidInput(format!("unknown instrument {instrument_id}"))
            })?;
            let rounded = round_to_tick(price, inst.info.price_tick);
            inst.last_price = rounded;
            inst.high_price = inst.high_price.max(rounded);
            inst.low_price = inst.low_price.min(rounded);
            events.push(CtpEvent::RtnDepthMarketData(
                inst.to_depth_tick(&self.config.trading_day, step),
            ));

            let matched_keys: Vec<(String, f64)> = st
                .working_orders
                .iter()
                .filter_map(|(key, w)| {
                    if w.order.instrument_id != instrument_id {
                        return None;
                    }
                    let crossed = match w.order.direction {
                        CtpDirection::Buy => rounded <= w.order.limit_price,
                        CtpDirection::Sell => rounded >= w.order.limit_price,
                    };
                    if crossed {
                        Some((key.clone(), w.order.limit_price))
                    } else {
                        None
                    }
                })
                .collect();

            for (key, fill_price) in matched_keys {
                if let Some(mut working) = st.working_orders.remove(&key) {
                    let trade = st.execute_fill(&self.config, &mut working.order, fill_price);
                    events.push(CtpEvent::RtnOrder(working.order));
                    events.push(CtpEvent::RtnTrade(trade));
                }
            }
        }

        for ev in events {
            self.emit(ev);
        }
        Ok(())
    }

    /// Seed a yesterday position lot (useful for testing SHFE/INE `CloseYesterday` vs `CloseToday`).
    pub fn seed_yesterday_position(
        &self,
        instrument_id: &str,
        direction: CtpDirection,
        volume: i32,
        open_price: f64,
    ) -> Result<(), BridgeError> {
        let mut st = self.state.lock().expect("sim state mutex poisoned");
        let exchange_id = st
            .instruments
            .get(instrument_id)
            .map(|i| i.info.exchange_id.clone())
            .ok_or_else(|| {
                BridgeError::InvalidInput(format!("unknown instrument {instrument_id}"))
            })?;
        let trade_id = format!("SIMYD{:06}", st.next_trade_id);
        st.next_trade_id += 1;
        st.pos_lots.push(SimPosLot {
            instrument_id: instrument_id.to_string(),
            exchange_id,
            direction,
            open_date: "20261217".to_string(),
            trade_id,
            volume,
            open_price,
            is_today: false,
        });
        Ok(())
    }
}

impl CtpGateway for SimCtpGateway {
    fn connect(&self) -> Result<(), BridgeError> {
        {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if st.connected {
                return Err(BridgeError::AlreadyConnected);
            }
            st.connected = true;
        }
        self.emit(CtpEvent::TraderFrontConnected);
        self.emit(CtpEvent::MdFrontConnected);
        Ok(())
    }

    fn disconnect(&self) -> Result<(), BridgeError> {
        {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Ok(());
            }
            st.connected = false;
            st.authenticated = false;
            st.trader_logged_in = false;
            st.md_logged_in = false;
        }
        self.emit(CtpEvent::TraderFrontDisconnected { reason: 0 });
        self.emit(CtpEvent::MdFrontDisconnected { reason: 0 });
        Ok(())
    }

    fn authenticate(&self, req: &AuthenticateRequest) -> Result<i32, BridgeError> {
        {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            st.authenticated = true;
        }
        let req_id = self.next_request_id();
        self.emit(CtpEvent::RspAuthenticate {
            broker_id: req.broker_id.clone(),
            user_id: req.user_id.clone(),
            app_id: req.app_id.clone(),
            request_id: req_id,
            error: None,
        });
        Ok(req_id)
    }

    fn login_trader(&self, req: &LoginRequest) -> Result<i32, BridgeError> {
        let req_id = self.next_request_id();
        let (front_id, session_id, err) = {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            if !st.password.is_empty() && req.password != st.password {
                (
                    0,
                    0,
                    Some(CtpErrorInfo {
                        error_id: 3,
                        error_msg: "CTP:不合法的登录".to_string(),
                    }),
                )
            } else {
                st.trader_logged_in = true;
                (st.front_id, st.session_id, None)
            }
        };

        let data = if err.is_none() {
            Some(LoginInfo {
                trading_day: self.config.trading_day.clone(),
                login_time: "09:00:00".to_string(),
                broker_id: req.broker_id.clone(),
                user_id: req.user_id.clone(),
                system_name: "RapierSim".to_string(),
                front_id,
                session_id,
                max_order_ref: "0".to_string(),
                shfe_time: "09:00:00".to_string(),
                dce_time: "09:00:00".to_string(),
                czce_time: "09:00:00".to_string(),
                ffex_time: "09:00:00".to_string(),
                ine_time: "09:00:00".to_string(),
                gfex_time: "09:00:00".to_string(),
            })
        } else {
            None
        };

        self.emit(CtpEvent::RspTraderLogin {
            data,
            request_id: req_id,
            error: err,
        });
        Ok(req_id)
    }

    fn login_md(&self, req: &LoginRequest) -> Result<i32, BridgeError> {
        let req_id = self.next_request_id();
        {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            st.md_logged_in = true;
        }
        self.emit(CtpEvent::RspMdLogin {
            data: Some(LoginInfo {
                trading_day: self.config.trading_day.clone(),
                login_time: "09:00:00".to_string(),
                broker_id: req.broker_id.clone(),
                user_id: req.user_id.clone(),
                system_name: "RapierSimMD".to_string(),
                front_id: 1,
                session_id: 20001,
                max_order_ref: "0".to_string(),
                shfe_time: "09:00:00".to_string(),
                dce_time: "09:00:00".to_string(),
                czce_time: "09:00:00".to_string(),
                ffex_time: "09:00:00".to_string(),
                ine_time: "09:00:00".to_string(),
                gfex_time: "09:00:00".to_string(),
            }),
            request_id: req_id,
            error: None,
        });
        Ok(req_id)
    }

    fn update_password(&self, req: &PasswordUpdateRequest) -> Result<i32, BridgeError> {
        let req_id = self.next_request_id();
        let err = {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            if req.old_password != st.password {
                Some(CtpErrorInfo {
                    error_id: 4,
                    error_msg: "CTP:原口令不匹配".to_string(),
                })
            } else {
                st.password = req.new_password.clone();
                None
            }
        };
        self.emit(CtpEvent::RspPasswordUpdate {
            broker_id: req.broker_id.clone(),
            user_id: req.user_id.clone(),
            request_id: req_id,
            error: err,
        });
        Ok(req_id)
    }

    fn query_settlement_info(&self, trading_day: Option<&str>) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let st = self.state.lock().expect("sim state mutex poisoned");
        if !st.connected {
            return Err(BridgeError::NotConnected);
        }
        let req_id = self.next_request_id();
        let day = trading_day
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.config.trading_day)
            .to_string();
        let content = format!(
            "交易结算单(模拟)\n交易日: {day}\n客户号: {}\n期初结存: {:.2}\n",
            self.config.user_id, st.pre_balance
        );
        drop(st);

        self.emit(CtpEvent::RspQrySettlementInfo {
            trading_day: day,
            settlement_id: 1,
            sequence_no: 1,
            content,
            request_id: req_id,
            is_last: true,
            error: None,
        });
        Ok(req_id)
    }

    fn confirm_settlement_info(&self) -> Result<i32, BridgeError> {
        let req_id = self.next_request_id();
        {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            st.settlement_confirmed = true;
        }
        self.emit(CtpEvent::RspSettlementInfoConfirm {
            broker_id: self.config.broker_id.clone(),
            investor_id: self.config.user_id.clone(),
            confirm_date: self.config.trading_day.clone(),
            confirm_time: "09:00:05".to_string(),
            request_id: req_id,
            error: None,
        });
        Ok(req_id)
    }

    fn query_instruments(&self, filter: &QueryFilter) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let req_id = self.next_request_id();
        let items: Vec<InstrumentInfo> = {
            let st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            st.instruments
                .values()
                .filter(|i| {
                    filter
                        .instrument_id
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .is_none_or(|id| i.info.instrument_id == id)
                        && filter
                            .exchange_id
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .is_none_or(|exch| i.info.exchange_id == exch)
                })
                .map(|i| i.info.clone())
                .collect()
        };

        if items.is_empty() {
            self.emit(CtpEvent::RspQryInstrument {
                data: None,
                request_id: req_id,
                is_last: true,
                error: None,
            });
        } else {
            let last_idx = items.len() - 1;
            for (idx, item) in items.into_iter().enumerate() {
                self.emit(CtpEvent::RspQryInstrument {
                    data: Some(item),
                    request_id: req_id,
                    is_last: idx == last_idx,
                    error: None,
                });
            }
        }
        Ok(req_id)
    }

    fn query_trading_account(&self) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let req_id = self.next_request_id();
        let snap = {
            let st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            st.account_snapshot(&self.config)
        };
        self.emit(CtpEvent::RspQryTradingAccount {
            data: Some(snap),
            request_id: req_id,
            is_last: true,
            error: None,
        });
        Ok(req_id)
    }

    fn query_positions(&self, filter: &QueryFilter) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let req_id = self.next_request_id();
        let items = {
            let st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            st.build_position_summaries(&self.config, filter)
        };
        if items.is_empty() {
            self.emit(CtpEvent::RspQryInvestorPosition {
                data: None,
                request_id: req_id,
                is_last: true,
                error: None,
            });
        } else {
            let last_idx = items.len() - 1;
            for (idx, item) in items.into_iter().enumerate() {
                self.emit(CtpEvent::RspQryInvestorPosition {
                    data: Some(item),
                    request_id: req_id,
                    is_last: idx == last_idx,
                    error: None,
                });
            }
        }
        Ok(req_id)
    }

    fn query_position_details(&self, filter: &QueryFilter) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let req_id = self.next_request_id();
        let items: Vec<InvestorPositionDetailInfo> = {
            let st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            st.pos_lots
                .iter()
                .filter(|lot| {
                    filter
                        .instrument_id
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .is_none_or(|id| lot.instrument_id == id)
                        && filter
                            .exchange_id
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .is_none_or(|exch| lot.exchange_id == exch)
                })
                .map(|lot| {
                    let inst = st.instruments.get(&lot.instrument_id);
                    let last = inst.map_or(lot.open_price, |i| i.last_price);
                    let pre_settle = inst.map_or(lot.open_price, |i| i.pre_settlement);
                    let mult = inst.map_or(1, |i| i.info.volume_multiple);
                    let sign = match lot.direction {
                        CtpDirection::Buy => 1.0,
                        CtpDirection::Sell => -1.0,
                    };
                    let pnl_by_trade =
                        (last - lot.open_price) * sign * f64::from(mult) * f64::from(lot.volume);
                    let margin = st.margin_for(&lot.instrument_id, last, lot.volume, lot.direction);
                    InvestorPositionDetailInfo {
                        instrument_id: lot.instrument_id.clone(),
                        exchange_id: lot.exchange_id.clone(),
                        broker_id: self.config.broker_id.clone(),
                        investor_id: self.config.user_id.clone(),
                        hedge_flag: CtpHedgeFlag::Speculation,
                        direction: lot.direction,
                        open_date: lot.open_date.clone(),
                        trade_id: lot.trade_id.clone(),
                        volume: lot.volume,
                        open_price: lot.open_price,
                        trading_day: self.config.trading_day.clone(),
                        close_profit_by_date: 0.0,
                        close_profit_by_trade: 0.0,
                        position_profit_by_date: pnl_by_trade,
                        position_profit_by_trade: pnl_by_trade,
                        margin,
                        exch_margin: margin * 0.85,
                        last_settlement_price: pre_settle,
                        settlement_price: last,
                        close_volume: 0,
                        close_amount: 0.0,
                    }
                })
                .collect()
        };

        if items.is_empty() {
            self.emit(CtpEvent::RspQryInvestorPositionDetail {
                data: None,
                request_id: req_id,
                is_last: true,
                error: None,
            });
        } else {
            let last_idx = items.len() - 1;
            for (idx, item) in items.into_iter().enumerate() {
                self.emit(CtpEvent::RspQryInvestorPositionDetail {
                    data: Some(item),
                    request_id: req_id,
                    is_last: idx == last_idx,
                    error: None,
                });
            }
        }
        Ok(req_id)
    }

    fn query_orders(&self, filter: &QueryFilter) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let req_id = self.next_request_id();
        let items: Vec<OrderInfo> = {
            let st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            st.orders
                .iter()
                .filter(|o| {
                    filter
                        .instrument_id
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .is_none_or(|id| o.instrument_id == id)
                        && filter
                            .exchange_id
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .is_none_or(|exch| o.exchange_id == exch)
                })
                .cloned()
                .collect()
        };

        if items.is_empty() {
            self.emit(CtpEvent::RspQryOrder {
                data: None,
                request_id: req_id,
                is_last: true,
                error: None,
            });
        } else {
            let last_idx = items.len() - 1;
            for (idx, item) in items.into_iter().enumerate() {
                self.emit(CtpEvent::RspQryOrder {
                    data: Some(item),
                    request_id: req_id,
                    is_last: idx == last_idx,
                    error: None,
                });
            }
        }
        Ok(req_id)
    }

    fn query_trades(&self, filter: &QueryFilter) -> Result<i32, BridgeError> {
        self.rate_limiter.try_acquire()?;
        let req_id = self.next_request_id();
        let items: Vec<TradeInfo> = {
            let st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            st.trades
                .iter()
                .filter(|t| {
                    filter
                        .instrument_id
                        .as_deref()
                        .filter(|s| !s.is_empty())
                        .is_none_or(|id| t.instrument_id == id)
                        && filter
                            .exchange_id
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .is_none_or(|exch| t.exchange_id == exch)
                })
                .cloned()
                .collect()
        };

        if items.is_empty() {
            self.emit(CtpEvent::RspQryTrade {
                data: None,
                request_id: req_id,
                is_last: true,
                error: None,
            });
        } else {
            let last_idx = items.len() - 1;
            for (idx, item) in items.into_iter().enumerate() {
                self.emit(CtpEvent::RspQryTrade {
                    data: Some(item),
                    request_id: req_id,
                    is_last: idx == last_idx,
                    error: None,
                });
            }
        }
        Ok(req_id)
    }

    fn insert_order(&self, req: &OrderInsertRequest) -> Result<i32, BridgeError> {
        if req.volume <= 0 {
            return Err(BridgeError::InvalidInput(
                "order volume must be positive".to_string(),
            ));
        }

        let req_id = self.next_request_id();
        let mut events = Vec::new();

        {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            if !st.settlement_confirmed {
                return Err(BridgeError::SettlementNotConfirmed);
            }
            let Some(inst) = st.instruments.get(&req.instrument_id).cloned() else {
                events.push(CtpEvent::RspOrderInsert {
                    instrument_id: req.instrument_id.clone(),
                    exchange_id: req.exchange_id.clone(),
                    order_ref: req.order_ref.clone(),
                    request_id: req_id,
                    error: Some(CtpErrorInfo {
                        error_id: 24,
                        error_msg: "CTP:找不到合约".to_string(),
                    }),
                });
                drop(st);
                for ev in events {
                    self.emit(ev);
                }
                return Ok(req_id);
            };

            let exchange_id = if req.exchange_id.is_empty() {
                inst.info.exchange_id.clone()
            } else {
                req.exchange_id.clone()
            };

            // Validate margin for Open or available position for Close/CloseToday/CloseYesterday.
            if req.offset_flag == CtpOffsetFlag::Open {
                let ref_price = if req.order_price_type == CtpOrderPriceType::AnyPrice {
                    inst.last_price
                } else {
                    req.limit_price
                };
                let needed_margin =
                    st.margin_for(&req.instrument_id, ref_price, req.volume, req.direction);
                let avail = st.account_snapshot(&self.config).available;
                if needed_margin > avail {
                    events.push(CtpEvent::RspOrderInsert {
                        instrument_id: req.instrument_id.clone(),
                        exchange_id,
                        order_ref: req.order_ref.clone(),
                        request_id: req_id,
                        error: Some(CtpErrorInfo {
                            error_id: 31,
                            error_msg: "CTP:资金不足".to_string(),
                        }),
                    });
                    drop(st);
                    for ev in events {
                        self.emit(ev);
                    }
                    return Ok(req_id);
                }
            } else {
                let avail_vol = st.available_close_volume(
                    &req.instrument_id,
                    &exchange_id,
                    req.direction,
                    req.offset_flag,
                );
                if req.volume > avail_vol {
                    let msg = match req.offset_flag {
                        CtpOffsetFlag::CloseToday => "CTP:平今仓位不足",
                        CtpOffsetFlag::CloseYesterday => "CTP:平昨仓位不足",
                        _ => "CTP:平仓量超过持仓量",
                    };
                    events.push(CtpEvent::RspOrderInsert {
                        instrument_id: req.instrument_id.clone(),
                        exchange_id,
                        order_ref: req.order_ref.clone(),
                        request_id: req_id,
                        error: Some(CtpErrorInfo {
                            error_id: 30,
                            error_msg: msg.to_string(),
                        }),
                    });
                    drop(st);
                    for ev in events {
                        self.emit(ev);
                    }
                    return Ok(req_id);
                }
            }

            let sys_id = format!("SIMO{:08}", st.next_order_sys_id);
            st.next_order_sys_id += 1;

            let mut order = OrderInfo {
                broker_id: self.config.broker_id.clone(),
                investor_id: self.config.user_id.clone(),
                instrument_id: req.instrument_id.clone(),
                exchange_id,
                order_ref: req.order_ref.clone(),
                order_sys_id: sys_id.clone(),
                order_local_id: sys_id.clone(),
                order_price_type: req.order_price_type,
                direction: req.direction,
                offset_flag: req.offset_flag,
                hedge_flag: req.hedge_flag,
                limit_price: if req.order_price_type == CtpOrderPriceType::AnyPrice {
                    inst.last_price
                } else {
                    round_to_tick(req.limit_price, inst.info.price_tick)
                },
                volume_total_original: req.volume,
                volume_traded: 0,
                volume_total: req.volume,
                order_status: CtpOrderStatus::NoTradeQueueing,
                front_id: st.front_id,
                session_id: st.session_id,
                request_id: req_id,
                trading_day: self.config.trading_day.clone(),
                insert_date: self.config.trading_day.clone(),
                insert_time: "09:30:00".to_string(),
                update_time: "09:30:00".to_string(),
                cancel_time: String::new(),
                status_msg: "未成交".to_string(),
            };

            let marketable = match req.order_price_type {
                CtpOrderPriceType::AnyPrice => true,
                CtpOrderPriceType::LimitPrice => match req.direction {
                    CtpDirection::Buy => order.limit_price >= inst.last_price,
                    CtpDirection::Sell => order.limit_price <= inst.last_price,
                },
            };

            if marketable {
                let fill_price = inst.last_price;
                let trade = st.execute_fill(&self.config, &mut order, fill_price);
                events.push(CtpEvent::RtnOrder(order));
                events.push(CtpEvent::RtnTrade(trade));
            } else {
                let frozen_margin = if req.offset_flag == CtpOffsetFlag::Open {
                    st.margin_for(
                        &req.instrument_id,
                        order.limit_price,
                        req.volume,
                        req.direction,
                    )
                } else {
                    0.0
                };
                st.orders.push(order.clone());
                st.working_orders.insert(
                    sys_id,
                    SimWorkingOrder {
                        order: order.clone(),
                        frozen_margin,
                    },
                );
                events.push(CtpEvent::RtnOrder(order));
            }
        }

        for ev in events {
            self.emit(ev);
        }
        Ok(req_id)
    }

    fn cancel_order(&self, req: &OrderActionRequest) -> Result<i32, BridgeError> {
        let req_id = self.next_request_id();
        let event = {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            let key = st
                .working_orders
                .iter()
                .find(|(sys_id, w)| {
                    (!req.order_sys_id.is_empty() && *sys_id == &req.order_sys_id)
                        || (!req.order_ref.is_empty()
                            && w.order.order_ref == req.order_ref
                            && w.order.front_id == req.front_id
                            && w.order.session_id == req.session_id)
                })
                .map(|(k, _)| k.clone());

            if let Some(k) = key {
                let mut w = st.working_orders.remove(&k).unwrap();
                w.order.order_status = CtpOrderStatus::Canceled;
                w.order.cancel_time = "09:30:05".to_string();
                w.order.status_msg = "已撤单".to_string();
                if let Some(o) = st.orders.iter_mut().find(|o| o.order_sys_id == k) {
                    *o = w.order.clone();
                }
                CtpEvent::RtnOrder(w.order)
            } else {
                CtpEvent::RspOrderAction {
                    instrument_id: req.instrument_id.clone(),
                    exchange_id: req.exchange_id.clone(),
                    order_ref: req.order_ref.clone(),
                    order_sys_id: req.order_sys_id.clone(),
                    request_id: req_id,
                    error: Some(CtpErrorInfo {
                        error_id: 26,
                        error_msg: "CTP:报单已全成交或已撤销，不能再撤".to_string(),
                    }),
                }
            }
        };
        self.emit(event);
        Ok(req_id)
    }

    fn subscribe_market_data(&self, instruments: &[String]) -> Result<(), BridgeError> {
        if instruments.is_empty() {
            return Ok(());
        }
        let req_id = self.next_request_id();
        let mut events = Vec::new();
        {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            let last_idx = instruments.len() - 1;
            let step = st.tick_step;
            for (idx, inst_id) in instruments.iter().enumerate() {
                if let Some(inst) = st.instruments.get(inst_id).cloned() {
                    st.subscribed.insert(inst_id.clone());
                    events.push(CtpEvent::RspSubMarketData {
                        instrument_id: inst_id.clone(),
                        request_id: req_id,
                        is_last: idx == last_idx,
                        error: None,
                    });
                    events.push(CtpEvent::RtnDepthMarketData(
                        inst.to_depth_tick(&self.config.trading_day, step),
                    ));
                } else {
                    events.push(CtpEvent::RspSubMarketData {
                        instrument_id: inst_id.clone(),
                        request_id: req_id,
                        is_last: idx == last_idx,
                        error: Some(CtpErrorInfo {
                            error_id: 24,
                            error_msg: "CTP:找不到合约".to_string(),
                        }),
                    });
                }
            }
        }
        for ev in events {
            self.emit(ev);
        }
        Ok(())
    }

    fn unsubscribe_market_data(&self, instruments: &[String]) -> Result<(), BridgeError> {
        if instruments.is_empty() {
            return Ok(());
        }
        let req_id = self.next_request_id();
        let mut events = Vec::new();
        {
            let mut st = self.state.lock().expect("sim state mutex poisoned");
            if !st.connected {
                return Err(BridgeError::NotConnected);
            }
            let last_idx = instruments.len() - 1;
            for (idx, inst_id) in instruments.iter().enumerate() {
                st.subscribed.remove(inst_id);
                events.push(CtpEvent::RspUnSubMarketData {
                    instrument_id: inst_id.clone(),
                    request_id: req_id,
                    is_last: idx == last_idx,
                    error: None,
                });
            }
        }
        for ev in events {
            self.emit(ev);
        }
        Ok(())
    }

    fn events(&self) -> &Receiver<CtpEvent> {
        &self.event_rx
    }
}

fn opposite_dir(dir: CtpDirection) -> CtpDirection {
    match dir {
        CtpDirection::Buy => CtpDirection::Sell,
        CtpDirection::Sell => CtpDirection::Buy,
    }
}

fn round_to_tick(price: f64, tick: f64) -> f64 {
    if tick <= 0.0 || !price.is_finite() {
        return price;
    }
    (price / tick).round() * tick
}
