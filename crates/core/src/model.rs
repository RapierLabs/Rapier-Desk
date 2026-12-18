use serde::{Deserialize, Serialize};

use crate::types::{Direction, Exchange, OffsetFlag, PriceTicks};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Instrument {
    pub instrument_id: String,
    pub exchange: Exchange,
    pub product_id: String,
    pub name: String,
    pub volume_multiple: i32,
    pub price_tick: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tick {
    pub instrument_id: String,
    pub trading_day: String,
    pub update_time: String,
    pub update_millisec: i32,
    pub last_price: f64,
    pub bid_price1: f64,
    pub bid_volume1: i32,
    pub ask_price1: f64,
    pub ask_volume1: i32,
    pub volume: i32,
    pub open_interest: f64,
    pub upper_limit_price: f64,
    pub lower_limit_price: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Order {
    pub order_ref: String,
    pub order_sys_id: Option<String>,
    pub instrument_id: String,
    pub exchange: Exchange,
    pub direction: Direction,
    pub offset: OffsetFlag,
    pub limit_price_ticks: PriceTicks,
    pub volume_total_original: i32,
    pub volume_traded: i32,
    pub status_msg: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PositionSummary {
    pub instrument_id: String,
    pub exchange: Exchange,
    pub direction: Direction,
    pub total_volume: i32,
    pub today_volume: i32,
    pub yesterday_volume: i32,
    pub frozen_volume: i32,
}

impl PositionSummary {
    pub fn available_volume(&self) -> i32 {
        (self.total_volume - self.frozen_volume).max(0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PositionDetail {
    pub instrument_id: String,
    pub exchange: Exchange,
    pub direction: Direction,
    pub open_date: String,
    pub volume: i32,
    pub open_price: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AccountSnapshot {
    pub account_id: String,
    pub dynamic_equity: f64,
    pub available: f64,
    pub curr_margin: f64,
    pub frozen_margin: f64,
    pub frozen_commission: f64,
    pub close_profit: f64,
    pub position_profit: f64,
}
