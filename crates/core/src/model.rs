use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::time::is_today_position;
use crate::types::{
    Direction, Exchange, OffsetFlag, PriceTicks, is_valid_market_price, round_to_tick,
};

/// Contract metadata synced from CTP `ReqQryInstrument` + margin/commission queries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Instrument {
    pub instrument_id: String,
    pub exchange: Exchange,
    pub product_id: String,
    pub name: String,
    pub volume_multiple: i32,
    pub price_tick: f64,
    /// Long margin ratio by notional value (e.g., 0.12 = 12%).
    #[serde(default)]
    pub long_margin_ratio_by_money: f64,
    /// Long margin fixed amount per lot.
    #[serde(default)]
    pub long_margin_ratio_by_volume: f64,
    /// Short margin ratio by notional value.
    #[serde(default)]
    pub short_margin_ratio_by_money: f64,
    /// Short margin fixed amount per lot.
    #[serde(default)]
    pub short_margin_ratio_by_volume: f64,
    /// Commission ratio by notional value on open.
    #[serde(default)]
    pub open_ratio_by_money: f64,
    /// Commission fixed amount per lot on open.
    #[serde(default)]
    pub open_ratio_by_volume: f64,
    /// Commission ratio by notional value on close / close yesterday.
    #[serde(default)]
    pub close_ratio_by_money: f64,
    /// Commission fixed amount per lot on close / close yesterday.
    #[serde(default)]
    pub close_ratio_by_volume: f64,
    /// Commission ratio by notional value on close today.
    #[serde(default)]
    pub close_today_ratio_by_money: f64,
    /// Commission fixed amount per lot on close today.
    #[serde(default)]
    pub close_today_ratio_by_volume: f64,
    /// Optional daily upper limit price (populated from ticks or pre-market info).
    #[serde(default)]
    pub upper_limit_price: Option<f64>,
    /// Optional daily lower limit price (populated from ticks or pre-market info).
    #[serde(default)]
    pub lower_limit_price: Option<f64>,
    /// Exchange max volume per market order (0 if unspecified).
    #[serde(default)]
    pub max_market_order_volume: i32,
    /// Exchange max volume per limit order (0 if unspecified).
    #[serde(default)]
    pub max_limit_order_volume: i32,
    /// Whether this contract is currently tradable.
    #[serde(default = "default_true")]
    pub is_trading: bool,
}

fn default_true() -> bool {
    true
}

impl Instrument {
    /// Convert a floating-point price into exact `PriceTicks` for this instrument.
    pub fn price_to_ticks(&self, price: f64) -> Result<PriceTicks, CoreError> {
        PriceTicks::try_from_price(price, self.price_tick)
    }

    /// Convert `PriceTicks` back into floating-point price for this instrument.
    #[inline]
    pub fn ticks_to_price(&self, ticks: PriceTicks) -> f64 {
        ticks.to_price(self.price_tick)
    }

    /// Round a floating-point price to this instrument's `price_tick`.
    #[inline]
    pub fn round_price(&self, price: f64) -> f64 {
        round_to_tick(price, self.price_tick)
    }

    /// Estimate required initial margin for a given direction, price, and lot volume.
    pub fn estimate_margin(&self, direction: Direction, price: f64, volume: i32) -> f64 {
        if volume <= 0 || !is_valid_market_price(price) || self.volume_multiple <= 0 {
            return 0.0;
        }
        let (by_money, by_volume) = match direction {
            Direction::Buy => (
                self.long_margin_ratio_by_money,
                self.long_margin_ratio_by_volume,
            ),
            Direction::Sell => (
                self.short_margin_ratio_by_money,
                self.short_margin_ratio_by_volume,
            ),
        };
        let notional = price * f64::from(self.volume_multiple) * f64::from(volume);
        notional * by_money + f64::from(volume) * by_volume
    }

