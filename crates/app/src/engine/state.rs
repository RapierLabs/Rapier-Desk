use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::Utc;
use rapier_core::{ASIA_SHANGHAI, Direction, OffsetFlag, PriceTicks, round_to_tick};

use crate::engine::brokers::BrokerConfig;
use crate::engine::types::{
    AccountState, AutoClosePriority, EngineNotice, InstrumentInfo, NoticeLevel, OffsetMode,
    OrderInsertRequest, OrderRecord, PositionDetailRow, PositionSummaryRow, PricingMode, QuoteRow,
    SessionPhase, TickFlash, TradeRecord, UiSnapshot,
};

/// Returns the current wall-clock time formatted in `Asia/Shanghai` (`+08:00`).
pub fn shanghai_time_str() -> String {
    Utc::now()
        .with_timezone(&ASIA_SHANGHAI)
        .format("%H:%M:%S")
        .to_string()
}

/// Returns the current trading date in `Asia/Shanghai` (`YYYYMMDD`).
pub fn shanghai_trading_day() -> String {
    let now = Utc::now().with_timezone(&ASIA_SHANGHAI);
    now.format("%Y%m%d").to_string()
}

/// Compute an order price in integer ticks based on pricing mode, direction, quote, and slippage.
pub fn compute_order_price_ticks(
    req_mode: PricingMode,
    direction: Direction,
    explicit_limit: Option<f64>,
    slippage_ticks: i32,
    quote: &QuoteRow,
) -> PriceTicks {
    let tick = quote.price_tick.max(1e-6);
    let base_price = match req_mode {
        PricingMode::Counterparty => match direction {
            Direction::Buy => quote.ask1(),
            Direction::Sell => quote.bid1(),
        },
        PricingMode::Queue => match direction {
            Direction::Buy => quote.bid1(),
            Direction::Sell => quote.ask1(),
        },
        PricingMode::Market => match direction {
            // Exchange-safe market simulation using upper/lower limit prices.
            Direction::Buy => quote.upper_limit_price,
            Direction::Sell => quote.lower_limit_price,
        },
        PricingMode::Limit => explicit_limit.unwrap_or(quote.last_price),
    };

    let signed_slippage = match direction {
        Direction::Buy => slippage_ticks as i64,
        Direction::Sell => -(slippage_ticks as i64),
    };

    let mut ticks = PriceTicks::from_price(base_price, tick).0;
    if req_mode != PricingMode::Market {
        ticks += signed_slippage;
    }

    let min_ticks = PriceTicks::from_price(quote.lower_limit_price, tick).0;
    let max_ticks = PriceTicks::from_price(quote.upper_limit_price, tick).0;
    PriceTicks(ticks.clamp(min_ticks, max_ticks))
}

/// Resolve an `OffsetMode` into one or more concrete `(OffsetFlag, volume)` legs.
/// Handles SHFE/INE `CloseToday` vs `CloseYesterday` splitting cleanly.
pub fn resolve_offset_legs(
    mode: OffsetMode,
    priority: AutoClosePriority,
    instrument: &InstrumentInfo,
    direction: Direction,
    volume: i32,
    opposite_pos: Option<&PositionSummaryRow>,
) -> Vec<(OffsetFlag, i32)> {
    if volume <= 0 {
        return Vec::new();
    }

    match mode {
        OffsetMode::Open => vec![(OffsetFlag::Open, volume)],
        OffsetMode::Close => {
            if instrument.exchange.requires_today_yesterday_offset() {
                // On SHFE/INE, generic Close maps to CloseYesterday by exchange rule.
                vec![(OffsetFlag::CloseYesterday, volume)]
            } else {
                vec![(OffsetFlag::Close, volume)]
            }
        }
        OffsetMode::CloseToday => {
            if instrument.exchange.requires_today_yesterday_offset() {
                vec![(OffsetFlag::CloseToday, volume)]
            } else {
                vec![(OffsetFlag::Close, volume)]
            }
        }
        OffsetMode::CloseYesterday => {
            if instrument.exchange.requires_today_yesterday_offset() {
                vec![(OffsetFlag::CloseYesterday, volume)]
            } else {
                vec![(OffsetFlag::Close, volume)]
            }
        }
        OffsetMode::Auto => {
            let Some(pos) = opposite_pos else {
                return vec![(OffsetFlag::Open, volume)];
            };
            let avail = pos.available_volume();
            if avail <= 0 {
                return vec![(OffsetFlag::Open, volume)];
            }

            let mut remaining = volume;
            let mut legs = Vec::new();

            if instrument.exchange.requires_today_yesterday_offset() {
                // Distribute available closeable volume between Today and Yesterday respecting priority.
                let avail_yd = pos.yesterday_volume.min(avail);
                let avail_td = pos.today_volume.min(avail.saturating_sub(avail_yd).max(0));
                let avail_td_first = pos.today_volume.min(avail);
                let avail_yd_after_td = pos
                    .yesterday_volume
                    .min(avail.saturating_sub(avail_td_first).max(0));

                let order = match priority {
                    AutoClosePriority::CloseYesterdayFirst => [
                        (OffsetFlag::CloseYesterday, avail_yd),
                        (OffsetFlag::CloseToday, avail_td),
                    ],
                    AutoClosePriority::CloseTodayFirst => [
                        (OffsetFlag::CloseToday, avail_td_first),
                        (OffsetFlag::CloseYesterday, avail_yd_after_td),
                    ],
                };

                for (flag, cap) in order {
                    if remaining <= 0 {
                        break;
                    }
                    let take = remaining.min(cap);
                    if take > 0 {
                        legs.push((flag, take));
                        remaining -= take;
                    }
                }
            } else {
                let take = remaining.min(avail);
                if take > 0 {
                    legs.push((OffsetFlag::Close, take));
                    remaining -= take;
                }
            }

            if remaining > 0 {
                let _ = direction;
                legs.push((OffsetFlag::Open, remaining));
            }
            legs
        }
    }
}

