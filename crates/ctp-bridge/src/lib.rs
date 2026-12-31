//! In-process SFIT CTP FFI bridge for Rapier Desk.
//!
//! All platform-specific CTP libraries, C++ shims, `catch_unwind` callback guards,
//! outbound query rate limiting, and GBK/GB18030 -> UTF-8 conversions are strictly
//! isolated inside this crate.

pub mod encoding;
pub mod error;
pub mod events;
pub mod ffi;
pub mod gateway;
pub mod native;
pub mod rate_limit;
pub mod sim;
pub mod types;

pub use encoding::{gbk_bytes_to_utf8, sanitize_ctp_double};
pub use error::BridgeError;
pub use events::{
    CtpErrorInfo, CtpEvent, DepthMarketData, InstrumentInfo, InvestorPositionDetailInfo,
    InvestorPositionInfo, LoginInfo, OrderInfo, TradeInfo, TradingAccountInfo,
};
pub use gateway::CtpGateway;
pub use native::NativeCtpGateway;
pub use rate_limit::QueryRateLimiter;
pub use sim::{SimConfig, SimCtpGateway};
pub use types::{
    AuthenticateRequest, CtpApiSource, CtpConnectionConfig, CtpDirection, CtpHedgeFlag,
    CtpOffsetFlag, CtpOrderPriceType, CtpOrderStatus, CtpPosiDirection, CtpPositionDate,
    CtpResumeType, LoginRequest, OrderActionRequest, OrderInsertRequest, PasswordUpdateRequest,
    QueryFilter,
};

/// Version strings reported by the linked SFIT CTP Trader & Market Data SDKs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CtpApiVersions {
    pub trader: String,
    pub md: String,
}