    /// Estimate transaction commission for a given offset, price, and lot volume.
    pub fn estimate_commission(&self, offset: OffsetFlag, price: f64, volume: i32) -> f64 {
        if volume <= 0 || !is_valid_market_price(price) || self.volume_multiple <= 0 {
            return 0.0;
        }
        let (by_money, by_volume) = match offset {
            OffsetFlag::Open => (self.open_ratio_by_money, self.open_ratio_by_volume),
            OffsetFlag::CloseToday => (
                self.close_today_ratio_by_money,
                self.close_today_ratio_by_volume,
            ),
            OffsetFlag::Close | OffsetFlag::CloseYesterday => {
                (self.close_ratio_by_money, self.close_ratio_by_volume)
            }
        };
        let notional = price * f64::from(self.volume_multiple) * f64::from(volume);
        notional * by_money + f64::from(volume) * by_volume
    }
}

/// A single level in the 5-level order book depth.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct DepthLevel {
    pub price: f64,
    pub volume: i32,
}

impl DepthLevel {
    #[inline]
    pub fn new(price: f64, volume: i32) -> Self {
        Self { price, volume }
    }

    #[inline]
    pub fn is_valid(&self) -> bool {
        is_valid_market_price(self.price) && self.volume > 0
    }
}

/// Real-time market data snapshot with 5-level bid/ask depth.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tick {
    pub instrument_id: String,
    /// CTP trading day (`YYYYMMDD`), which may differ from calendar `action_day` in night sessions.
    pub trading_day: String,
    /// Calendar date (`YYYYMMDD`) of this tick in `Asia/Shanghai`.
    #[serde(default)]
    pub action_day: String,
    /// Wall-clock time (`HH:MM:SS`) in `Asia/Shanghai`.
    pub update_time: String,
    pub update_millisec: i32,
    pub last_price: f64,
    #[serde(default)]
    pub pre_settlement_price: f64,
    #[serde(default)]
    pub pre_close_price: f64,
    #[serde(default)]
    pub open_price: f64,
    #[serde(default)]
    pub highest_price: f64,
    #[serde(default)]
    pub lowest_price: f64,
    pub bid_price1: f64,
    pub bid_volume1: i32,
    pub ask_price1: f64,
    pub ask_volume1: i32,
    /// 5-level bid depth (`bids[0]` is best bid).
    #[serde(default)]
    pub bids: [DepthLevel; 5],
    /// 5-level ask depth (`asks[0]` is best ask).
    #[serde(default)]
    pub asks: [DepthLevel; 5],
    pub volume: i32,
    #[serde(default)]
    pub turnover: f64,
    pub open_interest: f64,
    pub upper_limit_price: f64,
    pub lower_limit_price: f64,
}

impl Tick {
    /// Reference price for daily change calculation: `pre_settlement_price` if valid,
    /// otherwise `pre_close_price`.
    pub fn reference_price(&self) -> Option<f64> {
        if is_valid_market_price(self.pre_settlement_price) {
            Some(self.pre_settlement_price)
        } else if is_valid_market_price(self.pre_close_price) {
            Some(self.pre_close_price)
        } else {
            None
        }
    }

    /// Price change relative to `pre_settlement_price` (or `pre_close_price` fallback).
    pub fn change(&self) -> f64 {
        if !is_valid_market_price(self.last_price) {
            return 0.0;
        }
        match self.reference_price() {
            Some(ref_price) => self.last_price - ref_price,
            None => 0.0,
        }
    }

    /// Percentage change (`(last - ref) / ref * 100.0`), returning `0.0` when reference is unavailable.
    pub fn change_pct(&self) -> f64 {
        match self.reference_price() {
            Some(ref_price) if ref_price > 0.0 && is_valid_market_price(self.last_price) => {
                ((self.last_price - ref_price) / ref_price) * 100.0
            }
            _ => 0.0,
        }
    }

    /// Best valid bid price (checks `bid_price1`, falling back to `bids[0].price`).
    pub fn best_bid(&self) -> Option<f64> {
        if is_valid_market_price(self.bid_price1) {
            Some(self.bid_price1)
        } else if is_valid_market_price(self.bids[0].price) {
            Some(self.bids[0].price)
        } else {
            None
        }
    }

