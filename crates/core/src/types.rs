use std::fmt;
use std::ops::{Add, Sub};

use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// Canonical exchange timezone for Chinese futures markets (`Asia/Shanghai`, `+08:00`).
pub const ASIA_SHANGHAI: Tz = chrono_tz::Asia::Shanghai;

/// CTP uses `DBL_MAX` (~1.7976931348623157e+308) as a sentinel for missing/unset prices.
/// Any price at or above this threshold is treated as unset.
pub const CTP_UNSET_PRICE_THRESHOLD: f64 = 1e30;

/// Returns `true` when `price` is finite, positive, and below CTP's `DBL_MAX` sentinel.
#[inline]
pub fn is_valid_market_price(price: f64) -> bool {
    price.is_finite() && price > 0.0 && price < CTP_UNSET_PRICE_THRESHOLD
}

/// Exact price represented as integer multiples of an instrument's `price_tick`.
///
/// Always prefer `PriceTicks` over raw `f64` for order prices, tick arithmetic,
/// and price equality comparisons.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct PriceTicks(pub i64);

impl PriceTicks {
    /// Convert a floating-point price to the nearest integer tick multiple.
    pub fn from_price(price: f64, price_tick: f64) -> Self {
        debug_assert!(
            price_tick.is_finite() && price_tick > 0.0,
            "price_tick must be finite and positive"
        );
        Self((price / price_tick).round() as i64)
    }

    /// Fallible conversion that validates both `price` and `price_tick`.
    pub fn try_from_price(price: f64, price_tick: f64) -> Result<Self, CoreError> {
        if !price_tick.is_finite() || price_tick <= 0.0 {
            return Err(CoreError::InvalidPriceTick(price_tick));
        }
        if !price.is_finite() || price.abs() >= CTP_UNSET_PRICE_THRESHOLD {
            return Err(CoreError::InvalidPrice(price));
        }
        Ok(Self((price / price_tick).round() as i64))
    }

    /// Convert back to floating-point price using the instrument's `price_tick`.
    #[inline]
    pub fn to_price(self, price_tick: f64) -> f64 {
        (self.0 as f64) * price_tick
    }

    /// Shift by a signed number of ticks using saturating arithmetic.
    #[inline]
    pub fn offset(self, ticks: i64) -> Self {
        Self(self.0.saturating_add(ticks))
    }

    /// Clamp this price within `[min, max]` (inclusive).
    #[inline]
    pub fn clamp_bounds(self, min: Self, max: Self) -> Self {
        if min <= max {
            Self(self.0.clamp(min.0, max.0))
        } else {
            self
        }
    }

    /// Signed tick distance `self - other`.
    #[inline]
    pub fn diff(self, other: Self) -> i64 {
        self.0.saturating_sub(other.0)
    }
}

impl Add<i64> for PriceTicks {
    type Output = Self;

    fn add(self, rhs: i64) -> Self::Output {
        self.offset(rhs)
    }
}

impl Sub<i64> for PriceTicks {
    type Output = Self;

    fn sub(self, rhs: i64) -> Self::Output {
        Self(self.0.saturating_sub(rhs))
    }
}

impl Sub<PriceTicks> for PriceTicks {
    type Output = i64;

    fn sub(self, rhs: PriceTicks) -> Self::Output {
        self.diff(rhs)
    }
}

impl fmt::Display for PriceTicks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}t", self.0)
    }
}

/// Round a floating-point price to the nearest valid tick increment.
pub fn round_to_tick(price: f64, price_tick: f64) -> f64 {
    if !price_tick.is_finite() || price_tick <= 0.0 || !price.is_finite() {
        return price;
    }
    PriceTicks::from_price(price, price_tick).to_price(price_tick)
}

/// Trade/order/position direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    Buy,
    Sell,
}

