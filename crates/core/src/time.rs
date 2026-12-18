use std::fmt;

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::types::ASIA_SHANGHAI;

/// Validated CTP trading day (`YYYYMMDD`).
///
/// **Important**: Never conflate calendar day (`ActionDay` / host local date) with `TradingDay`.
/// During China futures night sessions (21:00–02:30 `Asia/Shanghai`), the calendar day is
/// Friday night or Saturday morning while `TradingDay` is already the next business day (Monday).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TradingDay(String);

impl TradingDay {
    /// Parse and validate a `YYYYMMDD` trading day string.
    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        let trimmed = raw.trim();
        if trimmed.len() != 8 || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return Err(CoreError::InvalidTradingDay(raw.to_owned()));
        }
        NaiveDate::parse_from_str(trimmed, "%Y%m%d")
            .map_err(|_| CoreError::InvalidTradingDay(raw.to_owned()))?;
        Ok(Self(trimmed.to_owned()))
    }

    /// Construct from a `NaiveDate`.
    pub fn from_naive_date(date: NaiveDate) -> Self {
        Self(date.format("%Y%m%d").to_string())
    }

    /// Borrow as `YYYYMMDD` string slice.
    #[inline]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Convert to `NaiveDate`.
    pub fn naive_date(&self) -> NaiveDate {
        NaiveDate::parse_from_str(&self.0, "%Y%m%d")
            .expect("TradingDay is always validated YYYYMMDD")
    }
}

impl fmt::Display for TradingDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Current wall-clock time explicitly anchored to `Asia/Shanghai` (`+08:00`).
pub fn shanghai_now() -> DateTime<Tz> {
    Utc::now().with_timezone(&ASIA_SHANGHAI)
}

/// Convert a UTC timestamp to `Asia/Shanghai` (`+08:00`).
pub fn to_shanghai(utc: DateTime<Utc>) -> DateTime<Tz> {
    utc.with_timezone(&ASIA_SHANGHAI)
}

/// Format an `Asia/Shanghai` timestamp as `HH:MM:SS` for the terminal clock strip.
pub fn format_shanghai_clock(dt: DateTime<Tz>) -> String {
    dt.with_timezone(&ASIA_SHANGHAI)
        .format("%H:%M:%S")
        .to_string()
}

/// Parse a CTP tick/order calendar date (`action_day`: `YYYYMMDD`), `update_time` (`HH:MM:SS`),
/// and `update_millisec` (`0..=999`) into a timezone-aware `Asia/Shanghai` timestamp.
///
/// Notice this takes `action_day` (the calendar date of the event), **not** `trading_day`,
/// so night-session ticks (e.g. Friday 21:05:00 with Monday's `TradingDay`) preserve their
/// exact wall-clock instant in `+08:00`.
pub fn parse_ctp_shanghai_datetime(
    action_day: &str,
    update_time: &str,
    update_millisec: i32,
) -> Result<DateTime<Tz>, CoreError> {
    if !(0..=999).contains(&update_millisec) {
        return Err(CoreError::InvalidSessionTime(format!(
            "update_millisec out of range 0..=999: {update_millisec}"
        )));
    }

    let date = NaiveDate::parse_from_str(action_day.trim(), "%Y%m%d").map_err(|_| {
        CoreError::InvalidSessionTime(format!("invalid action_day '{action_day}'"))
    })?;
    let base_time = NaiveTime::parse_from_str(update_time.trim(), "%H:%M:%S").map_err(|_| {
        CoreError::InvalidSessionTime(format!("invalid update_time '{update_time}'"))
    })?;
    let time_with_ms = base_time
        + chrono::Duration::milliseconds(i64::from(update_millisec));
    let naive_dt = NaiveDateTime::new(date, time_with_ms);

    ASIA_SHANGHAI
        .from_local_datetime(&naive_dt)
        .single()
        .ok_or_else(|| {
            CoreError::InvalidSessionTime(format!(
                "ambiguous or invalid Asia/Shanghai datetime: {action_day} {update_time}.{update_millisec:03}"
            ))
        })
}

/// Returns `true` if `time` (in `Asia/Shanghai`) falls in the Chinese futures night session
/// window (`21:00:00..=23:59:59` or `00:00:00..03:00:00`).
pub fn is_night_session(time: NaiveTime) -> bool {
    let night_start = NaiveTime::from_hms_opt(21, 0, 0).expect("valid time");
    let night_end = NaiveTime::from_hms_opt(3, 0, 0).expect("valid time");
    time >= night_start || time < night_end
}

/// Determine whether a position opened on `open_date` (`YYYYMMDD`) belongs to today's
/// trading session (`trading_day`: `YYYYMMDD`), rather than comparing against host OS date.
pub fn is_today_position(open_date: &str, trading_day: &str) -> bool {
    let o = open_date.trim();
    let t = trading_day.trim();
    !o.is_empty() && !t.is_empty() && o == t
}
