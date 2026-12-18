use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::Event;
use serde::{Deserialize, Serialize};

/// A single broker server group parsed from a Q7-compatible `brokers.xml` file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrokerServerGroup {
    pub name: String,
    pub trading_fronts: Vec<String>,
    pub md_fronts: Vec<String>,
}

/// Broker definition (either Built-in Simulation Mode or loaded from `brokers.xml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrokerConfig {
    pub broker_id: String,
    pub broker_name: String,
    pub is_simulation: bool,
    pub servers: Vec<BrokerServerGroup>,
}

impl BrokerConfig {
    /// Built-in offline simulation broker for immediate testing without live CTP fronts.
    pub fn builtin_simulation() -> Self {
        Self {
            broker_id: "SIM-9999".to_owned(),
            broker_name: "Built-in Simulation (离线仿真撮合)".to_owned(),
            is_simulation: true,
            servers: vec![BrokerServerGroup {
                name: "Local Matching Engine".to_owned(),
                trading_fronts: vec!["sim://127.0.0.1:41205".to_owned()],
                md_fronts: vec!["sim://127.0.0.1:41213".to_owned()],
            }],
        }
    }

    pub fn primary_trading_front(&self) -> &str {
        self.servers
            .first()
            .and_then(|s| s.trading_fronts.first())
            .map(String::as_str)
            .unwrap_or("tcp://127.0.0.1:41205")
    }

    pub fn primary_md_front(&self) -> &str {
        self.servers
            .first()
            .and_then(|s| s.md_fronts.first())
            .map(String::as_str)
            .unwrap_or("tcp://127.0.0.1:41213")
    }
}

/// Parse a Q7-compatible `brokers.xml` file from disk.
pub fn parse_brokers_xml_file(path: &Path) -> Result<Vec<BrokerConfig>, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    parse_brokers_xml_str(&raw)
}

/// Parse Q7 `brokers.xml` content into a list of `BrokerConfig`.
///
/// Supports standard Q7 schema:
/// ```xml
/// <root>
///   <broker BrokerID="9999" BrokerName="SimNow">
///     <Servers>
///       <Server>
///         <Name>电信1</Name>
///         <Trading><item>tcp://180.168.146.187:10201</item></Trading>
///         <MarketData><item>tcp://180.168.146.187:10211</item></MarketData>
///       </Server>
///     </Servers>
///   </broker>
/// </root>
/// ```
pub fn parse_brokers_xml_str(xml: &str) -> Result<Vec<BrokerConfig>, String> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut brokers = Vec::new();
    let mut current_broker: Option<BrokerConfig> = None;
    let mut current_server: Option<BrokerServerGroup> = None;
    let mut in_trading = false;
    let mut in_md = false;
    let mut current_tag = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_lowercase();
                current_tag = tag.clone();
                match tag.as_str() {
                    "broker" => {
                        let mut broker_id = String::new();
                        let mut broker_name = String::new();
                        for attr in e.attributes().flatten() {
                            let key = String::from_utf8_lossy(attr.key.as_ref()).to_lowercase();
                            let val = String::from_utf8_lossy(&attr.value).into_owned();
                            if key == "brokerid" {
                                broker_id = val;
                            } else if key == "brokername" || key == "name" {
                                broker_name = val;
                            }
                        }
                        if broker_name.is_empty() {
                            broker_name = format!("Broker {broker_id}");
                        }
                        current_broker = Some(BrokerConfig {
                            broker_id,
                            broker_name,
                            is_simulation: false,
                            servers: Vec::new(),
                        });
                    }
                    "server" => {
                        current_server = Some(BrokerServerGroup {
                            name: "Default".to_owned(),
                            trading_fronts: Vec::new(),
                            md_fronts: Vec::new(),
                        });
                    }
                    "trading" => in_trading = true,
                    "marketdata" => in_md = true,
                    _ => {}
                }
            }
            Ok(Event::Text(e)) => {
                let text = e
                    .unescape()
                    .map(|s| s.trim().to_owned())
                    .unwrap_or_default();
                if text.is_empty() {
                    continue;
                }
                if let Some(server) = current_server.as_mut() {
                    if current_tag == "name" && !in_trading && !in_md {
                        server.name = text;
                    } else if current_tag == "item" {
                        let normalized = if text.starts_with("tcp://") {
                            text
                        } else {
                            format!("tcp://{text}")
                        };
                        if in_trading {
                            server.trading_fronts.push(normalized);
                        } else if in_md {
                            server.md_fronts.push(normalized);
                        }
                    }
                }
            }
            Ok(Event::End(e)) => {
                let tag = String::from_utf8_lossy(e.name().as_ref()).to_lowercase();
                match tag.as_str() {
                    "trading" => in_trading = false,
                    "marketdata" => in_md = false,
                    "server" => {
                        if let (Some(broker), Some(server)) =
                            (current_broker.as_mut(), current_server.take())
                        {
                            broker.servers.push(server);
                        }
                    }
                    "broker" => {
                        if let Some(broker) = current_broker.take()
                            && !broker.broker_id.is_empty()
                        {
                            brokers.push(broker);
                        }
                    }
                    _ => {}
                }
                current_tag.clear();
            }
            Ok(Event::Eof) => break,
            Err(err) => return Err(format!("XML parse error: {err}")),
            _ => {}
        }
    }

    if brokers.is_empty() {
        return Err("No valid <broker> entries found in XML".to_owned());
    }
    Ok(brokers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_q7_brokers_xml_schema() {
        let sample = r#"
        <root>
            <broker BrokerID="9999" BrokerName="Example Futures">
                <Servers>
                    <Server>
                        <Name>Primary</Name>
                        <Trading>
                            <item>tcp://127.0.0.1:10201</item>
                            <item>127.0.0.1:10202</item>
                        </Trading>
                        <MarketData>
                            <item>tcp://127.0.0.1:10211</item>
                        </MarketData>
                    </Server>
                </Servers>
            </broker>
        </root>
        "#;

        let brokers = parse_brokers_xml_str(sample).expect("should parse valid Q7 XML");
        assert_eq!(brokers.len(), 1);
        assert_eq!(brokers[0].broker_id, "9999");
        assert_eq!(brokers[0].broker_name, "Example Futures");
        assert!(!brokers[0].is_simulation);
        assert_eq!(brokers[0].servers.len(), 1);
        assert_eq!(
            brokers[0].servers[0].trading_fronts,
            vec!["tcp://127.0.0.1:10201", "tcp://127.0.0.1:10202"]
        );
        assert_eq!(
            brokers[0].servers[0].md_fronts,
            vec!["tcp://127.0.0.1:10211"]
        );
    }
}
