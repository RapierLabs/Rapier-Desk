use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::model::{Instrument, PositionSummary, Tick};
use crate::types::{
    AutoOffsetPriority, Direction, Exchange, OffsetFlag, PriceTicks, PricingMode,
    is_valid_market_price,
};

/// How the caller wants offset flags resolved for an order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OffsetIntent {
    /// Explicit offset flag chosen by the trader.
    Explicit(OffsetFlag),
    /// Automatic close-then-open splitting, honoring SHFE/INE Today vs Yesterday priority.
    Auto(AutoOffsetPriority),
}

/// A single concrete order slice ready to be turned into a CTP `ReqOrderInsert`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct OrderSlice {
    pub direction: Direction,
    pub offset: OffsetFlag,
    pub volume: i32,
}

/// Complete planned order: resolved limit price in ticks + one or more offset slices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderPlan {
    pub instrument_id: String,
    pub limit_price_ticks: PriceTicks,
    pub slices: Vec<OrderSlice>,
}

/// Resolve an order's limit price in exact `PriceTicks` for a given `PricingMode`,
/// `Direction`, and configurable `slippage_ticks` (`+N` = more aggressive / 超价,
/// `-N` = more passive).
///
/// The resulting price is clamped to valid `[lower_limit, upper_limit]` bounds when present
/// on `tick` (falling back to `instrument` limits).
pub fn resolve_order_price(
    mode: PricingMode,
    direction: Direction,
    slippage_ticks: i64,
    instrument: &Instrument,
    tick: &Tick,
) -> Result<PriceTicks, CoreError> {
    if !instrument.price_tick.is_finite() || instrument.price_tick <= 0.0 {
        return Err(CoreError::InvalidPriceTick(instrument.price_tick));
    }

    let lower_limit = resolve_limit_ticks(
        tick.lower_limit_price,
        instrument.lower_limit_price,
        instrument.price_tick,
    )?;
    let upper_limit = resolve_limit_ticks(
        tick.upper_limit_price,
        instrument.upper_limit_price,
        instrument.price_tick,
    )?;

    let raw_ticks = match mode {
        PricingMode::Counterparty => {
            let base_price = match direction {
                Direction::Buy => tick.best_ask(),
                Direction::Sell => tick.best_bid(),
            }
            .ok_or_else(|| CoreError::MissingMarketPrice {
                mode: "Counterparty",
                instrument_id: instrument.instrument_id.clone(),
            })?;
            let base = PriceTicks::try_from_price(base_price, instrument.price_tick)?;
            apply_directional_slippage(base, direction, slippage_ticks)
        }
        PricingMode::Queue => {
            let base_price = match direction {
                Direction::Buy => tick.best_bid(),
                Direction::Sell => tick.best_ask(),
            }
            .ok_or_else(|| CoreError::MissingMarketPrice {
                mode: "Queue",
                instrument_id: instrument.instrument_id.clone(),
            })?;
            let base = PriceTicks::try_from_price(base_price, instrument.price_tick)?;
            apply_directional_slippage(base, direction, slippage_ticks)
        }
        PricingMode::Market => {
            // Exchange-safe limit-simulated market order: Buy at UpperLimit, Sell at LowerLimit.
            match direction {
                Direction::Buy => upper_limit.ok_or_else(|| CoreError::MissingMarketPrice {
                    mode: "Market(UpperLimit)",
                    instrument_id: instrument.instrument_id.clone(),
                })?,
                Direction::Sell => lower_limit.ok_or_else(|| CoreError::MissingMarketPrice {
                    mode: "Market(LowerLimit)",
                    instrument_id: instrument.instrument_id.clone(),
                })?,
            }
        }
        PricingMode::Limit(base_ticks) => {
            apply_directional_slippage(base_ticks, direction, slippage_ticks)
        }
    };

    let clamped = match (lower_limit, upper_limit) {
        (Some(lo), Some(hi)) => raw_ticks.clamp_bounds(lo, hi),
        (Some(lo), None) => PriceTicks(raw_ticks.0.max(lo.0)),
        (None, Some(hi)) => PriceTicks(raw_ticks.0.min(hi.0)),
        (None, None) => raw_ticks,
    };

    Ok(clamped)
}

#[inline]
fn apply_directional_slippage(
    base: PriceTicks,
    direction: Direction,
    slippage_ticks: i64,
) -> PriceTicks {
    match direction {
        Direction::Buy => base.offset(slippage_ticks),
        Direction::Sell => base.offset(slippage_ticks.saturating_neg()),
    }
}

fn resolve_limit_ticks(
    tick_limit: f64,
    inst_limit: Option<f64>,
    price_tick: f64,
) -> Result<Option<PriceTicks>, CoreError> {
    if is_valid_market_price(tick_limit) {
        Ok(Some(PriceTicks::try_from_price(tick_limit, price_tick)?))
    } else if let Some(p) = inst_limit.filter(|&p| is_valid_market_price(p)) {
        Ok(Some(PriceTicks::try_from_price(p, price_tick)?))
    } else {
        Ok(None)
    }
}

