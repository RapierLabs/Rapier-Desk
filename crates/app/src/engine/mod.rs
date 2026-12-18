pub mod brokers;
pub mod rate_limiter;
pub mod sim;
pub mod state;
pub mod types;

use std::path::Path;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TrySendError, bounded};

use crate::engine::brokers::{BrokerConfig, parse_brokers_xml_file};
use crate::engine::rate_limiter::QueryRateLimiter;
use crate::engine::sim::SimDriver;
use crate::engine::state::EngineState;
use crate::engine::types::{EngineCommand, NoticeLevel, SessionPhase, UiSnapshot};

/// Fixed UI snapshot flush cadence (25ms = 40Hz, strictly within the 16ms-33ms spec).
const UI_FLUSH_INTERVAL: Duration = Duration::from_millis(25);
/// Simulation market data tick cadence (180ms for lively, readable terminal updates).
const SIM_TICK_INTERVAL: Duration = Duration::from_millis(180);

/// Spawn the dedicated background trading engine thread.
///
/// Communicates with the GPUI main thread strictly via bounded `crossbeam-channel`s:
/// - `cmd_tx` (UI -> Engine): bounded(256)
/// - `snap_rx` (Engine -> UI): bounded(4), latest-wins coalescing so UI never backs up
pub fn spawn_engine(initial_brokers_xml: Option<String>) -> (Sender<EngineCommand>, Receiver<UiSnapshot>) {
    let (cmd_tx, cmd_rx) = bounded::<EngineCommand>(256);
    let (snap_tx, snap_rx) = bounded::<UiSnapshot>(4);

    std::thread::Builder::new()
        .name("rapier-engine".to_owned())
        .spawn(move || {
            run_engine_loop(cmd_rx, snap_tx, initial_brokers_xml);
        })
        .expect("failed to spawn rapier-engine thread");

    (cmd_tx, snap_rx)
}

fn push_snapshot_latest(tx: &Sender<UiSnapshot>, rx_drop_guard: &mut Option<UiSnapshot>, snap: UiSnapshot) {
    match tx.try_send(snap) {
        Ok(()) => {}
        Err(TrySendError::Full(unsent)) => {
            // Channel is full because UI hasn't drained yet; keep latest for next tick.
            *rx_drop_guard = Some(unsent);
        }
        Err(TrySendError::Disconnected(_)) => {}
    }
}