/// Authoritative local state maintained exclusively on the Engine Thread.
pub struct EngineState {
    pub seq: u64,
    pub phase: SessionPhase,
    pub account: AccountState,
    pub initial_balance: f64,
    pub brokers: Vec<BrokerConfig>,
    pub instruments: BTreeMap<String, InstrumentInfo>,
    pub quote_index: HashMap<String, usize>,
    pub quotes: Vec<QuoteRow>,
    pub orders: Vec<OrderRecord>,
    pub trades: Vec<TradeRecord>,
    pub position_details: Vec<PositionDetailRow>,
    pub pending_client_tokens: HashSet<u64>,
    pub next_order_ref: u64,
    pub next_trade_id: u64,
    pub next_detail_id: u64,
    pub next_notice_id: u64,
    pub last_notice: Option<EngineNotice>,
    pub tick_count: u64,
    pub dirty: bool,
}

impl EngineState {
    pub fn new() -> Self {
        Self {
            seq: 0,
            phase: SessionPhase::Disconnected,
            account: AccountState::default(),
            initial_balance: 1_000_000.0,
            brokers: vec![BrokerConfig::builtin_simulation()],
            instruments: BTreeMap::new(),
            quote_index: HashMap::new(),
            quotes: Vec::new(),
            orders: Vec::new(),
            trades: Vec::new(),
            position_details: Vec::new(),
            pending_client_tokens: HashSet::new(),
            next_order_ref: 100001,
            next_trade_id: 500001,
            next_detail_id: 1,
            next_notice_id: 1,
            last_notice: None,
            tick_count: 0,
            dirty: true,
        }
    }

    pub fn push_notice(&mut self, level: NoticeLevel, message: impl Into<String>) {
        let msg = message.into();
        let id = self.next_notice_id;
        self.next_notice_id += 1;
        self.last_notice = Some(EngineNotice {
            id,
            level,
            time: shanghai_time_str(),
            message: msg,
        });
        self.dirty = true;
    }

    pub fn allocate_order_ref(&mut self) -> String {
        let id = self.next_order_ref;
        self.next_order_ref += 1;
        format!("{id:08}")
    }

    pub fn allocate_trade_id(&mut self) -> String {
        let id = self.next_trade_id;
        self.next_trade_id += 1;
        format!("T{id:07}")
    }

    pub fn allocate_detail_id(&mut self) -> u64 {
        let id = self.next_detail_id;
        self.next_detail_id += 1;
        id
    }

    pub fn upsert_quote(&mut self, row: QuoteRow) {
        if let Some(&idx) = self.quote_index.get(&row.instrument_id) {
            let prev_last = self.quotes[idx].last_price;
            let mut updated = row;
            updated.flash = if updated.last_price > prev_last + 1e-9 {
                TickFlash::Up
            } else if updated.last_price < prev_last - 1e-9 {
                TickFlash::Down
            } else {
                TickFlash::None
            };
            self.quotes[idx] = updated;
        } else {
            let idx = self.quotes.len();
            self.quote_index.insert(row.instrument_id.clone(), idx);
            self.quotes.push(row);
        }
        self.tick_count += 1;
        self.dirty = true;
    }

