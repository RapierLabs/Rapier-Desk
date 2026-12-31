use std::collections::{BTreeMap, HashMap};

use rapier_core::{
    AccountSnapshot, BrokerConfig, DepthLevel, Direction, Exchange, Instrument, IntradaySeries,
    OffsetFlag, Order, OrderRefGenerator, OrderStatus, PendingOrderGuard, PositionDetail,
    PositionSummary, PriceTicks, Tick, Trade, format_shanghai_clock, is_valid_market_price,
    shanghai_now,
};
use rapier_ctp_bridge::events::{
    DepthMarketData, InstrumentInfo as CtpInstrumentInfo, InvestorPositionDetailInfo,
    InvestorPositionInfo, OrderInfo, TradeInfo, TradingAccountInfo,
};
use rapier_ctp_bridge::types::{
    CtpDirection, CtpOffsetFlag, CtpOrderStatus, CtpPosiDirection, CtpPositionDate,
};

use crate::engine::brokers::builtin_simulation_broker;
use crate::engine::types::{
    AccountUiState, EngineNotice, LoadedCredentialsResult, NoticeLevel, QuoteRow, SessionPhase,
    TickFlash, UiSnapshot,
};

/// Current `Asia/Shanghai` (`+08:00`) wall-clock string (`HH:MM:SS`).
pub fn shanghai_clock_str() -> String {
    format_shanghai_clock(shanghai_now())
}

/// Current `Asia/Shanghai` trading date (`YYYYMMDD`).
pub fn shanghai_trading_day_str() -> String {
    shanghai_now().format("%Y%m%d").to_string()
}

pub fn dir_to_ctp(dir: Direction) -> CtpDirection {
    match dir {
        Direction::Buy => CtpDirection::Buy,
        Direction::Sell => CtpDirection::Sell,
    }
}

pub fn dir_from_ctp(dir: CtpDirection) -> Direction {
    match dir {
        CtpDirection::Buy => Direction::Buy,
        CtpDirection::Sell => Direction::Sell,
    }
}

pub fn offset_to_ctp(offset: OffsetFlag) -> CtpOffsetFlag {
    match offset {
        OffsetFlag::Open => CtpOffsetFlag::Open,
        OffsetFlag::Close => CtpOffsetFlag::Close,
        OffsetFlag::CloseToday => CtpOffsetFlag::CloseToday,
        OffsetFlag::CloseYesterday => CtpOffsetFlag::CloseYesterday,
    }
}

pub fn offset_from_ctp(offset: CtpOffsetFlag) -> OffsetFlag {
    match offset {
        CtpOffsetFlag::Open => OffsetFlag::Open,
        CtpOffsetFlag::Close | CtpOffsetFlag::ForceClose => OffsetFlag::Close,
        CtpOffsetFlag::CloseToday => OffsetFlag::CloseToday,
        CtpOffsetFlag::CloseYesterday => OffsetFlag::CloseYesterday,
    }
}

pub fn order_status_from_ctp(status: CtpOrderStatus) -> OrderStatus {
    match status {
        CtpOrderStatus::AllTraded => OrderStatus::AllTraded,
        CtpOrderStatus::PartTradedQueueing => OrderStatus::PartTradedQueueing,
        CtpOrderStatus::PartTradedNotQueueing => OrderStatus::PartTradedNotQueueing,
        CtpOrderStatus::NoTradeQueueing => OrderStatus::Accepted,
        CtpOrderStatus::NoTradeNotQueueing => OrderStatus::Canceled,
        CtpOrderStatus::Canceled => OrderStatus::Canceled,
        CtpOrderStatus::Unknown => OrderStatus::Unknown,
    }
}

/// Unique key for an order across multiple CTP sessions on the same trading day.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum OrderKey {
    SessionRef {
        front_id: i32,
        session_id: i32,
        order_ref: String,
    },
    ExchangeSysId {
        exchange: String,
        order_sys_id: String,
    },
}