fn run_engine_loop(
    cmd_rx: Receiver<EngineCommand>,
    snap_tx: Sender<UiSnapshot>,
    initial_brokers_xml: Option<String>,
) {
    tracing::info!("Background trading engine thread started");

    let mut state = EngineState::new();
    let mut sim = SimDriver::new();
    let mut _query_limiter = QueryRateLimiter::sfit_default();
    let mut deferred_snap: Option<UiSnapshot> = None;

    if let Some(path_str) = initial_brokers_xml
        && !path_str.trim().is_empty()
        && let Ok(parsed) = parse_brokers_xml_file(Path::new(&path_str))
    {
        state.brokers = vec![BrokerConfig::builtin_simulation()];
        state.brokers.extend(parsed);
    }

    // Push initial snapshot immediately.
    let init_snap = state.build_snapshot();
    push_snapshot_latest(&snap_tx, &mut deferred_snap, init_snap);

    let mut last_flush = Instant::now();
    let mut last_sim_tick = Instant::now();

    loop {
        let next_flush_in = UI_FLUSH_INTERVAL.saturating_sub(last_flush.elapsed());
        let wait_timeout = next_flush_in.min(Duration::from_millis(10));

        match cmd_rx.recv_timeout(wait_timeout) {
            Ok(cmd) => {
                if !handle_command(&mut state, &mut sim, cmd) {
                    break;
                }
                // Drain any additional queued commands non-blockingly before flushing.
                while let Ok(more_cmd) = cmd_rx.try_recv() {
                    if !handle_command(&mut state, &mut sim, more_cmd) {
                        tracing::info!("Background trading engine thread stopped");
                        return;
                    }
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => break,
        }

        // Advance simulation market data ticks on background thread.
        if state.phase.is_ready()
            && state.account.is_simulation
            && last_sim_tick.elapsed() >= SIM_TICK_INTERVAL
        {
            sim.step_market(&mut state);
            last_sim_tick = Instant::now();
        }

        // Flush coalesced dirty state to UI on fixed 25ms cadence.
        if last_flush.elapsed() >= UI_FLUSH_INTERVAL {
            if state.dirty {
                let snap = state.build_snapshot();
                deferred_snap = None;
                push_snapshot_latest(&snap_tx, &mut deferred_snap, snap);
            } else if let Some(unsent) = deferred_snap.take() {
                push_snapshot_latest(&snap_tx, &mut deferred_snap, unsent);
            }
            last_flush = Instant::now();
        }
    }

    tracing::info!("Background trading engine thread stopped");
}

fn handle_command(state: &mut EngineState, sim: &mut SimDriver, cmd: EngineCommand) -> bool {
    match cmd {
        EngineCommand::Login(req) => {
            sim.handle_login(state, req);
        }
        EngineCommand::SubmitPasswordChange {
            old_password,
            new_password,
        } => {
            sim.handle_password_change(state, &old_password, &new_password);
        }
        EngineCommand::ConfirmSettlement => {
            sim.handle_confirm_settlement(state);
        }
        EngineCommand::Disconnect => {
            state.phase = SessionPhase::Disconnected;
            state.account.md_connected = false;
            state.account.td_connected = false;
            state.push_notice(NoticeLevel::Info, "Disconnected from trading session");
        }
        EngineCommand::SubmitOrder(req) => {
            sim.handle_submit_order(state, req);
        }
        EngineCommand::CancelOrder { order_ref } => {
            sim.handle_cancel_order(state, &order_ref);
        }
        EngineCommand::CancelByContract { instrument_id } => {
            sim.handle_cancel_by_contract(state, &instrument_id);
        }
        EngineCommand::CancelAll => {
            sim.handle_cancel_all(state);
        }
        EngineCommand::ReversePosition {
            instrument_id,
            direction,
            auto_priority,
        } => {
            sim.handle_reverse_position(state, &instrument_id, direction, auto_priority);
        }
        EngineCommand::CloseAllPositions { auto_priority } => {
            sim.handle_close_all(state, auto_priority);
        }
        EngineCommand::LoadBrokersXml { path } => match parse_brokers_xml_file(Path::new(&path)) {
            Ok(parsed) => {
                let count = parsed.len();
                state.brokers = vec![BrokerConfig::builtin_simulation()];
                state.brokers.extend(parsed);
                state.push_notice(
                    NoticeLevel::Success,
                    format!("Loaded {count} broker(s) from {path}"),
                );
            }
            Err(err) => {
                state.push_notice(NoticeLevel::Error, err);
            }
        },
        EngineCommand::Shutdown => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::types::{
        AutoClosePriority, LoginRequest, OffsetMode, OrderInsertRequest, PricingMode,
    };
    use rapier_core::Direction;

    #[test]
    fn sim_lifecycle_login_settlement_order_and_cancel() {
        let mut state = EngineState::new();
        let mut sim = SimDriver::new();

        sim.handle_login(
            &mut state,
            LoginRequest {
                broker: BrokerConfig::builtin_simulation(),
                user_id: "88001234".to_owned(),
                password: "password123".to_owned(),
                app_id: "simnow_client_test".to_owned(),
                auth_code: "0000000000000000".to_owned(),
                simulate_password_change: false,
            },
        );
        assert!(matches!(state.phase, SessionPhase::SettlementPending { .. }));

        // Order before settlement confirmation must be rejected.
        sim.handle_submit_order(
            &mut state,
            OrderInsertRequest {
                client_token: 1,
                instrument_id: "rb2505".to_owned(),
                direction: Direction::Buy,
                offset_mode: OffsetMode::Open,
                auto_priority: AutoClosePriority::CloseYesterdayFirst,
                pricing_mode: PricingMode::Counterparty,
                limit_price: None,
                slippage_ticks: 0,
                volume: 1,
                max_order_volume: 50,
            },
        );
        assert!(state.orders.is_empty());

        // Confirm settlement -> Ready with seeded instruments & positions.
        sim.handle_confirm_settlement(&mut state);
        assert!(state.phase.is_ready());
        assert!(!state.quotes.is_empty());
        assert!(!state.position_details.is_empty());

        // Submit a Counterparty Buy order -> should fill immediately.
        let trades_before = state.trades.len();
        sim.handle_submit_order(
            &mut state,
            OrderInsertRequest {
                client_token: 2,
                instrument_id: "rb2505".to_owned(),
                direction: Direction::Buy,
                offset_mode: OffsetMode::Open,
                auto_priority: AutoClosePriority::CloseYesterdayFirst,
                pricing_mode: PricingMode::Counterparty,
                limit_price: None,
                slippage_ticks: 0,
                volume: 2,
                max_order_volume: 50,
            },
        );
        assert_eq!(state.trades.len(), trades_before + 1);

        // Max-volume guardrail rejects oversized order.
        let trades_after_valid = state.trades.len();
        sim.handle_submit_order(
            &mut state,
            OrderInsertRequest {
                client_token: 3,
                instrument_id: "rb2505".to_owned(),
                direction: Direction::Buy,
                offset_mode: OffsetMode::Open,
                auto_priority: AutoClosePriority::CloseYesterdayFirst,
                pricing_mode: PricingMode::Counterparty,
                limit_price: None,
                slippage_ticks: 0,
                volume: 100,
                max_order_volume: 50,
            },
        );
        assert_eq!(state.trades.len(), trades_after_valid);
    }
}