    pub fn quote(&self, instrument_id: &str) -> Option<&QuoteRow> {
        self.quote_index
            .get(instrument_id)
            .and_then(|&idx| self.quotes.get(idx))
    }

    /// Recompute position summaries, floating PnL, margin, frozen margin, and dynamic equity.
    pub fn recompute_account_and_positions(&mut self) -> Vec<PositionSummaryRow> {
        let mut frozen_map: HashMap<(String, Direction), i32> = HashMap::new();
        let mut frozen_margin = 0.0;
        let mut frozen_commission = 0.0;

        for ord in &self.orders {
            if !ord.status.is_active() {
                continue;
            }
            let rem = ord.volume_remaining();
            if rem <= 0 {
                continue;
            }
            if let Some(inst) = self.instruments.get(&ord.instrument_id) {
                match ord.offset {
                    OffsetFlag::Open => {
                        let ratio = match ord.direction {
                            Direction::Buy => inst.long_margin_ratio,
                            Direction::Sell => inst.short_margin_ratio,
                        };
                        frozen_margin +=
                            ord.limit_price * (inst.volume_multiple as f64) * (rem as f64) * ratio;
                        frozen_commission += inst.commission_per_lot * (rem as f64);
                    }
                    OffsetFlag::Close | OffsetFlag::CloseToday | OffsetFlag::CloseYesterday => {
                        let opp_dir = match ord.direction {
                            Direction::Buy => Direction::Sell,
                            Direction::Sell => Direction::Buy,
                        };
                        *frozen_map.entry((ord.instrument_id.clone(), opp_dir)).or_insert(0) += rem;
                    }
                }
            }
        }

        // Update floating PnL on each position detail lot.
        let mut total_pos_profit = 0.0;
        let mut total_margin = 0.0;

        #[derive(Default)]
        struct Agg {
            total: i32,
            today: i32,
            yesterday: i32,
            cost_sum: f64,
            pnl: f64,
            margin: f64,
            last_price: f64,
        }

        let mut agg_map: BTreeMap<(String, u8), Agg> = BTreeMap::new();

        for detail in &mut self.position_details {
            let last_price = self
                .quote_index
                .get(&detail.instrument_id)
                .and_then(|&idx| self.quotes.get(idx))
                .map(|q| q.last_price)
                .unwrap_or(detail.open_price);
            detail.last_price = last_price;

            if let Some(inst) = self.instruments.get(&detail.instrument_id) {
                let mult = inst.volume_multiple as f64;
                let dir_sign = match detail.direction {
                    Direction::Buy => 1.0,
                    Direction::Sell => -1.0,
                };
                let pnl = (last_price - detail.open_price) * dir_sign * mult * (detail.volume as f64);
                detail.position_profit = pnl;
                total_pos_profit += pnl;

                let ratio = match detail.direction {
                    Direction::Buy => inst.long_margin_ratio,
                    Direction::Sell => inst.short_margin_ratio,
                };
                let lot_margin = detail.open_price * mult * (detail.volume as f64) * ratio;
                total_margin += lot_margin;

                let dir_key = match detail.direction {
                    Direction::Buy => 0,
                    Direction::Sell => 1,
                };
                let entry = agg_map
                    .entry((detail.instrument_id.clone(), dir_key))
                    .or_default();
                entry.total += detail.volume;
                if detail.is_today {
                    entry.today += detail.volume;
                } else {
                    entry.yesterday += detail.volume;
                }
                entry.cost_sum += detail.open_price * (detail.volume as f64);
                entry.pnl += pnl;
                entry.margin += lot_margin;
                entry.last_price = last_price;
            }
        }

        let mut summaries = Vec::with_capacity(agg_map.len());
        for ((inst_id, dir_key), agg) in agg_map {
            if agg.total <= 0 {
                continue;
            }
            let direction = if dir_key == 0 {
                Direction::Buy
            } else {
                Direction::Sell
            };
            let exchange = self
                .instruments
                .get(&inst_id)
                .map(|i| i.exchange.clone())
                .unwrap_or(rapier_core::Exchange::SHFE);
            let frozen = frozen_map
                .get(&(inst_id.clone(), direction))
                .copied()
                .unwrap_or(0)
                .min(agg.total);

            summaries.push(PositionSummaryRow {
                instrument_id: inst_id,
                exchange,
                direction,
                total_volume: agg.total,
                today_volume: agg.today,
                yesterday_volume: agg.yesterday,
                frozen_volume: frozen,
                avg_open_price: agg.cost_sum / (agg.total as f64),
                last_price: agg.last_price,
                position_profit: agg.pnl,
                margin: agg.margin,
            });
        }

        self.account.position_profit = total_pos_profit;
        self.account.curr_margin = total_margin;
        self.account.frozen_margin = frozen_margin;
        self.account.frozen_commission = frozen_commission;
        self.account.dynamic_equity = self.initial_balance + self.account.close_profit
            - self.account.commission_paid
            + self.account.position_profit;
        self.account.available = (self.account.dynamic_equity
            - self.account.curr_margin
            - self.account.frozen_margin
            - self.account.frozen_commission)
            .max(0.0);

        summaries
    }