/// Build the canonical [`OrderKey`] for a CTP order, avoiding collisions when different
/// sessions reuse the same `order_ref` (e.g. `"1"`).
pub fn make_order_key(
    front_id: i32,
    session_id: i32,
    order_ref: &str,
    exchange: &str,
    order_sys_id: Option<&str>,
) -> OrderKey {
    let trimmed_ref = order_ref.trim();
    if front_id != 0 || session_id != 0 || !trimmed_ref.is_empty() {
        OrderKey::SessionRef {
            front_id,
            session_id,
            order_ref: trimmed_ref.to_owned(),
        }
    } else if let Some(sys_id) = order_sys_id.map(str::trim).filter(|s| !s.is_empty()) {
        OrderKey::ExchangeSysId {
            exchange: exchange.to_owned(),
            order_sys_id: sys_id.to_owned(),
        }
    } else {
        OrderKey::SessionRef {
            front_id,
            session_id,
            order_ref: String::new(),
        }
    }
}

/// Session-aware chronological sort key for Chinese futures trading days:
/// evening night session (`>= 18:00:00`) -> post-midnight (`< 06:00:00`) -> day session (`06:00:00..18:00:00`).
pub fn session_time_sort_key(time_hms: &str) -> (u8, &str) {
    let t = time_hms.trim();
    if t.is_empty() {
        (0, "")
    } else if t >= "18:00:00" {
        (1, t)
    } else if t < "06:00:00" {
        (2, t)
    } else {
        (3, t)
    }
}

fn id_sort_key(id: &str) -> (u8, u64, &str) {
    let trimmed = id.trim();
    if let Ok(num) = trimmed.parse::<u64>() {
        (1, num, "")
    } else {
        (0, 0, trimmed)
    }
}

/// Authoritative local state maintained exclusively on the Engine Thread.
pub struct EngineState {
    pub seq: u64,
    pub phase: SessionPhase,
    pub account: AccountUiState,
    pub account_baseline: AccountSnapshot,
    pub position_baseline_prices: HashMap<String, f64>,
    pub position_baseline_profits: HashMap<(String, u8), f64>,
    pub front_id: i32,
    pub session_id: i32,
    pub brokers: Vec<BrokerConfig>,
    pub instruments: BTreeMap<String, Instrument>,
    pub quote_index: HashMap<String, usize>,
    pub quotes: Vec<QuoteRow>,
    pub intraday_series: HashMap<String, IntradaySeries>,
    pub active_chart_instrument: Option<String>,
    pub orders: BTreeMap<OrderKey, Order>,
    pub trades: BTreeMap<(String, String, u8), Trade>,
    pub position_summaries: BTreeMap<(String, u8), PositionSummary>,
    pub position_details: Vec<PositionDetail>,
    pub order_ref_gen: OrderRefGenerator,
    pub pending_guard: PendingOrderGuard,
    pub last_processed_client_token: u64,
    pub settlement_buf: String,
    pub settlement_day: String,
    pub next_notice_id: u64,
    pub last_notice: Option<EngineNotice>,
    pub credentials_seq: u64,
    pub loaded_credentials: Option<LoadedCredentialsResult>,
    pub tick_count: u64,
    pub dirty: bool,
}

impl EngineState {
    pub fn new() -> Self {
        Self {
            seq: 0,
            phase: SessionPhase::Disconnected,
            account: AccountUiState::default(),
            account_baseline: AccountSnapshot::default(),
            position_baseline_prices: HashMap::new(),
            position_baseline_profits: HashMap::new(),
            front_id: 0,
            session_id: 0,
            brokers: vec![builtin_simulation_broker()],
            instruments: BTreeMap::new(),
            quote_index: HashMap::new(),
            quotes: Vec::new(),
            intraday_series: HashMap::new(),
            active_chart_instrument: None,
            orders: BTreeMap::new(),
            trades: BTreeMap::new(),
            position_summaries: BTreeMap::new(),
            position_details: Vec::new(),
            order_ref_gen: OrderRefGenerator::new(100000),
            pending_guard: PendingOrderGuard::new(),
            last_processed_client_token: 0,
            settlement_buf: String::new(),
            settlement_day: String::new(),
            next_notice_id: 1,
            last_notice: None,
            credentials_seq: 0,
            loaded_credentials: None,
            tick_count: 0,
            dirty: true,
        }
    }