/// Plan one or more [`OrderSlice`]s for a requested order volume, enforcing:
/// - `requested_volume > 0`
/// - optional `max_order_volume` guardrail
/// - SHFE / INE `CloseToday` vs `CloseYesterday` distinction (never emits raw `Close` for SHFE/INE)
/// - `AutoOffsetPriority` splitting (`CloseYesterdayFirst` vs `CloseTodayFirst`)
///
/// `opposite_position` is the existing position held in `direction.opposite()` (e.g., pass
/// the Long position when placing a Sell order).
pub fn plan_order_offsets(
    exchange: &Exchange,
    direction: Direction,
    intent: OffsetIntent,
    requested_volume: i32,
    opposite_position: Option<&PositionSummary>,
    max_order_volume: Option<i32>,
) -> Result<Vec<OrderSlice>, CoreError> {
    if requested_volume <= 0 {
        return Err(CoreError::InvalidVolume(requested_volume));
    }
    if let Some(max_vol) = max_order_volume
        && max_vol > 0
        && requested_volume > max_vol
    {
        return Err(CoreError::VolumeExceedsMax {
            requested: requested_volume,
            max_allowed: max_vol,
        });
    }

    let pos = opposite_position.filter(|p| p.direction == direction.opposite());
    let instrument_id = pos
        .map(|p| p.instrument_id.clone())
        .unwrap_or_else(|| "<unknown>".to_owned());

    match intent {
        OffsetIntent::Explicit(OffsetFlag::Open) => Ok(vec![OrderSlice {
            direction,
            offset: OffsetFlag::Open,
            volume: requested_volume,
        }]),
        OffsetIntent::Explicit(OffsetFlag::CloseToday) => {
            if let Some(p) = pos {
                let avail = p.available_today();
                if requested_volume > avail {
                    return Err(CoreError::InsufficientPosition {
                        instrument_id,
                        requested: requested_volume,
                        available: avail,
                    });
                }
            }
            Ok(vec![OrderSlice {
                direction,
                offset: OffsetFlag::CloseToday,
                volume: requested_volume,
            }])
        }
        OffsetIntent::Explicit(OffsetFlag::CloseYesterday) => {
            if let Some(p) = pos {
                let avail = p.available_yesterday();
                if requested_volume > avail {
                    return Err(CoreError::InsufficientPosition {
                        instrument_id,
                        requested: requested_volume,
                        available: avail,
                    });
                }
            }
            Ok(vec![OrderSlice {
                direction,
                offset: OffsetFlag::CloseYesterday,
                volume: requested_volume,
            }])
        }
        OffsetIntent::Explicit(OffsetFlag::Close) => {
            if exchange.requires_today_yesterday_offset() {
                // SHFE / INE never accept a generic Close for today's lots; split deterministically
                // across available yesterday/today positions (CloseYesterdayFirst).
                let Some(p) = pos else {
                    return Err(CoreError::InsufficientPosition {
                        instrument_id,
                        requested: requested_volume,
                        available: 0,
                    });
                };
                split_shfe_close_only(
                    direction,
                    requested_volume,
                    p,
                    AutoOffsetPriority::CloseYesterdayFirst,
                )
            } else {
                if let Some(p) = pos {
                    let avail = p.available_volume();
                    if requested_volume > avail {
                        return Err(CoreError::InsufficientPosition {
                            instrument_id,
                            requested: requested_volume,
                            available: avail,
                        });
                    }
                }
                Ok(vec![OrderSlice {
                    direction,
                    offset: OffsetFlag::Close,
                    volume: requested_volume,
                }])
            }
        }
        OffsetIntent::Auto(priority) => {
            let mut slices = Vec::new();
            let mut remaining = requested_volume;

            if let Some(p) = pos {
                if exchange.requires_today_yesterday_offset() {
                    let (first_flag, first_avail, second_flag, second_avail) = match priority {
                        AutoOffsetPriority::CloseYesterdayFirst => (
                            OffsetFlag::CloseYesterday,
                            p.available_yesterday(),
                            OffsetFlag::CloseToday,
                            p.available_today(),
                        ),
                        AutoOffsetPriority::CloseTodayFirst => (
                            OffsetFlag::CloseToday,
                            p.available_today(),
                            OffsetFlag::CloseYesterday,
                            p.available_yesterday(),
                        ),
                    };

                    // Cap total closed volume at `p.available_volume()` so aggregate CTP rows
                    // where `frozen_volume > today_frozen + yesterday_frozen` never over-close.
                    let mut close_budget = remaining.min(p.available_volume());

                    let take_first = close_budget.min(first_avail);
                    if take_first > 0 {
                        slices.push(OrderSlice {
                            direction,
                            offset: first_flag,
                            volume: take_first,
                        });
                        close_budget -= take_first;
                        remaining -= take_first;
                    }

                    let take_second = close_budget.min(second_avail);
                    if take_second > 0 {
                        slices.push(OrderSlice {
                            direction,
                            offset: second_flag,
                            volume: take_second,
                        });
                        remaining -= take_second;
                    }
                } else {
                    let take_close = remaining.min(p.available_volume());
                    if take_close > 0 {
                        slices.push(OrderSlice {
                            direction,
                            offset: OffsetFlag::Close,
                            volume: take_close,
                        });
                        remaining -= take_close;
                    }
                }
            }

            if remaining > 0 {
                slices.push(OrderSlice {
                    direction,
                    offset: OffsetFlag::Open,
                    volume: remaining,
                });
            }

            Ok(slices)
        }
    }
}

