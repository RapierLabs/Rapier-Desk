use serde::{Deserialize, Serialize};

use crate::model::Tick;
use crate::types::{is_valid_market_price, round_to_tick};

/// Supported intraday chart timeframes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ChartPeriod {
    #[default]
    Timeshare,
    Min1,
    Min3,
    Min5,
    Min15,
    Min30,
    Min60,
}

impl ChartPeriod {
    pub const ALL: [Self; 7] = [
        Self::Timeshare,
        Self::Min1,
        Self::Min3,
        Self::Min5,
        Self::Min15,
        Self::Min30,
        Self::Min60,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::Timeshare => 0,
            Self::Min1 => 1,
            Self::Min3 => 2,
            Self::Min5 => 3,
            Self::Min15 => 4,
            Self::Min30 => 5,
            Self::Min60 => 6,
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::Timeshare)
    }

    /// Bucket size in minutes for K-line resampling (`None` for Timeshare).
    pub fn minutes(self) -> Option<u32> {
        match self {
            Self::Timeshare => None,
            Self::Min1 => Some(1),
            Self::Min3 => Some(3),
            Self::Min5 => Some(5),
            Self::Min15 => Some(15),
            Self::Min30 => Some(30),
            Self::Min60 => Some(60),
        }
    }
}

/// A single 1-minute point on the intraday timeshare curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimesharePoint {
    /// Sequential trading-minute slot index within the current session.
    pub slot: u32,
    /// Display time label (`HH:MM`).
    pub label: String,
    /// Latest traded price in this minute.
    pub price: f64,
    /// Intraday VWAP / average price line (分时均价黄线).
    pub avg_price: f64,
    /// Volume traded within this minute.
    pub volume: i64,
    /// Open interest at the end of this minute.
    pub open_interest: f64,
}

/// An OHLCV candlestick bar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OhlcvBar {
    pub slot: u32,
    pub label: String,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: i64,
    pub open_interest: f64,
}

/// Live intraday minute aggregator for a single futures contract.
///
/// Maintains canonical 1-minute bars + timeshare points in-memory and resamples
/// higher timeframes (`3m`/`5m`/`15m`/`30m`/`60m`) losslessly on demand.
///
/// TODO(cloud-market-data): Hydrate historical intraday 1m bars from Rapier Lab
/// cloud market-data service when live CTP sessions start mid-session.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IntradaySeries {
    pub instrument_id: String,
    pub pre_settlement_price: f64,
    pub price_tick: f64,
    pub volume_multiple: i32,
    pub bars_1m: Vec<OhlcvBar>,
    pub timeshare: Vec<TimesharePoint>,
    cum_turnover_pv: f64,
    cum_volume: i64,
    last_tick_cum_volume: Option<i32>,
}

impl IntradaySeries {
    pub fn new(
        instrument_id: impl Into<String>,
        pre_settlement_price: f64,
        price_tick: f64,
        volume_multiple: i32,
    ) -> Self {
        Self {
            instrument_id: instrument_id.into(),
            pre_settlement_price,
            price_tick: if price_tick > 0.0 { price_tick } else { 1.0 },
            volume_multiple: volume_multiple.max(1),
            bars_1m: Vec::new(),
            timeshare: Vec::new(),
            cum_turnover_pv: 0.0,
            cum_volume: 0,
            last_tick_cum_volume: None,
        }
    }