    pub fn reset_session_data(&mut self) {
        self.instruments.clear();
        self.quote_index.clear();
        self.quotes.clear();
        self.intraday_series.clear();
        self.active_chart_instrument = None;
        self.orders.clear();
        self.trades.clear();
        self.position_summaries.clear();
        self.position_details.clear();
        self.account_baseline = AccountSnapshot::default();
        self.position_baseline_prices.clear();
        self.position_baseline_profits.clear();
        self.pending_guard.clear();
        self.settlement_buf.clear();
        self.settlement_day.clear();
        self.tick_count = 0;
        self.dirty = true;
    }

    pub fn push_notice(&mut self, level: NoticeLevel, message: impl Into<String>) {
        let msg = message.into();
        let id = self.next_notice_id;
        self.next_notice_id += 1;
        self.last_notice = Some(EngineNotice {
            id,
            level,
            time: shanghai_clock_str(),
            message: msg,
        });
        self.dirty = true;
    }

    pub fn quote(&self, instrument_id: &str) -> Option<&QuoteRow> {
        self.quote_index
            .get(instrument_id)
            .and_then(|&idx| self.quotes.get(idx))
    }

    pub fn position_summary(
        &self,
        instrument_id: &str,
        dir: Direction,
    ) -> Option<&PositionSummary> {
        let dir_key = if dir == Direction::Buy { 0 } else { 1 };
        self.position_summaries
            .get(&(instrument_id.to_owned(), dir_key))
    }

    pub fn ingest_instrument(&mut self, info: CtpInstrumentInfo) {
        let inst = Instrument {
            instrument_id: info.instrument_id.clone(),
            exchange: Exchange::from_code(&info.exchange_id),
            product_id: info.product_id,
            name: info.instrument_name,
            volume_multiple: info.volume_multiple.max(1),
            price_tick: if info.price_tick > 0.0 {
                info.price_tick
            } else {
                1.0
            },
            long_margin_ratio_by_money: info.long_margin_ratio,
            long_margin_ratio_by_volume: 0.0,
            short_margin_ratio_by_money: info.short_margin_ratio,
            short_margin_ratio_by_volume: 0.0,
            open_ratio_by_money: 0.0,
            open_ratio_by_volume: 0.0,
            close_ratio_by_money: 0.0,
            close_ratio_by_volume: 0.0,
            close_today_ratio_by_money: 0.0,
            close_today_ratio_by_volume: 0.0,
            upper_limit_price: None,
            lower_limit_price: None,
            max_market_order_volume: info.max_market_order_volume,
            max_limit_order_volume: info.max_limit_order_volume,
            is_trading: info.is_trading,
        };
        self.instruments.insert(info.instrument_id, inst);
        self.dirty = true;
    }

