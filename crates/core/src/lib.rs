//! Core domain models and financial primitives for Rapier Desk.
//!
//! This crate is strictly UI- and FFI-agnostic: all strings are UTF-8 and all
//! trading timestamps are anchored to `Asia/Shanghai` (`+08:00`).

pub mod model;
pub mod types;

pub use model::{AccountSnapshot, Instrument, Order, PositionDetail, PositionSummary, Tick};
pub use types::{ASIA_SHANGHAI, Direction, Exchange, OffsetFlag, PriceTicks, round_to_tick};