    /// Best valid ask price (checks `ask_price1`, falling back to `asks[0].price`).
    pub fn best_ask(&self) -> Option<f64> {
        if is_valid_market_price(self.ask_price1) {
            Some(self.ask_price1)
        } else if is_valid_market_price(self.asks[0].price) {
            Some(self.asks[0].price)
        } else {
            None
        }
    }

    /// Synchronize level-1 convenience fields (`bid_price1`, `ask_price1`, etc.) with `bids[0]` / `asks[0]`.
    pub fn sync_top_of_book(&mut self) {
        if !is_valid_market_price(self.bids[0].price) && is_valid_market_price(self.bid_price1) {
            self.bids[0] = DepthLevel::new(self.bid_price1, self.bid_volume1);
        } else if !is_valid_market_price(self.bid_price1)
            && is_valid_market_price(self.bids[0].price)
        {
            self.bid_price1 = self.bids[0].price;
            self.bid_volume1 = self.bids[0].volume;
        }

        if !is_valid_market_price(self.asks[0].price) && is_valid_market_price(self.ask_price1) {
            self.asks[0] = DepthLevel::new(self.ask_price1, self.ask_volume1);
        } else if !is_valid_market_price(self.ask_price1)
            && is_valid_market_price(self.asks[0].price)
        {
            self.ask_price1 = self.asks[0].price;
            self.ask_volume1 = self.asks[0].volume;
        }
    }
}

/// Lifecycle status of an order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OrderStatus {
    /// Local pre-ack state before CTP confirms receipt.
    PendingSubmit,
    /// Accepted and queueing in the exchange order book.
    Accepted,
    /// Partially filled and still queueing for the remainder.
    PartTradedQueueing,
    /// Partially filled and remainder canceled/expired.
    PartTradedNotQueueing,
    /// Completely filled.
    AllTraded,
    /// Canceled without full fill.
    Canceled,
    /// Rejected by CTP front, broker risk control, or exchange.
    Rejected,
    /// Unknown/unmapped exchange status.
    #[default]
    Unknown,
}

impl OrderStatus {
    /// Returns `true` if this order is still active/working and can be canceled or filled.
    #[inline]
    pub fn is_working(self) -> bool {
        matches!(
            self,
            Self::PendingSubmit | Self::Accepted | Self::PartTradedQueueing
        )
    }

    /// Returns `true` if this order has reached a terminal state.
    #[inline]
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::PartTradedNotQueueing | Self::AllTraded | Self::Canceled | Self::Rejected
        )
    }
}

/// Authoritative order record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub order_ref: String,
    #[serde(default)]
    pub front_id: i32,
    #[serde(default)]
    pub session_id: i32,
    pub order_sys_id: Option<String>,
    pub instrument_id: String,
    pub exchange: Exchange,
    pub direction: Direction,
    pub offset: OffsetFlag,
    pub limit_price_ticks: PriceTicks,
    #[serde(default)]
    pub price_tick: f64,
    pub volume_total_original: i32,
    pub volume_traded: i32,
    #[serde(default)]
    pub status: OrderStatus,
    pub status_msg: String,
    #[serde(default)]
    pub insert_time: String,
    #[serde(default)]
    pub trading_day: String,
}

impl Order {
    /// Remaining unfilled volume (`>= 0`).
    #[inline]
    pub fn volume_remaining(&self) -> i32 {
        (self.volume_total_original - self.volume_traded).max(0)
    }

    /// Returns `true` if the order is currently working.
    #[inline]
    pub fn is_working(&self) -> bool {
        self.status.is_working()
    }

    /// Computed floating-point limit price when `price_tick > 0.0`.
    #[inline]
    pub fn limit_price(&self) -> f64 {
        self.limit_price_ticks.to_price(self.price_tick)
    }
}

/// Thread-safe, strictly monotonically increasing `OrderRef` generator.
///
/// CTP requires `OrderRef` to be a strictly increasing numeric string within a session
/// (`<= 12` ASCII digits), initialized above the broker's reported `MaxOrderRef`.
#[derive(Debug)]
pub struct OrderRefGenerator {
    counter: AtomicU64,
}