    pub fn ingest_depth_market_data(&mut self, md: DepthMarketData) {
        let mut bids = [DepthLevel::default(); 5];
        let mut asks = [DepthLevel::default(); 5];
        for i in 0..5 {
            bids[i] = DepthLevel::new(md.bid_prices[i], md.bid_volumes[i]);
            asks[i] = DepthLevel::new(md.ask_prices[i], md.ask_volumes[i]);
        }

        let tick = Tick {
            instrument_id: md.instrument_id.clone(),
            trading_day: md.trading_day,
            action_day: md.action_day,
            update_time: md.update_time,
            update_millisec: md.update_millisec,
            last_price: md.last_price,
            pre_settlement_price: md.pre_settlement_price,
            pre_close_price: md.pre_close_price,
            open_price: md.open_price,
            highest_price: md.highest_price,
            lowest_price: md.lowest_price,
            bid_price1: md.bid_prices[0],
            bid_volume1: md.bid_volumes[0],
            ask_price1: md.ask_prices[0],
            ask_volume1: md.ask_volumes[0],
            bids,
            asks,
            volume: md.volume,
            turnover: md.turnover,
            open_interest: md.open_interest,
            upper_limit_price: md.upper_limit_price,
            lower_limit_price: md.lower_limit_price,
        };

        let change = tick.change();
        let change_pct = tick.change_pct();

        let (name, exchange, price_tick, volume_multiple) =
            if let Some(inst) = self.instruments.get(&md.instrument_id) {
                (
                    inst.name.clone(),
                    inst.exchange.clone(),
                    inst.price_tick,
                    inst.volume_multiple,
                )
            } else {
                (
                    md.instrument_id.clone(),
                    Exchange::from_code(&md.exchange_id),
                    1.0,
                    1,
                )
            };

        let series_id = tick.instrument_id.clone();
        let needs_reseed = self.intraday_series.get(&series_id).is_some_and(|s| {
            is_valid_market_price(tick.last_price)
                && s.bars_1m
                    .last()
                    .is_some_and(|b| (b.close - tick.last_price).abs() > price_tick * 30.0)
                && s.last_tick_is_unhydrated()
        });
        if needs_reseed || !self.intraday_series.contains_key(&series_id) {
            let seeded = IntradaySeries::seed_intraday_sample(
                &series_id,
                tick.last_price,
                tick.pre_settlement_price,
                price_tick,
                volume_multiple,
            );
            self.intraday_series.insert(series_id.clone(), seeded);
        }
        if let Some(series_entry) = self.intraday_series.get_mut(&series_id) {
            series_entry.ingest_tick(&tick);
        }

        if let Some(&idx) = self.quote_index.get(&md.instrument_id) {
            let prev_last = self.quotes[idx].tick.last_price;
            let flash =
                if is_valid_market_price(tick.last_price) && is_valid_market_price(prev_last) {
                    if tick.last_price > prev_last + 1e-9 {
                        TickFlash::Up
                    } else if tick.last_price < prev_last - 1e-9 {
                        TickFlash::Down
                    } else {
                        TickFlash::None
                    }
                } else {
                    TickFlash::None
                };
            self.quotes[idx] = QuoteRow {
                instrument_id: md.instrument_id,
                name,
                exchange,
                price_tick,
                volume_multiple,
                tick,
                change,
                change_pct,
                flash,
            };
        } else {
            let idx = self.quotes.len();
            self.quote_index.insert(md.instrument_id.clone(), idx);
            self.quotes.push(QuoteRow {
                instrument_id: md.instrument_id,
                name,
                exchange,
                price_tick,
                volume_multiple,
                tick,
                change,
                change_pct,
                flash: TickFlash::None,
            });
        }

        self.tick_count += 1;
        self.recompute_floating_pnl();
        self.dirty = true;
    }

    pub fn ingest_trading_account(&mut self, acc: TradingAccountInfo) {
        self.account.broker_id = acc.broker_id;
        let static_balance = acc.pre_balance - acc.withdraw + acc.deposit;
        let computed_dynamic =
            static_balance + acc.close_profit + acc.position_profit - acc.commission;
        let dynamic_equity = if acc.balance.is_finite() && acc.balance.abs() > 1e-6 {
            acc.balance
        } else {
            computed_dynamic
        };
        let available = if acc.available.is_finite()
            && (acc.available.abs() > 1e-6 || acc.balance.abs() > 1e-6)
        {
            acc.available
        } else {
            (dynamic_equity - acc.curr_margin - acc.frozen_margin - acc.frozen_commission).max(0.0)
        };

        let baseline = AccountSnapshot {
            account_id: acc.account_id,
            trading_day: acc.trading_day,
            pre_balance: acc.pre_balance,
            dynamic_equity,
            available,
            curr_margin: acc.curr_margin,
            frozen_margin: acc.frozen_margin,
            frozen_commission: acc.frozen_commission,
            commission: acc.commission,
            close_profit: acc.close_profit,
            position_profit: acc.position_profit,
        };
        self.account_baseline = baseline.clone();
        self.account.snapshot = baseline;

        // Re-anchor per-instrument tick prices to the authoritative CTP TradingAccount snapshot
        // so subsequent local floating-PnL deltas never drift or double-count.
        self.position_baseline_prices.clear();
        for q in &self.quotes {
            if is_valid_market_price(q.tick.last_price) {
                self.position_baseline_prices
                    .insert(q.instrument_id.clone(), q.tick.last_price);
            }
        }
        for (key, pos) in &self.position_summaries {
            self.position_baseline_profits
                .insert(key.clone(), pos.position_profit);
        }
        self.dirty = true;
    }

