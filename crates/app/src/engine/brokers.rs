use rapier_core::broker_xml::{BrokerConfig, BrokerServer};

pub const SIM_BROKER_ID: &str = "SIM-9999";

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

pub fn primary_trading_front(broker: &BrokerConfig) -> &str {
    broker
        .servers
        .first()
        .and_then(|s| s.trading_fronts.first())
        .map(String::as_str)
        .unwrap_or("tcp://127.0.0.1:41205")
}

pub fn primary_md_front(broker: &BrokerConfig) -> &str {
    broker
        .servers
        .first()
        .and_then(|s| s.market_data_fronts.first())
        .map(String::as_str)
        .unwrap_or("tcp://127.0.0.1:41213")
}
