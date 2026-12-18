use std::fs;
use std::path::Path;

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde::{Deserialize, Serialize};

use crate::error::CoreError;

/// A single front server group inside a Q7 `brokers.xml` entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrokerServer {
    pub name: String,
    pub trading_fronts: Vec<String>,
    pub market_data_fronts: Vec<String>,
}

/// Broker configuration parsed from a user-supplied Q7-compatible `brokers.xml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrokerConfig {
    pub broker_id: String,
    pub broker_name: String,
    pub broker_ename: Option<String>,
    pub servers: Vec<BrokerServer>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveSection {
    None,
    Trading,
    MarketData,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveField {
    None,
    ServerName,
    FrontItem,
    BrokerId,
    BrokerName,
    BrokerEName,
}

/// Parse a UTF-8 Q7-compatible `brokers.xml` string into a list of [`BrokerConfig`]s.
///
/// Supports standard Q7 `<broker BrokerID="..." BrokerName="...">` with nested
/// `<Servers><Server><Name>...</Name><Trading><item>...</item></Trading><MarketData><item>...</item></MarketData></Server></Servers>`
/// as well as case-insensitive tag names and bare `host:port` addresses (normalized to `tcp://host:port`).
pub fn parse_brokers_xml(xml: &str) -> Result<Vec<BrokerConfig>, CoreError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);

    let mut brokers: Vec<BrokerConfig> = Vec::new();
    let mut current_broker: Option<BrokerConfig> = None;
    let mut current_server: Option<BrokerServer> = None;
    let mut section = ActiveSection::None;
    let mut field = ActiveField::None;
    let mut text_buf = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let tag = local_tag_lower(e);
                text_buf.clear();
                match tag.as_str() {
                    "broker" => {
                        let mut cfg = BrokerConfig::default();
                        extract_broker_attrs(e, &mut cfg)?;
                        current_broker = Some(cfg);
                    }
                    "server" if current_broker.is_some() => {
                        current_server = Some(BrokerServer::default());
                        section = ActiveSection::None;
                    }
                    "name" if current_server.is_some() => {
                        field = ActiveField::ServerName;
                    }
                    "trading" if current_server.is_some() => {
                        section = ActiveSection::Trading;
                    }
                    "marketdata" if current_server.is_some() => {
                        section = ActiveSection::MarketData;
                    }
                    "item" if current_server.is_some() && section != ActiveSection::None => {
                        field = ActiveField::FrontItem;
                    }
                    "brokerid" if current_broker.is_some() && current_server.is_none() => {
                        field = ActiveField::BrokerId;
                    }
                    "brokername" if current_broker.is_some() && current_server.is_none() => {
                        field = ActiveField::BrokerName;
                    }
                    "brokerename" if current_broker.is_some() && current_server.is_none() => {
                        field = ActiveField::BrokerEName;
                    }
                    _ => {}
                }
            }
            Ok(Event::Empty(ref e)) => {
                let tag = local_tag_lower(e);
                if tag == "broker" {
                    let mut cfg = BrokerConfig::default();
                    extract_broker_attrs(e, &mut cfg)?;
                    if !cfg.broker_id.is_empty() {
                        brokers.push(cfg);
                    }
                }
            }
            Ok(Event::Text(e)) => {
                if field != ActiveField::None {
                    let decoded = e
                        .unescape()
                        .map_err(|err| CoreError::BrokerXmlParse(err.to_string()))?;
                    text_buf.push_str(decoded.as_ref());
                }
            }
            Ok(Event::CData(e)) => {
                if field != ActiveField::None {
                    let decoded = std::str::from_utf8(e.as_ref())
                        .map_err(|err| CoreError::BrokerXmlParse(err.to_string()))?;
                    text_buf.push_str(decoded);
                }
            }
            Ok(Event::End(ref e)) => {
                let tag = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
                let value = text_buf.trim().to_owned();

                match tag.as_str() {
                    "name" if field == ActiveField::ServerName => {
                        if let Some(srv) = current_server.as_mut() {
                            srv.name = value;
                        }
                        field = ActiveField::None;
                    }
                    "item" if field == ActiveField::FrontItem => {
                        if !value.is_empty()
                            && let Some(srv) = current_server.as_mut()
                        {
                            let normalized = normalize_front_address(&value);
                            match section {
                                ActiveSection::Trading => srv.trading_fronts.push(normalized),
                                ActiveSection::MarketData => {
                                    srv.market_data_fronts.push(normalized)
                                }
                                ActiveSection::None => {}
                            }
                        }
                        field = ActiveField::None;
                    }
                    "brokerid" if field == ActiveField::BrokerId => {
                        if let Some(b) = current_broker.as_mut()
                            && b.broker_id.is_empty()
                        {
                            b.broker_id = value;
                        }
                        field = ActiveField::None;
                    }
                    "brokername" if field == ActiveField::BrokerName => {
                        if let Some(b) = current_broker.as_mut()
                            && b.broker_name.is_empty()
                        {
                            b.broker_name = value;
                        }
                        field = ActiveField::None;
                    }
                    "brokerename" if field == ActiveField::BrokerEName => {
                        if let Some(b) = current_broker.as_mut()
                            && b.broker_ename.is_none()
                            && !value.is_empty()
                        {
                            b.broker_ename = Some(value);
                        }
                        field = ActiveField::None;
                    }
                    "trading" | "marketdata" => {
                        section = ActiveSection::None;
                        field = ActiveField::None;
                    }
                    "server" => {
                        if let (Some(broker), Some(server)) =
                            (current_broker.as_mut(), current_server.take())
                            && (!server.trading_fronts.is_empty()
                                || !server.market_data_fronts.is_empty())
                        {
                            broker.servers.push(server);
                        }
                        section = ActiveSection::None;
                        field = ActiveField::None;
                    }
                    "broker" => {
                        if let Some(mut broker) = current_broker.take() {
                            if broker.broker_name.is_empty() {
                                broker.broker_name = broker.broker_id.clone();
                            }
                            if !broker.broker_id.is_empty() {
                                brokers.push(broker);
                            }
                        }
                        current_server = None;
                        section = ActiveSection::None;
                        field = ActiveField::None;
                    }
                    _ => {}
                }
                text_buf.clear();
            }
            Ok(Event::Eof) => break,
            Err(err) => {
                return Err(CoreError::BrokerXmlParse(format!(
                    "XML error at byte {}: {err}",
                    reader.error_position()
                )));
            }
            _ => {}
        }
    }

    Ok(brokers)
}