impl Direction {
    /// Returns the opposite direction (`Buy` <-> `Sell`).
    #[inline]
    pub fn opposite(self) -> Self {
        match self {
            Self::Buy => Self::Sell,
            Self::Sell => Self::Buy,
        }
    }

    /// Returns `+1.0` for `Buy` (Long) and `-1.0` for `Sell` (Short).
    #[inline]
    pub fn sign(self) -> f64 {
        match self {
            Self::Buy => 1.0,
            Self::Sell => -1.0,
        }
    }
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Buy => f.write_str("Buy"),
            Self::Sell => f.write_str("Sell"),
        }
    }
}

/// Order offset flag distinguishing open vs close (and SHFE/INE Today vs Yesterday).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OffsetFlag {
    Open,
    Close,
    CloseToday,
    CloseYesterday,
}

impl OffsetFlag {
    /// Returns `true` for any closing offset (`Close`, `CloseToday`, `CloseYesterday`).
    #[inline]
    pub fn is_close(self) -> bool {
        !matches!(self, Self::Open)
    }
}

impl fmt::Display for OffsetFlag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open => f.write_str("Open"),
            Self::Close => f.write_str("Close"),
            Self::CloseToday => f.write_str("CloseToday"),
            Self::CloseYesterday => f.write_str("CloseYesterday"),
        }
    }
}

/// Priority when automatically splitting close orders on SHFE / INE contracts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AutoOffsetPriority {
    /// Close yesterday's position first, then today's (default Q7 behavior; avoids high intraday close fees).
    #[default]
    CloseYesterdayFirst,
    /// Close today's position first, then yesterday's.
    CloseTodayFirst,
}

/// Chinese futures exchanges supported by SFIT CTP.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Exchange {
    SHFE,
    INE,
    DCE,
    CZCE,
    CFFEX,
    GFEX,
    Other(String),
}

impl Exchange {
    /// Parse an exchange identifier code (case-insensitive for standard exchanges).
    pub fn from_code(code: &str) -> Self {
        let trimmed = code.trim();
        match trimmed.to_ascii_uppercase().as_str() {
            "SHFE" => Self::SHFE,
            "INE" => Self::INE,
            "DCE" => Self::DCE,
            "CZCE" => Self::CZCE,
            "CFFEX" => Self::CFFEX,
            "GFEX" => Self::GFEX,
            _ => Self::Other(trimmed.to_owned()),
        }
    }

    /// Canonical exchange code string.
    pub fn as_code(&self) -> &str {
        match self {
            Self::SHFE => "SHFE",
            Self::INE => "INE",
            Self::DCE => "DCE",
            Self::CZCE => "CZCE",
            Self::CFFEX => "CFFEX",
            Self::GFEX => "GFEX",
            Self::Other(code) => code.as_str(),
        }
    }

    /// SHFE and INE distinguish `CloseToday` vs `CloseYesterday`.
    /// Never assume a generic `Close` flag works on these exchanges.
    #[inline]
    pub fn requires_today_yesterday_offset(&self) -> bool {
        matches!(self, Self::SHFE | Self::INE)
    }

    /// Whether the exchange natively supports market orders (without limit-price simulation).
    /// Even when supported, Rapier Desk's `PricingMode::Market` defaults to exchange-safe
    /// limit-price simulation (upper/lower limit) for deterministic protection.
    #[inline]
    pub fn supports_native_market_order(&self) -> bool {
        !matches!(self, Self::SHFE | Self::INE)
    }
}

impl fmt::Display for Exchange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_code())
    }
}

/// Order ticket pricing mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PricingMode {
    /// Counterparty price (对手价): Buy at Ask1, Sell at Bid1.
    Counterparty,
    /// Queue price (排队价): Buy at Bid1, Sell at Ask1.
    Queue,
    /// Market price (市价): exchange-safe limit simulation (Buy at UpperLimit, Sell at LowerLimit).
    Market,
    /// Explicit limit price in ticks.
    Limit(PriceTicks),
}