    /// Recompute local tick-driven floating PnL delta on top of the authoritative
    /// CTP `account_baseline`, updating per-position and account metrics in real time.
    pub fn recompute_floating_pnl(&mut self) {
        if self.position_summaries.is_empty() || self.account_baseline.account_id.is_empty() {
            return;
        }
        let mut total_delta = 0.0_f64;

        for (key, pos) in &mut self.position_summaries {
            if pos.total_volume <= 0 {
                continue;
            }
            let Some(&q_idx) = self.quote_index.get(&pos.instrument_id) else {
                continue;
            };
            let latest_price = self.quotes[q_idx].tick.last_price;
            if !is_valid_market_price(latest_price) {
                continue;
            }

            let base_price = *self
                .position_baseline_prices
                .entry(pos.instrument_id.clone())
                .or_insert(latest_price);
            let mult = self
                .instruments
                .get(&pos.instrument_id)
                .map(|i| i.volume_multiple.max(1))
                .unwrap_or(1);

            let delta = AccountSnapshot::compute_position_pnl_delta(
                pos.direction,
                pos.total_volume,
                mult,
                base_price,
                latest_price,
            );
            total_delta += delta;

            let base_profit = *self
                .position_baseline_profits
                .entry(key.clone())
                .or_insert(pos.position_profit);
            pos.position_profit = base_profit + delta;
        }

        self.account.snapshot = self.account_baseline.with_floating_pnl_delta(total_delta);
    }

    pub fn ingest_position(&mut self, pos: InvestorPositionInfo) {
        // In SFIT CTP, `yd_position` is the static start-of-day yesterday position and does NOT
        // drop to 0 after closing yesterday lots intraday; `position` is the authoritative remaining volume.
        if pos.position <= 0 {
            return;
        }
        let direction = match pos.posi_direction {
            CtpPosiDirection::Short => Direction::Sell,
            CtpPosiDirection::Long | CtpPosiDirection::Net => Direction::Buy,
        };
        let dir_key = if direction == Direction::Buy { 0 } else { 1 };
        let key = (pos.instrument_id.clone(), dir_key);

        let mult = self
            .instruments
            .get(&pos.instrument_id)
            .map(|i| i.volume_multiple.max(1))
            .unwrap_or(1);

        let frozen_total = match direction {
            Direction::Buy => pos.short_frozen,
            Direction::Sell => pos.long_frozen,
        };

        let avg_open = if pos.position > 0 {
            pos.open_cost / (f64::from(pos.position) * f64::from(mult))
        } else {
            0.0
        };

        // CTP may return separate rows for Today and History on SHFE/INE; aggregate per (instrument, dir).
        let entry = self
            .position_summaries
            .entry(key.clone())
            .or_insert_with(|| PositionSummary {
                instrument_id: pos.instrument_id.clone(),
                exchange: Exchange::from_code(&pos.exchange_id),
                direction,
                total_volume: 0,
                today_volume: 0,
                yesterday_volume: 0,
                frozen_volume: 0,
                today_frozen: 0,
                yesterday_frozen: 0,
                avg_open_price: 0.0,
                position_profit: 0.0,
                use_margin: 0.0,
            });

        let prev_vol = entry.total_volume;
        let prev_cost = entry.avg_open_price * f64::from(prev_vol);
        let add_vol = pos.position;
        let new_vol = prev_vol + add_vol;

        entry.total_volume = new_vol;
        match pos.position_date {
            CtpPositionDate::Today => {
                let today_add = pos.today_position.clamp(0, pos.position);
                let yd_add = pos.position - today_add;
                entry.today_volume += today_add;
                entry.yesterday_volume += yd_add;
                if yd_add == 0 {
                    entry.today_frozen += frozen_total;
                }
            }
            CtpPositionDate::History => {
                entry.yesterday_volume += pos.position;
                entry.yesterday_frozen += frozen_total;
            }
        }
        entry.frozen_volume += frozen_total;
        if new_vol > 0 {
            entry.avg_open_price = (prev_cost + avg_open * f64::from(add_vol)) / f64::from(new_vol);
        }
        entry.position_profit += pos.position_profit;
        entry.use_margin += pos.use_margin;
        self.position_baseline_profits
            .insert(key, entry.position_profit);
        self.dirty = true;
    }

    pub fn ingest_position_detail(&mut self, d: InvestorPositionDetailInfo) {
        if d.volume <= 0 {
            return;
        }
        let detail = PositionDetail {
            instrument_id: d.instrument_id,
            exchange: Exchange::from_code(&d.exchange_id),
            direction: dir_from_ctp(d.direction),
            open_date: d.open_date,
            trading_day: d.trading_day,
            trade_id: d.trade_id,
            volume: d.volume,
            open_price: d.open_price,
            settlement_price: d.settlement_price,
            position_profit: d.position_profit_by_date,
            margin: d.margin,
        };
        self.position_details.push(detail);
        self.dirty = true;
    }

