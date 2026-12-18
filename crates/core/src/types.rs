use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

/// Canonical exchange timezone for Chinese futures markets (`Asia/Shanghai`, `+08:00`).
pub const ASIA_SHANGHAI: Tz = chrono_tz::Asia::Shanghai;

/// Exact price represented as integer multiples of an instrument's `price_tick`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PriceTicks(pub i64);

impl PriceTicks {
    pub fn from_price(price: f64, price_tick: f64) -> Self {
        debug_assert!(price_tick > 0.0, "price_tick must be positive");
        Self((price / price_tick).round() as i64)
    }

    pub fn to_price(self, price_tick: f64) -> f64 {
        (self.0 as f64) * price_tick
    }
}

/// Round a floating-point price to the nearest valid tick increment.
pub fn round_to_tick(price: f64, price_tick: f64) -> f64 {
    if price_tick <= 0.0 || !price.is_finite() {
        return price;
    }
    PriceTicks::from_price(price, price_tick).to_price(price_tick)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    Buy,
    Sell,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OffsetFlag {
    Open,
    Close,
    CloseToday,
    CloseYesterday,
}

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
    pub fn from_code(code: &str) -> Self {
        match code {
            "SHFE" => Self::SHFE,
            "INE" => Self::INE,
            "DCE" => Self::DCE,
            "CZCE" => Self::CZCE,
            "CFFEX" => Self::CFFEX,
            "GFEX" => Self::GFEX,
            other => Self::Other(other.to_owned()),
        }
    }

    /// SHFE and INE distinguish `CloseToday` vs `CloseYesterday`.
    pub fn requires_today_yesterday_offset(&self) -> bool {
        matches!(self, Self::SHFE | Self::INE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_price_to_tick() {
        let ticks = PriceTicks::from_price(3502.4, 1.0);
        assert_eq!(ticks, PriceTicks(3502));
        assert!((round_to_tick(3502.6, 1.0) - 3503.0).abs() < 1e-9);
    }

    #[test]
    fn shfe_and_ine_require_explicit_today_yesterday_offset() {
        assert!(Exchange::SHFE.requires_today_yesterday_offset());
        assert!(Exchange::INE.requires_today_yesterday_offset());
        assert!(!Exchange::DCE.requires_today_yesterday_offset());
    }
}
