use std::path::{Path, PathBuf};

use rapier_core::broker_xml::{BrokerConfig, BrokerServer};
use rapier_core::default_app_data_dir;

pub const SIM_BROKER_ID: &str = "SIM-9999";

/// Default project-local `broker.xml` relative path.
///
/// TODO(cloud-brokers): Replace this temporary local `broker.xml` with a self-hosted
/// Rapier Lab cloud service that generates and updates broker front configurations automatically.
pub const DEFAULT_LOCAL_BROKER_XML: &str = "assets/broker.xml";

fn bundled_resources_broker_xml(exe_path: &Path) -> Option<PathBuf> {
    let resources_dir = exe_path.parent()?.parent()?.join("Resources");
    for name in ["broker.xml", "brokers.xml"] {
        let p = resources_dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

/// Discover the default `broker.xml` / `brokers.xml` file on disk if present.
///
/// Priority:
/// 1. `RAPIER_BROKERS_XML` environment variable
/// 2. Project-local `assets/broker.xml` (CWD)
/// 3. Bundled app resources (`Contents/Resources/broker.xml` on macOS) or `assets/broker.xml` relative to executable
/// 4. OS app data directory (`broker.xml`, `brokers.xml`)
/// 5. OS user Downloads (`~/Downloads/broker.xml`, `~/Downloads/brokers.xml`)
///
/// TODO(cloud-brokers): Fetch/sync signed broker list from Rapier Lab cloud service and cache in app data dir.
pub fn default_brokers_xml_path() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("RAPIER_BROKERS_XML") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Some(p);
        }
    }

    let cwd_local = PathBuf::from(DEFAULT_LOCAL_BROKER_XML);
    if cwd_local.is_file() {
        return Some(cwd_local);
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(bundled) = bundled_resources_broker_xml(&exe) {
            return Some(bundled);
        }
        for ancestor in exe.ancestors().skip(1).take(5) {
            let candidate = ancestor.join(DEFAULT_LOCAL_BROKER_XML);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    if let Ok(app_dir) = default_app_data_dir() {
        for name in ["broker.xml", "brokers.xml"] {
            let p = app_dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }

    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let downloads = PathBuf::from(home).join("Downloads");
        for name in ["broker.xml", "brokers.xml"] {
            let p = downloads.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }

    None
}

/// Built-in offline simulation broker for immediate testing via `SimCtpGateway`.
pub fn builtin_simulation_broker() -> BrokerConfig {
    BrokerConfig {
        broker_id: SIM_BROKER_ID.to_owned(),
        broker_name: "Built-in Simulation (离线仿真撮合)".to_owned(),
        broker_ename: Some("Simulation".to_owned()),
        servers: vec![BrokerServer {
            name: "Local SimCtpGateway".to_owned(),
            trading_fronts: vec!["sim://127.0.0.1:41205".to_owned()],
            market_data_fronts: vec!["sim://127.0.0.1:41213".to_owned()],
        }],
    }
}

pub fn is_simulation_broker(broker: &BrokerConfig) -> bool {
    broker.broker_id == SIM_BROKER_ID
        || broker
            .servers
            .first()
            .and_then(|s| s.trading_fronts.first())
            .is_some_and(|addr| addr.starts_with("sim://"))
}

pub fn server_trading_front(broker: &BrokerConfig, server_idx: usize) -> &str {
    broker
        .servers
        .get(server_idx)
        .or_else(|| broker.servers.first())
        .and_then(|s| s.trading_fronts.first())
        .map(String::as_str)
        .unwrap_or("tcp://127.0.0.1:41205")
}

pub fn server_md_front(broker: &BrokerConfig, server_idx: usize) -> &str {
    broker
        .servers
        .get(server_idx)
        .or_else(|| broker.servers.first())
        .and_then(|s| s.market_data_fronts.first())
        .map(String::as_str)
        .unwrap_or("tcp://127.0.0.1:41213")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_bundled_resources_broker_xml() {
        let base =
            std::env::temp_dir().join(format!("rapier-desk-bundle-test-{}", std::process::id()));
        let macos_dir = base.join("Rapier Desk.app/Contents/MacOS");
        let resources_dir = base.join("Rapier Desk.app/Contents/Resources");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&macos_dir).unwrap();
        std::fs::create_dir_all(&resources_dir).unwrap();

        let exe = macos_dir.join("rapier-desk");
        let broker_xml = resources_dir.join("broker.xml");
        assert_eq!(bundled_resources_broker_xml(&exe), None);

        std::fs::write(&broker_xml, "<root/>").unwrap();
        assert_eq!(bundled_resources_broker_xml(&exe), Some(broker_xml));

        let _ = std::fs::remove_dir_all(&base);
    }
}
