use crossbeam_channel::{Receiver, Sender, bounded};
use rapier_core::{AccountSnapshot, Tick};

/// Commands sent from the UI thread to the background trading engine.
#[derive(Debug)]
pub enum EngineCommand {
    Shutdown,
}

/// Coalesced state snapshots pushed from the background engine to the UI thread.
#[allow(dead_code)]
#[derive(Debug, Default)]
pub struct UiSnapshot {
    pub account: AccountSnapshot,
    pub ticks: Vec<Tick>,
}

/// Spawn the background engine thread with bounded channels separating UI from I/O.
pub fn spawn_engine() -> (Sender<EngineCommand>, Receiver<UiSnapshot>) {
    let (cmd_tx, cmd_rx) = bounded::<EngineCommand>(256);
    let (snap_tx, snap_rx) = bounded::<UiSnapshot>(16);

    std::thread::Builder::new()
        .name("rapier-engine".to_owned())
        .spawn(move || {
            tracing::debug!("background engine thread started");
            while let Ok(cmd) = cmd_rx.recv() {
                match cmd {
                    EngineCommand::Shutdown => break,
                }
            }
            drop(snap_tx);
            tracing::debug!("background engine thread stopped");
        })
        .expect("failed to spawn engine thread");

    (cmd_tx, snap_rx)
}