    /// Seed a realistic deterministic intraday 1m + timeshare history ending near `anchor_price`
    /// across standard CN futures daytime session minutes (`09:00..10:15`, `10:30..11:30`, `13:30..14:45`),
    /// so the chart immediately displays rich intraday structure while live ticks continue updating it.
    pub fn seed_intraday_sample(
        instrument_id: &str,
        anchor_price: f64,
        pre_settlement: f64,
        price_tick: f64,
        volume_multiple: i32,
    ) -> Self {
        let tick = if price_tick > 0.0 { price_tick } else { 1.0 };
        let base_pre = if is_valid_market_price(pre_settlement) {
            pre_settlement
        } else {
            anchor_price
        };
        let mut series = Self::new(instrument_id, base_pre, tick, volume_multiple);

        // Deterministic hash seed per instrument so each contract has a distinct realistic path.
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        for b in instrument_id.bytes() {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(u64::from(b) + 1);
        }
        let mut next_unit = || -> f64 {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let bits = (state >> 11) as f64 / ((1u64 << 53) as f64);
            bits * 2.0 - 1.0 // [-1.0, 1.0]
        };

        let slots = cn_daytime_minute_labels();
        let total = slots.len();
        let target_price = if is_valid_market_price(anchor_price) {
            anchor_price
        } else {
            base_pre
        };

        // Start near pre_settlement and drift smoothly toward `target_price`.
        let mut price = round_to_tick(base_pre + next_unit() * tick * 4.0, tick);
        let mut oi = 82_000.0 + (next_unit().abs() * 12_000.0);

        for (idx, label) in slots.into_iter().enumerate() {
            let progress = (idx as f64) / (total.saturating_sub(1).max(1) as f64);
            let remaining_steps = (total - idx).max(1) as f64;
            let pull = (target_price - price) / remaining_steps;
            let wave = ((idx as f64) * 0.14).sin() * tick * 1.4;
            let noise = next_unit() * tick * 3.2;

            let open = price;
            let close_raw = if idx + 1 == total {
                target_price
            } else {
                open + pull * 1.35 + wave * (1.0 - progress * 0.5) + noise
            };
            let close = round_to_tick(close_raw.max(tick), tick);
            let upper_wick = (next_unit().abs() * 3.0 + 0.5) * tick;
            let lower_wick = (next_unit().abs() * 3.0 + 0.5) * tick;
            let high = round_to_tick(open.max(close) + upper_wick, tick);
            let low = round_to_tick((open.min(close) - lower_wick).max(tick), tick);

            // U-shaped intraday volume profile (higher at open & close).
            let u_factor = 1.0 + 1.4 * (2.0 * progress - 1.0).powi(2);
            let vol = ((180.0 + next_unit().abs() * 320.0) * u_factor) as i64;
            oi = (oi + next_unit() * 120.0).max(1000.0);

            series.cum_turnover_pv += close * (vol as f64);
            series.cum_volume += vol;
            let avg_price = if series.cum_volume > 0 {
                series.cum_turnover_pv / (series.cum_volume as f64)
            } else {
                close
            };

            let slot = idx as u32;
            series.bars_1m.push(OhlcvBar {
                slot,
                label: label.clone(),
                open,
                high,
                low,
                close,
                volume: vol,
                open_interest: oi,
            });
            series.timeshare.push(TimesharePoint {
                slot,
                label,
                price: close,
                avg_price,
                volume: vol,
                open_interest: oi,
            });

            price = close;
        }

        series
    }

    /// Returns true if no live tick has been ingested into this series yet.
    pub fn last_tick_is_unhydrated(&self) -> bool {
        self.last_tick_cum_volume.is_none()
    }