    pub fn validate_order_request(&self, req: &OrderInsertRequest) -> Result<(), String> {
        if !self.phase.is_ready() {
            return Err("Order entry disabled until settlement is confirmed".to_owned());
        }
        if req.volume <= 0 {
            return Err("Order volume must be at least 1 lot".to_owned());
        }
        if req.max_order_volume > 0 && req.volume > req.max_order_volume {
            return Err(format!(
                "Order volume {} exceeds max-volume guardrail ({})",
                req.volume, req.max_order_volume
            ));
        }
        if !self.instruments.contains_key(&req.instrument_id) {
            return Err(format!("Unknown instrument {}", req.instrument_id));
        }
        if self.quote(&req.instrument_id).is_none() {
            return Err(format!("No market data for {}", req.instrument_id));
        }
        Ok(())
    }

    /// Build a coalesced `UiSnapshot` for the GPUI thread.
    pub fn build_snapshot(&mut self) -> UiSnapshot {
        let position_summaries = self.recompute_account_and_positions();
        self.seq += 1;
        let active_orders: Vec<OrderRecord> = self
            .orders
            .iter()
            .filter(|o| o.status.is_active())
            .cloned()
            .collect();

        let mut all_orders = self.orders.clone();
        all_orders.reverse();

        let mut trades = self.trades.clone();
        trades.reverse();

        self.dirty = false;

        UiSnapshot {
            seq: self.seq,
            phase: self.phase.clone(),
            account: self.account.clone(),
            brokers: self.brokers.clone(),
            quotes: self.quotes.clone(),
            active_orders,
            all_orders,
            trades,
            position_summaries,
            position_details: self.position_details.clone(),
            pending_client_tokens: self.pending_client_tokens.iter().copied().collect(),
            last_notice: self.last_notice.clone(),
            tick_count: self.tick_count,
        }
    }

