use std::path::PathBuf;

use rapier_core::default_app_data_dir;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Holds the non-blocking log writer guard for the lifetime of the process.
pub struct LogGuard {
    _file_guard: Option<WorkerGuard>,
    pub log_dir: PathBuf,
}

/// Initialize asynchronous structured logging via `tracing` + `tracing-appender`.
/// Writes daily-rotated logs to `<app_data_dir>/logs/rapier-desk.log` as well as stderr.
pub fn init_logging() -> LogGuard {
    let base_dir =
        default_app_data_dir().unwrap_or_else(|_| std::env::temp_dir().join("rapier-desk"));
    let log_dir = base_dir.join("logs");
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        EnvFilter::new("rapier_desk=info,rapier_core=info,rapier_ctp_bridge=info,warn")
    });

    let stderr_layer = tracing_subscriber::fmt::layer()
        .with_target(true)
        .with_writer(std::io::stderr);

    let file_guard = if std::fs::create_dir_all(&log_dir).is_ok() {
        let file_appender = tracing_appender::rolling::daily(&log_dir, "rapier-desk.log");
        let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
        let file_layer = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_target(true)
            .with_writer(non_blocking);

        let _ = tracing_subscriber::registry()
            .with(env_filter)
            .with(stderr_layer)
            .with(file_layer)
            .try_init();

        Some(guard)
    } else {
        let _ = tracing_subscriber::registry()
            .with(env_filter)
            .with(stderr_layer)
            .try_init();
        None
    };

    LogGuard {
        _file_guard: file_guard,
        log_dir,
    }
}