fn split_shfe_close_only(
    direction: Direction,
    requested_volume: i32,
    pos: &PositionSummary,
    priority: AutoOffsetPriority,
) -> Result<Vec<OrderSlice>, CoreError> {
    let avail_y = pos.available_yesterday();
    let avail_t = pos.available_today();
    let total_closeable = (avail_y + avail_t).min(pos.available_volume());

    if requested_volume > total_closeable {
        return Err(CoreError::InsufficientPosition {
            instrument_id: pos.instrument_id.clone(),
            requested: requested_volume,
            available: total_closeable,
        });
    }

    let (first_flag, first_avail, second_flag, second_avail) = match priority {
        AutoOffsetPriority::CloseYesterdayFirst => (
            OffsetFlag::CloseYesterday,
            avail_y,
            OffsetFlag::CloseToday,
            avail_t,
        ),
        AutoOffsetPriority::CloseTodayFirst => (
            OffsetFlag::CloseToday,
            avail_t,
            OffsetFlag::CloseYesterday,
            avail_y,
        ),
    };

    let mut slices = Vec::new();
    let mut remaining = requested_volume;

    let take_first = remaining.min(first_avail);
    if take_first > 0 {
        slices.push(OrderSlice {
            direction,
            offset: first_flag,
            volume: take_first,
        });
        remaining -= take_first;
    }

    let take_second = remaining.min(second_avail);
    if take_second > 0 {
        slices.push(OrderSlice {
            direction,
            offset: second_flag,
            volume: take_second,
        });
    }

    Ok(slices)
}

/// Plan slices to close (flatten) the entire available volume of `position`.
/// Returns an empty `Vec` if `position.available_volume() == 0`.
pub fn plan_close_position(
    position: &PositionSummary,
    priority: AutoOffsetPriority,
) -> Vec<OrderSlice> {
    let avail = position.available_volume();
    if avail <= 0 {
        return Vec::new();
    }
    let close_dir = position.direction.opposite();
    if position.exchange.requires_today_yesterday_offset() {
        let avail_y = position.available_yesterday();
        let avail_t = position.available_today();
        let mut slices = Vec::new();
        let mut remaining = avail;

        let order = match priority {
            AutoOffsetPriority::CloseYesterdayFirst => [
                (OffsetFlag::CloseYesterday, avail_y),
                (OffsetFlag::CloseToday, avail_t),
            ],
            AutoOffsetPriority::CloseTodayFirst => [
                (OffsetFlag::CloseToday, avail_t),
                (OffsetFlag::CloseYesterday, avail_y),
            ],
        };

        for (flag, bucket) in order {
            let take = remaining.min(bucket);
            if take > 0 {
                slices.push(OrderSlice {
                    direction: close_dir,
                    offset: flag,
                    volume: take,
                });
                remaining -= take;
            }
        }
        slices
    } else {
        vec![OrderSlice {
            direction: close_dir,
            offset: OffsetFlag::Close,
            volume: avail,
        }]
    }
}

/// Plan slices to reverse (反手) an existing `position`: closes all available volume
/// and opens the same volume in the opposite direction.
pub fn plan_reverse_position(
    position: &PositionSummary,
    priority: AutoOffsetPriority,
) -> Vec<OrderSlice> {
    let avail = position.available_volume();
    if avail <= 0 {
        return Vec::new();
    }
    let mut slices = plan_close_position(position, priority);
    slices.push(OrderSlice {
        direction: position.direction.opposite(),
        offset: OffsetFlag::Open,
        volume: avail,
    });
    slices
}

/// Convenience helper combining [`resolve_order_price`] and [`plan_order_offsets`]
/// into a complete [`OrderPlan`].
#[allow(clippy::too_many_arguments)]
pub fn plan_order(
    instrument: &Instrument,
    tick: &Tick,
    direction: Direction,
    pricing_mode: PricingMode,
    slippage_ticks: i64,
    offset_intent: OffsetIntent,
    requested_volume: i32,
    opposite_position: Option<&PositionSummary>,
    max_order_volume: Option<i32>,
) -> Result<OrderPlan, CoreError> {
    let limit_price_ticks =
        resolve_order_price(pricing_mode, direction, slippage_ticks, instrument, tick)?;
    let slices = plan_order_offsets(
        &instrument.exchange,
        direction,
        offset_intent,
        requested_volume,
        opposite_position,
        max_order_volume,
    )?;
    Ok(OrderPlan {
        instrument_id: instrument.instrument_id.clone(),
        limit_price_ticks,
        slices,
    })
}