    /// Ingest a live market data tick, updating the current minute bar / timeshare point in place
    /// or appending a new minute bucket when `update_time` rolls over.
    pub fn ingest_tick(&mut self, tick: &Tick) {
        if !is_valid_market_price(tick.last_price) {
            return;
        }
        if is_valid_market_price(tick.pre_settlement_price)
            && !is_valid_market_price(self.pre_settlement_price)
        {
            self.pre_settlement_price = tick.pre_settlement_price;
        }

        let price = round_to_tick(tick.last_price, self.price_tick);
        let label = extract_hhmm(&tick.update_time);
        let vol_delta = match self.last_tick_cum_volume {
            Some(prev) if tick.volume >= prev => i64::from(tick.volume - prev),
            Some(_) => i64::from(tick.volume.max(0)),
            None => 1,
        };
        self.last_tick_cum_volume = Some(tick.volume);

        let effective_vol = vol_delta.max(1);
        self.cum_turnover_pv += price * (effective_vol as f64);
        self.cum_volume += effective_vol;
        let avg_price = if self.cum_volume > 0 {
            self.cum_turnover_pv / (self.cum_volume as f64)
        } else {
            price
        };

        let same_minute = self.bars_1m.last().is_some_and(|b| {
            !label.is_empty() && (b.label == label || (b.label == "14:44" && label < b.label))
        });

        if same_minute {
            if let Some(bar) = self.bars_1m.last_mut() {
                bar.high = bar.high.max(price);
                bar.low = bar.low.min(price);
                bar.close = price;
                bar.volume += vol_delta.max(0);
                bar.open_interest = tick.open_interest;
            }
            if let Some(pt) = self.timeshare.last_mut() {
                pt.price = price;
                pt.avg_price = avg_price;
                pt.volume += vol_delta.max(0);
                pt.open_interest = tick.open_interest;
            }
        } else {
            let slot = self.bars_1m.last().map_or(0, |b| b.slot + 1);
            let final_label = if label.is_empty() {
                format!("{:02}:{:02}", (9 + slot / 60) % 24, slot % 60)
            } else {
                label
            };
            self.bars_1m.push(OhlcvBar {
                slot,
                label: final_label.clone(),
                open: price,
                high: price,
                low: price,
                close: price,
                volume: vol_delta.max(0),
                open_interest: tick.open_interest,
            });
            self.timeshare.push(TimesharePoint {
                slot,
                label: final_label,
                price,
                avg_price,
                volume: vol_delta.max(0),
                open_interest: tick.open_interest,
            });
        }
    }

    /// Resample canonical 1-minute bars into the requested K-line period (`1m`..`60m`).
    pub fn bars_for_period(&self, period: ChartPeriod) -> Vec<OhlcvBar> {
        let Some(bucket_mins) = period.minutes() else {
            return self.bars_1m.clone();
        };
        if bucket_mins <= 1 {
            return self.bars_1m.clone();
        }

        let step = bucket_mins as usize;
        let mut out = Vec::with_capacity(self.bars_1m.len().div_ceil(step));
        for (idx, chunk) in self.bars_1m.chunks(step).enumerate() {
            let first = &chunk[0];
            let last = &chunk[chunk.len() - 1];
            let mut high = first.high;
            let mut low = first.low;
            let mut volume = 0i64;
            for b in chunk {
                high = high.max(b.high);
                low = low.min(b.low);
                volume += b.volume;
            }
            out.push(OhlcvBar {
                slot: idx as u32,
                label: last.label.clone(),
                open: first.open,
                high,
                low,
                close: last.close,
                volume,
                open_interest: last.open_interest,
            });
        }
        out
    }
}

/// Compute Simple Moving Average (SMA) over bar closes.
/// Returns `None` for indices `< period - 1`.
pub fn compute_sma(bars: &[OhlcvBar], period: usize) -> Vec<Option<f64>> {
    if period == 0 {
        return vec![None; bars.len()];
    }
    let mut out = Vec::with_capacity(bars.len());
    let mut rolling_sum = 0.0_f64;
    for (i, bar) in bars.iter().enumerate() {
        rolling_sum += bar.close;
        if i >= period {
            rolling_sum -= bars[i - period].close;
        }
        if i + 1 >= period {
            out.push(Some(rolling_sum / (period as f64)));
        } else {
            out.push(None);
        }
    }
    out
}

fn extract_hhmm(update_time: &str) -> String {
    let trimmed = update_time.trim();
    if trimmed.len() >= 5 && trimmed.as_bytes()[2] == b':' {
        trimmed[..5].to_owned()
    } else {
        String::new()
    }
}

/// Standard CN futures daytime trading session minute labels:
/// `09:00..10:15` (75m) + `10:30..11:30` (60m) + `13:30..14:45` (75m) = 210 bars.
fn cn_daytime_minute_labels() -> Vec<String> {
    let mut out = Vec::with_capacity(210);
    let segments = [
        (9 * 60, 10 * 60 + 15),
        (10 * 60 + 30, 11 * 60 + 30),
        (13 * 60 + 30, 14 * 60 + 45),
    ];
    for (start, end) in segments {
        for m in start..end {
            out.push(format!("{:02}:{:02}", m / 60, m % 60));
        }
    }
    out
}