/// Query the native CTP libraries for their compiled API version strings.
pub fn api_versions() -> CtpApiVersions {
    CtpApiVersions {
        trader: ffi::trader_api_version(),
        md: ffi::md_api_version(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain_events(gw: &dyn CtpGateway) -> Vec<CtpEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = gw.events().try_recv() {
            out.push(ev);
        }
        out
    }

    #[test]
    fn links_and_reports_ctp_api_versions() {
        let versions = api_versions();
        assert!(
            !versions.trader.is_empty(),
            "trader API version should not be empty"
        );
        assert!(
            !versions.md.is_empty(),
            "md API version should not be empty"
        );
    }

    #[test]
    fn native_gateway_rejects_requests_before_connect() {
        let gw = NativeCtpGateway::new(CtpConnectionConfig::default());
        assert!(matches!(
            gw.query_trading_account(),
            Err(BridgeError::NotConnected)
        ));
        assert!(matches!(
            gw.insert_order(&OrderInsertRequest {
                instrument_id: "rb2510".to_string(),
                exchange_id: "SHFE".to_string(),
                order_ref: "1".to_string(),
                direction: CtpDirection::Buy,
                offset_flag: CtpOffsetFlag::Open,
                hedge_flag: CtpHedgeFlag::Speculation,
                order_price_type: CtpOrderPriceType::LimitPrice,
                limit_price: 3450.0,
                volume: 1,
            }),
            Err(BridgeError::NotConnected)
        ));
    }

    #[test]
    fn sim_gateway_full_trading_lifecycle() {
        let gw = SimCtpGateway::new(SimConfig::default());

        // 1. Connect
        gw.connect().unwrap();
        let evs = drain_events(&gw);
        assert!(evs.contains(&CtpEvent::TraderFrontConnected));
        assert!(evs.contains(&CtpEvent::MdFrontConnected));

        // 2. Authenticate & Login (Trader + MD)
        gw.authenticate(&AuthenticateRequest {
            broker_id: "9999".into(),
            user_id: "sim_trader".into(),
            app_id: "rapier_desk".into(),
            auth_code: "0000000000000000".into(),
            user_product_info: "RapierDesk".into(),
        })
        .unwrap();
        gw.login_trader(&LoginRequest {
            broker_id: "9999".into(),
            user_id: "sim_trader".into(),
            password: "sim".into(),
            user_product_info: "RapierDesk".into(),
        })
        .unwrap();
        gw.login_md(&LoginRequest {
            broker_id: "9999".into(),
            user_id: "sim_trader".into(),
            password: "sim".into(),
            user_product_info: "RapierDesk".into(),
        })
        .unwrap();

        let evs = drain_events(&gw);
        assert!(
            evs.iter()
                .any(|e| matches!(e, CtpEvent::RspAuthenticate { error: None, .. }))
        );
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RspTraderLogin {
                data: Some(_),
                error: None,
                ..
            }
        )));
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RspMdLogin {
                data: Some(_),
                error: None,
                ..
            }
        )));

        // 3. Order entry blocked until settlement is confirmed
        let buy_open = OrderInsertRequest {
            instrument_id: "rb2510".into(),
            exchange_id: "SHFE".into(),
            order_ref: "1".into(),
            direction: CtpDirection::Buy,
            offset_flag: CtpOffsetFlag::Open,
            hedge_flag: CtpHedgeFlag::Speculation,
            order_price_type: CtpOrderPriceType::LimitPrice,
            limit_price: 3450.0,
            volume: 2,
        };
        assert!(matches!(
            gw.insert_order(&buy_open),
            Err(BridgeError::SettlementNotConfirmed)
        ));

        // 4. Query & confirm settlement
        gw.query_settlement_info(None).unwrap();
        gw.confirm_settlement_info().unwrap();
        let evs = drain_events(&gw);
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RspQrySettlementInfo { content, is_last: true, error: None, .. }
            if content.contains("交易结算单")
        )));
        assert!(
            evs.iter()
                .any(|e| matches!(e, CtpEvent::RspSettlementInfoConfirm { error: None, .. }))
        );

        // 5. Sync instruments
        gw.query_instruments(&QueryFilter::default()).unwrap();
        let evs = drain_events(&gw);
        let instruments: Vec<_> = evs
            .iter()
            .filter_map(|e| match e {
                CtpEvent::RspQryInstrument { data: Some(i), .. } => Some(i),
                _ => None,
            })
            .collect();
        assert!(instruments.len() >= 9);
        assert!(instruments.iter().any(|i| i.instrument_id == "rb2510"));

        // 6. Subscribe market data & step ticks
        gw.subscribe_market_data(&["rb2510".into(), "IF2506".into()])
            .unwrap();
        let evs = drain_events(&gw);
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RtnDepthMarketData(t) if t.instrument_id == "rb2510" && t.bid_prices[0] > 0.0
        )));

        assert!(gw.step_ticks().unwrap() >= 2);
        let _ = drain_events(&gw);

        // 7. Set deterministic price, insert marketable Buy Open, verify fill + position + account
        gw.set_market_price("rb2510", 3450.0).unwrap();
        let _ = drain_events(&gw);

        gw.insert_order(&buy_open).unwrap();
        let evs = drain_events(&gw);
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RtnOrder(o) if o.order_status == CtpOrderStatus::AllTraded && o.volume_traded == 2
        )));
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RtnTrade(t) if t.instrument_id == "rb2510" && t.volume == 2
        )));

        // 8. Insert resting limit order below market, then cancel it
        let resting_order = OrderInsertRequest {
            instrument_id: "rb2510".into(),
            exchange_id: "SHFE".into(),
            order_ref: "2".into(),
            direction: CtpDirection::Buy,
            offset_flag: CtpOffsetFlag::Open,
            hedge_flag: CtpHedgeFlag::Speculation,
            order_price_type: CtpOrderPriceType::LimitPrice,
            limit_price: 3400.0,
            volume: 1,
        };
        gw.insert_order(&resting_order).unwrap();
        let evs = drain_events(&gw);
        let resting = evs
            .iter()
            .find_map(|e| match e {
                CtpEvent::RtnOrder(o) => Some(o.clone()),
                _ => None,
            })
            .expect("resting order should emit RtnOrder");
        assert_eq!(resting.order_status, CtpOrderStatus::NoTradeQueueing);

        gw.cancel_order(&OrderActionRequest {
            instrument_id: resting.instrument_id.clone(),
            exchange_id: resting.exchange_id.clone(),
            order_ref: resting.order_ref.clone(),
            order_sys_id: resting.order_sys_id.clone(),
            front_id: resting.front_id,
            session_id: resting.session_id,
        })
        .unwrap();
        let evs = drain_events(&gw);
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RtnOrder(o) if o.order_status == CtpOrderStatus::Canceled
        )));

        // 9. Query position summary, position detail, and account after price move (+20 ticks)
        gw.set_market_price("rb2510", 3470.0).unwrap();
        let _ = drain_events(&gw);

        gw.query_positions(&QueryFilter::default()).unwrap();
        gw.query_position_details(&QueryFilter::default()).unwrap();
        gw.query_trading_account().unwrap();
        let evs = drain_events(&gw);

        let pos = evs
            .iter()
            .find_map(|e| match e {
                CtpEvent::RspQryInvestorPosition { data: Some(p), .. } => Some(p),
                _ => None,
            })
            .expect("position summary should be returned");
        assert_eq!(pos.instrument_id, "rb2510");
        assert_eq!(pos.position, 2);
        assert_eq!(pos.today_position, 2);
        assert!((pos.position_profit - 400.0).abs() < 1e-6);

        let acct = evs
            .iter()
            .find_map(|e| match e {
                CtpEvent::RspQryTradingAccount { data: Some(a), .. } => Some(a),
                _ => None,
            })
            .expect("account snapshot should be returned");
        assert!((acct.position_profit - 400.0).abs() < 1e-6);
        assert!(acct.curr_margin > 0.0);
        assert!(acct.available < acct.balance);

        // 10. SHFE CloseToday vs CloseYesterday enforcement
        // Attempting CloseYesterday with 0 yesterday lots should be rejected by SimCtpGateway.
        gw.insert_order(&OrderInsertRequest {
            instrument_id: "rb2510".into(),
            exchange_id: "SHFE".into(),
            order_ref: "3".into(),
            direction: CtpDirection::Sell,
            offset_flag: CtpOffsetFlag::CloseYesterday,
            hedge_flag: CtpHedgeFlag::Speculation,
            order_price_type: CtpOrderPriceType::LimitPrice,
            limit_price: 3470.0,
            volume: 1,
        })
        .unwrap();
        let evs = drain_events(&gw);
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RspOrderInsert { error: Some(err), .. } if err.error_msg.contains("平昨")
        )));

        // CloseToday succeeds and realizes +400.0 profit (2 lots * 10 mult * +20)
        gw.insert_order(&OrderInsertRequest {
            instrument_id: "rb2510".into(),
            exchange_id: "SHFE".into(),
            order_ref: "4".into(),
            direction: CtpDirection::Sell,
            offset_flag: CtpOffsetFlag::CloseToday,
            hedge_flag: CtpHedgeFlag::Speculation,
            order_price_type: CtpOrderPriceType::LimitPrice,
            limit_price: 3470.0,
            volume: 2,
        })
        .unwrap();
        let _ = drain_events(&gw);

        gw.query_trading_account().unwrap();
        let evs = drain_events(&gw);
        let acct_after = evs
            .iter()
            .find_map(|e| match e {
                CtpEvent::RspQryTradingAccount { data: Some(a), .. } => Some(a),
                _ => None,
            })
            .unwrap();
        assert!((acct_after.close_profit - 400.0).abs() < 1e-6);
        assert!((acct_after.position_profit).abs() < 1e-6);

        // 11. Disconnect
        gw.disconnect().unwrap();
    }

    #[test]
    fn sim_gateway_enforces_rate_limiter_when_enabled() {
        let cfg = SimConfig {
            enforce_rate_limit: true,
            query_rate_per_sec: 1.0,
            ..SimConfig::default()
        };
        let gw = SimCtpGateway::new(cfg);
        gw.connect().unwrap();

        assert!(gw.query_trading_account().is_ok());
        assert!(matches!(
            gw.query_trading_account(),
            Err(BridgeError::RateLimited { .. })
        ));
    }

    #[test]
    fn sim_gateway_supports_shfe_yesterday_close_and_resting_fill_on_price_cross() {
        let gw = SimCtpGateway::new(SimConfig::default());
        gw.connect().unwrap();
        gw.confirm_settlement_info().unwrap();
        gw.seed_yesterday_position("sc2506", CtpDirection::Buy, 1, 540.0)
            .unwrap();
        let _ = drain_events(&gw);

        // Place resting Sell CloseYesterday at 550.0 (current price is 545.0)
        gw.insert_order(&OrderInsertRequest {
            instrument_id: "sc2506".into(),
            exchange_id: "INE".into(),
            order_ref: "10".into(),
            direction: CtpDirection::Sell,
            offset_flag: CtpOffsetFlag::CloseYesterday,
            hedge_flag: CtpHedgeFlag::Speculation,
            order_price_type: CtpOrderPriceType::LimitPrice,
            limit_price: 550.0,
            volume: 1,
        })
        .unwrap();
        let evs = drain_events(&gw);
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RtnOrder(o) if o.order_status == CtpOrderStatus::NoTradeQueueing
        )));

        // Move price to 550.0 -> resting order fills automatically!
        gw.set_market_price("sc2506", 550.0).unwrap();
        let evs = drain_events(&gw);
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RtnOrder(o) if o.order_status == CtpOrderStatus::AllTraded
        )));
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RtnTrade(t) if t.instrument_id == "sc2506" && (t.price - 550.0).abs() < 1e-6
        )));
    }

    #[test]
    fn sim_gateway_password_update_and_unsubscribe() {
        let gw = SimCtpGateway::new(SimConfig::default());
        gw.connect().unwrap();
        let _ = drain_events(&gw);

        // Wrong old password returns error
        gw.update_password(&PasswordUpdateRequest {
            broker_id: "9999".into(),
            user_id: "sim_trader".into(),
            old_password: "wrong".into(),
            new_password: "newpw".into(),
        })
        .unwrap();
        let evs = drain_events(&gw);
        assert!(
            evs.iter()
                .any(|e| matches!(e, CtpEvent::RspPasswordUpdate { error: Some(_), .. }))
        );

        // Correct old password succeeds and updates login credential
        gw.update_password(&PasswordUpdateRequest {
            broker_id: "9999".into(),
            user_id: "sim_trader".into(),
            old_password: "sim".into(),
            new_password: "newpw".into(),
        })
        .unwrap();
        let evs = drain_events(&gw);
        assert!(
            evs.iter()
                .any(|e| matches!(e, CtpEvent::RspPasswordUpdate { error: None, .. }))
        );

        gw.login_trader(&LoginRequest {
            broker_id: "9999".into(),
            user_id: "sim_trader".into(),
            password: "newpw".into(),
            user_product_info: "RapierDesk".into(),
        })
        .unwrap();
        let evs = drain_events(&gw);
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RspTraderLogin {
                data: Some(_),
                error: None,
                ..
            }
        )));

        // Subscribe then unsubscribe stops tick emission for that contract
        gw.subscribe_market_data(&["rb2510".into()]).unwrap();
        let _ = drain_events(&gw);
        gw.unsubscribe_market_data(&["rb2510".into()]).unwrap();
        let evs = drain_events(&gw);
        assert!(evs.iter().any(|e| matches!(
            e,
            CtpEvent::RspUnSubMarketData { instrument_id, error: None, .. } if instrument_id == "rb2510"
        )));
        assert_eq!(gw.step_ticks().unwrap(), 0);
    }
}