impl OrderRefGenerator {
    /// Create a generator starting after `initial_max_ref`.
    /// The first call to [`Self::next_ref`] yields `initial_max_ref + 1`.
    pub fn new(initial_max_ref: u64) -> Self {
        Self {
            counter: AtomicU64::new(initial_max_ref),
        }
    }

    /// Initialize from CTP's `MaxOrderRef` string returned in `OnRspUserLogin`.
    /// Empty or non-numeric strings safely default to `0`.
    pub fn from_max_order_ref_str(max_order_ref: &str) -> Self {
        let parsed = max_order_ref.trim().parse::<u64>().unwrap_or(0);
        Self::new(parsed)
    }

    /// Allocate the next strictly increasing numeric `OrderRef`.
    pub fn next_ref_u64(&self) -> u64 {
        self.counter.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Allocate the next strictly increasing `OrderRef` string.
    pub fn next_ref(&self) -> String {
        self.next_ref_u64().to_string()
    }

    /// Peek the most recently allocated value (or initial max if none allocated yet).
    pub fn current(&self) -> u64 {
        self.counter.load(Ordering::SeqCst)
    }

    /// Monotonically advance the generator to at least `min_val` (e.g. after reconnect).
    /// Never moves backwards.
    pub fn advance_to(&self, min_val: u64) {
        self.counter.fetch_max(min_val, Ordering::SeqCst);
    }
}

impl Default for OrderRefGenerator {
    fn default() -> Self {
        Self::new(0)
    }
}

/// Local `Pending` idempotency guard on the order ticket to prevent duplicate orders
/// caused by accidental double-clicks before CTP acknowledges an in-flight submission.
#[derive(Debug, Default, Clone)]
pub struct PendingOrderGuard {
    in_flight: HashSet<String>,
}

impl PendingOrderGuard {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mark `key` (typically `instrument_id` or a ticket key) as pending submission.
    /// Fails with [`CoreError::OrderTicketPending`] if already pending.
    pub fn try_begin(&mut self, key: impl Into<String>) -> Result<(), CoreError> {
        let key = key.into();
        if self.in_flight.contains(&key) {
            return Err(CoreError::OrderTicketPending { instrument_id: key });
        }
        self.in_flight.insert(key);
        Ok(())
    }

    /// Returns `true` if `key` currently has a pending submission.
    pub fn is_pending(&self, key: &str) -> bool {
        self.in_flight.contains(key)
    }

    /// Clear pending state for `key` once CTP acknowledges, rejects, or times out.
    /// Returns `true` if `key` was pending.
    pub fn complete(&mut self, key: &str) -> bool {
        self.in_flight.remove(key)
    }

    /// Number of currently pending submissions.
    pub fn pending_count(&self) -> usize {
        self.in_flight.len()
    }

    /// Clear all pending states (e.g., on disconnect/reset).
    pub fn clear(&mut self) {
        self.in_flight.clear();
    }
}

/// Executed trade record (`OnRtnTrade` / `ReqQryTrade`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trade {
    pub trade_id: String,
    pub order_ref: String,
    pub order_sys_id: String,
    pub instrument_id: String,
    pub exchange: Exchange,
    pub direction: Direction,
    pub offset: OffsetFlag,
    pub price_ticks: PriceTicks,
    pub price: f64,
    pub volume: i32,
    pub trade_date: String,
    pub trade_time: String,
    pub trading_day: String,
}

/// Aggregated position summary per `(instrument_id, direction)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PositionSummary {
    pub instrument_id: String,
    pub exchange: Exchange,
    pub direction: Direction,
    pub total_volume: i32,
    pub today_volume: i32,
    pub yesterday_volume: i32,
    pub frozen_volume: i32,
    #[serde(default)]
    pub today_frozen: i32,
    #[serde(default)]
    pub yesterday_frozen: i32,
    #[serde(default)]
    pub avg_open_price: f64,
    #[serde(default)]
    pub position_profit: f64,
    #[serde(default)]
    pub use_margin: f64,
}