    pub fn ingest_order(&mut self, o: OrderInfo) {
        let price_tick = self
            .instruments
            .get(&o.instrument_id)
            .map(|i| i.price_tick)
            .unwrap_or(1.0);
        let ticks = PriceTicks::from_price(o.limit_price, price_tick);
        let exchange = Exchange::from_code(&o.exchange_id);
        let trimmed_ref = o.order_ref.trim().to_owned();
        let sys_id = {
            let s = o.order_sys_id.trim();
            if s.is_empty() {
                None
            } else {
                Some(s.to_owned())
            }
        };
        let key = make_order_key(
            o.front_id,
            o.session_id,
            &trimmed_ref,
            exchange.as_code(),
            sys_id.as_deref(),
        );
        if let Some(sid) = sys_id.as_deref() {
            let exch = exchange.as_code();
            self.orders.retain(|k, existing| {
                k == &key
                    || !(existing.exchange.as_code() == exch
                        && existing.order_sys_id.as_deref() == Some(sid))
            });
        }
        let order = Order {
            order_ref: trimmed_ref,
            front_id: o.front_id,
            session_id: o.session_id,
            order_sys_id: sys_id,
            instrument_id: o.instrument_id.clone(),
            exchange,
            direction: dir_from_ctp(o.direction),
            offset: offset_from_ctp(o.offset_flag),
            limit_price_ticks: ticks,
            price_tick,
            volume_total_original: o.volume_total_original,
            volume_traded: o.volume_traded,
            status: order_status_from_ctp(o.order_status),
            status_msg: o.status_msg,
            insert_time: o.insert_time,
            trading_day: o.trading_day,
        };
        self.pending_guard.complete(&o.instrument_id);
        self.orders.insert(key, order);
        self.dirty = true;
    }

    pub fn ingest_trade(&mut self, t: TradeInfo) {
        let price_tick = self
            .instruments
            .get(&t.instrument_id)
            .map(|i| i.price_tick)
            .unwrap_or(1.0);
        let exchange = Exchange::from_code(&t.exchange_id);
        let direction = dir_from_ctp(t.direction);
        let dir_key = if direction == Direction::Buy { 0 } else { 1 };
        let trimmed_trade_id = t.trade_id.trim().to_owned();
        let trimmed_order_ref = t.order_ref.trim().to_owned();
        let key = (
            exchange.as_code().to_owned(),
            trimmed_trade_id.clone(),
            dir_key,
        );
        let trade = Trade {
            trade_id: trimmed_trade_id,
            order_ref: trimmed_order_ref,
            order_sys_id: t.order_sys_id,
            instrument_id: t.instrument_id,
            exchange,
            direction,
            offset: offset_from_ctp(t.offset_flag),
            price_ticks: PriceTicks::from_price(t.price, price_tick),
            price: t.price,
            volume: t.volume,
            trade_date: t.trade_date,
            trade_time: t.trade_time,
            trading_day: t.trading_day,
        };
        self.trades.insert(key, trade);
        self.dirty = true;
    }

    /// Build a coalesced `UiSnapshot` for the GPUI thread.
    pub fn ensure_chart_series(&mut self, instrument_id: &str) {
        self.active_chart_instrument = Some(instrument_id.to_owned());
        if !self.intraday_series.contains_key(instrument_id) {
            let (price_tick, mult) = self
                .instruments
                .get(instrument_id)
                .map(|i| (i.price_tick, i.volume_multiple))
                .unwrap_or((1.0, 10));
            let (anchor, pre_settle) = self
                .quote_index
                .get(instrument_id)
                .and_then(|&idx| self.quotes.get(idx))
                .map(|q| (q.tick.last_price, q.tick.pre_settlement_price))
                .or_else(|| {
                    self.position_summaries
                        .values()
                        .find(|p| p.instrument_id == instrument_id && p.avg_open_price > 0.0)
                        .map(|p| (p.avg_open_price, p.avg_open_price))
                })
                .unwrap_or((3500.0, 3500.0));
            let sample = IntradaySeries::seed_intraday_sample(
                instrument_id,
                anchor,
                pre_settle,
                price_tick,
                mult,
            );
            self.intraday_series
                .insert(instrument_id.to_owned(), sample);
        }
        self.dirty = true;
    }