/// Decode raw XML bytes to UTF-8, supporting UTF-8 (with optional BOM) as well as
/// GB2312 / GBK / GB18030 files commonly distributed by Chinese futures brokers (Q7 schema).
pub fn parse_brokers_xml_bytes(raw: &[u8]) -> Result<Vec<BrokerConfig>, CoreError> {
    let bytes = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
    let header_len = bytes.len().min(256);
    let header_ascii = String::from_utf8_lossy(&bytes[..header_len]).to_ascii_lowercase();
    let declared_gb = header_ascii.contains("encoding=\"gb")
        || header_ascii.contains("encoding='gb");

    if !declared_gb && let Ok(utf8) = std::str::from_utf8(bytes) {
        return parse_brokers_xml(utf8);
    }

    let (decoded, _, _) = encoding_rs::GB18030.decode(bytes);
    parse_brokers_xml(decoded.as_ref())
}

/// Read and parse a `brokers.xml` file from disk (UTF-8 or GB2312/GBK/GB18030).
pub fn parse_brokers_xml_file(path: &Path) -> Result<Vec<BrokerConfig>, CoreError> {
    let raw = fs::read(path)?;
    parse_brokers_xml_bytes(&raw)
}

fn local_tag_lower(e: &BytesStart<'_>) -> String {
    String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase()
}

fn extract_broker_attrs(e: &BytesStart<'_>, cfg: &mut BrokerConfig) -> Result<(), CoreError> {
    for attr in e.attributes() {
        let attr = attr.map_err(|err| CoreError::BrokerXmlParse(err.to_string()))?;
        let key = String::from_utf8_lossy(attr.key.local_name().as_ref()).to_ascii_lowercase();
        let val = attr
            .unescape_value()
            .map_err(|err| CoreError::BrokerXmlParse(err.to_string()))?
            .trim()
            .to_owned();
        match key.as_str() {
            "brokerid" => cfg.broker_id = val,
            "brokername" => cfg.broker_name = val,
            "brokerename" if !val.is_empty() => cfg.broker_ename = Some(val),
            _ => {}
        }
    }
    Ok(())
}

/// Normalize a CTP front address: if it lacks a scheme (`tcp://`, `ssl://`, etc.),
/// prepend `tcp://`.
pub fn normalize_front_address(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("tcp://{trimmed}")
    }
}