    /// Apply a filled trade to position details and realized PnL.
    pub fn apply_fill(
        &mut self,
        order_ref: &str,
        instrument_id: &str,
        direction: Direction,
        offset: OffsetFlag,
        fill_price: f64,
        volume: i32,
    ) {
        let Some(inst) = self.instruments.get(instrument_id).cloned() else {
            return;
        };

        let trade_id = self.allocate_trade_id();
        let commission = inst.commission_per_lot * (volume as f64);
        self.account.commission_paid += commission;

        match offset {
            OffsetFlag::Open => {
                let detail_id = self.allocate_detail_id();
                self.position_details.push(PositionDetailRow {
                    detail_id,
                    instrument_id: instrument_id.to_owned(),
                    exchange: inst.exchange.clone(),
                    direction,
                    open_date: self.account.trading_day.clone(),
                    is_today: true,
                    volume,
                    open_price: round_to_tick(fill_price, inst.price_tick),
                    last_price: fill_price,
                    position_profit: 0.0,
                });
            }
            OffsetFlag::Close | OffsetFlag::CloseToday | OffsetFlag::CloseYesterday => {
                let opp_dir = match direction {
                    Direction::Buy => Direction::Sell,
                    Direction::Sell => Direction::Buy,
                };
                let mut rem = volume;
                let dir_sign = match opp_dir {
                    Direction::Buy => 1.0,
                    Direction::Sell => -1.0,
                };
                let mult = inst.volume_multiple as f64;

                for detail in &mut self.position_details {
                    if rem <= 0 {
                        break;
                    }
                    if detail.instrument_id != instrument_id || detail.direction != opp_dir {
                        continue;
                    }
                    if offset == OffsetFlag::CloseToday && !detail.is_today {
                        continue;
                    }
                    if offset == OffsetFlag::CloseYesterday && detail.is_today {
                        continue;
                    }
                    let take = rem.min(detail.volume);
                    if take > 0 {
                        detail.volume -= take;
                        rem -= take;
                        let realized =
                            (fill_price - detail.open_price) * dir_sign * mult * (take as f64);
                        self.account.close_profit += realized;
                    }
                }
                self.position_details.retain(|d| d.volume > 0);
            }
        }

        self.trades.push(TradeRecord {
            trade_id: trade_id.clone(),
            order_ref: order_ref.to_owned(),
            instrument_id: instrument_id.to_owned(),
            exchange: inst.exchange,
            direction,
            offset,
            price: fill_price,
            volume,
            trade_time: shanghai_time_str(),
            commission,
        });

        tracing::info!(
            trade_id = %trade_id,
            order_ref = %order_ref,
            instrument_id = %instrument_id,
            ?direction,
            ?offset,
            fill_price,
            volume,
            commission,
            "Trade executed"
        );
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use rapier_core::Exchange;

    use super::*;

    fn sample_shfe_inst() -> InstrumentInfo {
        InstrumentInfo {
            instrument_id: "rb2505".to_owned(),
            exchange: Exchange::SHFE,
            product_id: "rb".to_owned(),
            name: "Rebar 2505".to_owned(),
            volume_multiple: 10,
            price_tick: 1.0,
            long_margin_ratio: 0.10,
            short_margin_ratio: 0.10,
            commission_per_lot: 4.0,
            pre_settlement_price: 3500.0,
            upper_limit_price: 3780.0,
            lower_limit_price: 3220.0,
        }
    }

    #[test]
    fn shfe_auto_offset_splits_yesterday_today_and_open() {
        let inst = sample_shfe_inst();
        let pos = PositionSummaryRow {
            instrument_id: "rb2505".to_owned(),
            exchange: Exchange::SHFE,
            direction: Direction::Buy,
            total_volume: 5,
            today_volume: 2,
            yesterday_volume: 3,
            frozen_volume: 0,
            avg_open_price: 3500.0,
            last_price: 3510.0,
            position_profit: 500.0,
            margin: 17500.0,
        };

        let legs_yd_first = resolve_offset_legs(
            OffsetMode::Auto,
            AutoClosePriority::CloseYesterdayFirst,
            &inst,
            Direction::Sell,
            7,
            Some(&pos),
        );
        assert_eq!(
            legs_yd_first,
            vec![
                (OffsetFlag::CloseYesterday, 3),
                (OffsetFlag::CloseToday, 2),
                (OffsetFlag::Open, 2),
            ]
        );

        let legs_td_first = resolve_offset_legs(
            OffsetMode::Auto,
            AutoClosePriority::CloseTodayFirst,
            &inst,
            Direction::Sell,
            4,
            Some(&pos),
        );
        assert_eq!(
            legs_td_first,
            vec![
                (OffsetFlag::CloseToday, 2),
                (OffsetFlag::CloseYesterday, 2),
            ]
        );
    }

    #[test]
    fn computes_counterparty_price_with_slippage_and_clamps_to_limits() {
        let quote = QuoteRow {
            instrument_id: "rb2505".to_owned(),
            name: "Rebar".to_owned(),
            exchange: Exchange::SHFE,
            price_tick: 1.0,
            volume_multiple: 10,
            last_price: 3500.0,
            pre_settlement_price: 3490.0,
            change: 10.0,
            change_pct: 0.28,
            bid_prices: [3499.0, 3498.0, 3497.0, 3496.0, 3495.0],
            bid_volumes: [10, 20, 30, 40, 50],
            ask_prices: [3501.0, 3502.0, 3503.0, 3504.0, 3505.0],
            ask_volumes: [12, 22, 32, 42, 52],
            volume: 10000,
            open_interest: 50000,
            upper_limit_price: 3505.0,
            lower_limit_price: 3490.0,
            update_time: "09:30:01".to_owned(),
            flash: TickFlash::None,
        };

        let buy_ticks = compute_order_price_ticks(
            PricingMode::Counterparty,
            Direction::Buy,
            None,
            2,
            &quote,
        );
        assert_eq!(buy_ticks, PriceTicks(3503));

        // Slippage beyond upper limit clamps to upper limit.
        let clamped_ticks = compute_order_price_ticks(
            PricingMode::Counterparty,
            Direction::Buy,
            None,
            20,
            &quote,
        );
        assert_eq!(clamped_ticks, PriceTicks(3505));
    }
}