    pub fn build_snapshot(&mut self) -> UiSnapshot {
        self.seq += 1;

        let mut all_orders: Vec<Order> = self.orders.values().cloned().collect();
        all_orders.sort_by(|a, b| {
            let ka = (
                a.trading_day.as_str(),
                session_time_sort_key(&a.insert_time),
                id_sort_key(a.order_sys_id.as_deref().unwrap_or("")),
                id_sort_key(&a.order_ref),
            );
            let kb = (
                b.trading_day.as_str(),
                session_time_sort_key(&b.insert_time),
                id_sort_key(b.order_sys_id.as_deref().unwrap_or("")),
                id_sort_key(&b.order_ref),
            );
            kb.cmp(&ka)
        });

        let active_orders: Vec<Order> = all_orders
            .iter()
            .filter(|o| o.is_working())
            .cloned()
            .collect();

        let mut trades: Vec<Trade> = self.trades.values().cloned().collect();
        trades.sort_by(|a, b| {
            let ka = (
                a.trading_day.as_str(),
                session_time_sort_key(&a.trade_time),
                id_sort_key(&a.trade_id),
            );
            let kb = (
                b.trading_day.as_str(),
                session_time_sort_key(&b.trade_time),
                id_sort_key(&b.trade_id),
            );
            kb.cmp(&ka)
        });

        let mut position_details = self.position_details.clone();
        position_details.sort_by(|a, b| {
            (
                a.instrument_id.as_str(),
                a.open_date.as_str(),
                id_sort_key(&a.trade_id),
            )
                .cmp(&(
                    b.instrument_id.as_str(),
                    b.open_date.as_str(),
                    id_sort_key(&b.trade_id),
                ))
        });

        let position_summaries: Vec<PositionSummary> = self
            .position_summaries
            .values()
            .filter(|p| p.total_volume > 0)
            .cloned()
            .collect();

        // Update floating PnL dynamically from live ticks if account snapshot is present.
        let mut live_pos_profit = 0.0;
        let mut summaries_with_live_pnl = position_summaries;
        for pos in &mut summaries_with_live_pnl {
            if let (Some(q), Some(inst)) = (
                self.quote(&pos.instrument_id),
                self.instruments.get(&pos.instrument_id),
            ) && is_valid_market_price(q.tick.last_price)
                && pos.avg_open_price > 0.0
            {
                let sign = match pos.direction {
                    Direction::Buy => 1.0,
                    Direction::Sell => -1.0,
                };
                pos.position_profit = (q.tick.last_price - pos.avg_open_price)
                    * sign
                    * f64::from(inst.volume_multiple)
                    * f64::from(pos.total_volume);
            }
            live_pos_profit += pos.position_profit;
        }

        let mut account = self.account.clone();
        if !summaries_with_live_pnl.is_empty() && account.snapshot.pre_balance > 0.0 {
            let delta = live_pos_profit - account.snapshot.position_profit;
            account.snapshot = account.snapshot.with_floating_pnl_delta(delta);
        }

        let pending_instruments: Vec<String> = self
            .instruments
            .keys()
            .filter(|id| self.pending_guard.is_pending(id))
            .cloned()
            .collect();

        let active_chart = self
            .active_chart_instrument
            .as_deref()
            .and_then(|id| self.intraday_series.get(id))
            .or_else(|| {
                self.quotes
                    .first()
                    .and_then(|q| self.intraday_series.get(&q.instrument_id))
            })
            .cloned();

        self.dirty = false;

        UiSnapshot {
            seq: self.seq,
            phase: self.phase.clone(),
            account,
            brokers: self.brokers.clone(),
            instruments: self.instruments.values().cloned().collect(),
            quotes: self.quotes.clone(),
            active_orders,
            all_orders,
            trades,
            position_summaries: summaries_with_live_pnl,
            position_details,
            active_chart,
            last_processed_client_token: self.last_processed_client_token,
            pending_instruments,
            last_notice: self.last_notice.clone(),
            loaded_credentials: self.loaded_credentials.clone(),
            tick_count: self.tick_count,
        }
    }
}