impl PositionSummary {
    /// Total closeable volume: `max(total_volume - frozen_volume, 0)`.
    #[inline]
    pub fn available_volume(&self) -> i32 {
        (self.total_volume - self.frozen_volume).max(0)
    }

    /// Closeable today volume for SHFE/INE `CloseToday`:
    /// `max(today_volume - today_frozen, 0)`, capped by `available_volume()`.
    #[inline]
    pub fn available_today(&self) -> i32 {
        (self.today_volume - self.today_frozen)
            .max(0)
            .min(self.available_volume())
    }

    /// Closeable yesterday volume for SHFE/INE `CloseYesterday`:
    /// `max(yesterday_volume - yesterday_frozen, 0)`, capped by `available_volume()`.
    #[inline]
    pub fn available_yesterday(&self) -> i32 {
        (self.yesterday_volume - self.yesterday_frozen)
            .max(0)
            .min(self.available_volume())
    }
}

/// Granular per-fill position detail (`ReqQryInvestorPositionDetail`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PositionDetail {
    pub instrument_id: String,
    pub exchange: Exchange,
    pub direction: Direction,
    /// Trading day (`YYYYMMDD`) when this lot was opened.
    pub open_date: String,
    /// Current session's `TradingDay` (`YYYYMMDD`).
    #[serde(default)]
    pub trading_day: String,
    #[serde(default)]
    pub trade_id: String,
    pub volume: i32,
    pub open_price: f64,
    #[serde(default)]
    pub settlement_price: f64,
    #[serde(default)]
    pub position_profit: f64,
    #[serde(default)]
    pub margin: f64,
}

impl PositionDetail {
    /// Returns `true` if this detail lot was opened in the current `trading_day`.
    #[inline]
    pub fn is_today(&self) -> bool {
        is_today_position(&self.open_date, &self.trading_day)
    }

    /// Returns `true` if this detail lot is a carried-over (yesterday/historical) position.
    #[inline]
    pub fn is_yesterday(&self) -> bool {
        !self.is_today()
    }
}

/// Multi-caliber account metrics sourced from CTP `TradingAccount` pushes.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AccountSnapshot {
    pub account_id: String,
    #[serde(default)]
    pub trading_day: String,
    #[serde(default)]
    pub pre_balance: f64,
    pub dynamic_equity: f64,
    pub available: f64,
    pub curr_margin: f64,
    pub frozen_margin: f64,
    pub frozen_commission: f64,
    #[serde(default)]
    pub commission: f64,
    pub close_profit: f64,
    pub position_profit: f64,
}

impl AccountSnapshot {
    /// Margin utilization ratio (`curr_margin / dynamic_equity`), returning `0.0` if equity <= 0.
    pub fn risk_ratio(&self) -> f64 {
        if self.dynamic_equity > 0.0 && self.curr_margin.is_finite() {
            self.curr_margin / self.dynamic_equity
        } else {
            0.0
        }
    }

    /// Produce a display snapshot adjusted by a local tick-driven floating PnL delta,
    /// keeping the authoritative CTP `AccountSnapshot` baseline untouched.
    pub fn with_floating_pnl_delta(&self, pnl_delta: f64) -> Self {
        if !pnl_delta.is_finite() {
            return self.clone();
        }
        let mut next = self.clone();
        next.position_profit += pnl_delta;
        next.dynamic_equity += pnl_delta;
        next.available += pnl_delta;
        next
    }

    /// Compute floating PnL delta for a single position between a baseline price
    /// (e.g., the price at the last CTP `TradingAccount` snapshot) and the latest tick price.
    pub fn compute_position_pnl_delta(
        direction: Direction,
        volume: i32,
        volume_multiple: i32,
        baseline_price: f64,
        current_price: f64,
    ) -> f64 {
        if volume <= 0
            || volume_multiple <= 0
            || !is_valid_market_price(baseline_price)
            || !is_valid_market_price(current_price)
        {
            return 0.0;
        }
        (current_price - baseline_price)
            * direction.sign()
            * f64::from(volume)
            * f64::from(volume_multiple)
    }
}
