use std::path::Path;
use std::sync::Arc;
use std::thread;

use chrono::{Datelike, NaiveTime, TimeZone, Timelike, Utc};
use rapier_core::*;
use tempfile::tempdir;

fn sample_instrument(id: &str, exchange: Exchange, price_tick: f64, multiplier: i32) -> Instrument {
    Instrument {
        instrument_id: id.to_owned(),
        exchange,
        product_id: id.chars().take_while(|c| c.is_ascii_alphabetic()).collect(),
        name: format!("Contract {id}"),
        volume_multiple: multiplier,
        price_tick,
        long_margin_ratio_by_money: 0.12,
        long_margin_ratio_by_volume: 0.0,
        short_margin_ratio_by_money: 0.13,
        short_margin_ratio_by_volume: 0.0,
        open_ratio_by_money: 0.0001,
        open_ratio_by_volume: 0.0,
        close_ratio_by_money: 0.0001,
        close_ratio_by_volume: 0.0,
        close_today_ratio_by_money: 0.0003,
        close_today_ratio_by_volume: 0.0,
        upper_limit_price: Some(3800.0),
        lower_limit_price: Some(3200.0),
        max_market_order_volume: 50,
        max_limit_order_volume: 500,
        is_trading: true,
    }
}

fn sample_tick(id: &str) -> Tick {
    Tick {
        instrument_id: id.to_owned(),
        trading_day: "20260413".to_owned(),
        action_day: "20260410".to_owned(),
        update_time: "21:05:01".to_owned(),
        update_millisec: 500,
        last_price: 3505.0,
        pre_settlement_price: 3500.0,
        pre_close_price: 3498.0,
        open_price: 3501.0,
        highest_price: 3510.0,
        lowest_price: 3499.0,
        bid_price1: 3504.0,
        bid_volume1: 42,
        ask_price1: 3506.0,
        ask_volume1: 35,
        bids: [
            DepthLevel::new(3504.0, 42),
            DepthLevel::new(3503.0, 18),
            DepthLevel::new(3502.0, 25),
            DepthLevel::new(3501.0, 10),
            DepthLevel::new(3500.0, 60),
        ],
        asks: [
            DepthLevel::new(3506.0, 35),
            DepthLevel::new(3507.0, 20),
            DepthLevel::new(3508.0, 15),
            DepthLevel::new(3509.0, 30),
            DepthLevel::new(3510.0, 50),
        ],
        volume: 123_456,
        turnover: 4_320_960_000.0,
        open_interest: 987_654.0,
        upper_limit_price: 3800.0,
        lower_limit_price: 3200.0,
    }
}

// ============================================================================
// 1. Financial Precision, Types & Timezone
// ============================================================================

#[test]
fn price_ticks_precision_and_arithmetic() {
    // 0.2 tick (e.g., CFFEX IF/IC/IM)
    let t = PriceTicks::try_from_price(3502.31, 0.2).unwrap();
    assert_eq!(t, PriceTicks(17512));
    assert!((t.to_price(0.2) - 3502.4).abs() < 1e-9);
    assert!((round_to_tick(3502.31, 0.2) - 3502.4).abs() < 1e-9);

    // Tick addition, subtraction, diff, clamping
    assert_eq!(t + 3, PriceTicks(17515));
    assert_eq!(t - 2, PriceTicks(17510));
    assert_eq!(PriceTicks(17515) - t, 3);
    assert_eq!(
        PriceTicks(18000).clamp_bounds(PriceTicks(17000), PriceTicks(17500)),
        PriceTicks(17500)
    );

    // Invalid inputs rejected by try_from_price
    assert!(matches!(
        PriceTicks::try_from_price(3500.0, 0.0),
        Err(CoreError::InvalidPriceTick(_))
    ));
    assert!(matches!(
        PriceTicks::try_from_price(3500.0, -1.0),
        Err(CoreError::InvalidPriceTick(_))
    ));
    assert!(matches!(
        PriceTicks::try_from_price(f64::NAN, 1.0),
        Err(CoreError::InvalidPrice(_))
    ));
    assert!(matches!(
        PriceTicks::try_from_price(f64::MAX, 1.0),
        Err(CoreError::InvalidPrice(_))
    ));
}

#[test]
fn exchange_parsing_and_shfe_ine_rules() {
    assert_eq!(Exchange::from_code("shfe"), Exchange::SHFE);
    assert_eq!(Exchange::from_code(" INE "), Exchange::INE);
    assert_eq!(Exchange::from_code("DCE"), Exchange::DCE);
    assert_eq!(Exchange::from_code("CZCE"), Exchange::CZCE);
    assert_eq!(Exchange::from_code("CFFEX"), Exchange::CFFEX);
    assert_eq!(Exchange::from_code("GFEX"), Exchange::GFEX);
    assert_eq!(
        Exchange::from_code("CUSTOM"),
        Exchange::Other("CUSTOM".to_owned())
    );

    assert!(Exchange::SHFE.requires_today_yesterday_offset());
    assert!(Exchange::INE.requires_today_yesterday_offset());
    assert!(!Exchange::DCE.requires_today_yesterday_offset());
    assert!(!Exchange::CZCE.requires_today_yesterday_offset());
    assert!(!Exchange::CFFEX.requires_today_yesterday_offset());
    assert!(!Exchange::GFEX.requires_today_yesterday_offset());
}

#[test]
fn shanghai_timezone_and_trading_day_separation() {
    // Night session on Friday 2026-04-10 21:05:01.500 +08:00 belongs to Monday TradingDay 20260413.
    let td = TradingDay::parse("20260413").unwrap();
    assert_eq!(td.as_str(), "20260413");
    assert_eq!(td.naive_date().day(), 13);
    assert!(TradingDay::parse("2026-04-13").is_err());
    assert!(TradingDay::parse("20260230").is_err());

    let dt = parse_ctp_shanghai_datetime("20260410", "21:05:01", 500).unwrap();
    assert_eq!(dt.timezone(), ASIA_SHANGHAI);
    assert_eq!(dt.year(), 2026);
    assert_eq!(dt.month(), 4);
    assert_eq!(dt.day(), 10);
    assert_eq!(dt.hour(), 21);
    assert_eq!(dt.minute(), 5);
    assert_eq!(dt.second(), 1);
    assert_eq!(dt.timestamp_subsec_millis(), 500);
    assert_eq!(format_shanghai_clock(dt), "21:05:01");

    // Verify UTC -> Asia/Shanghai conversion (+08:00)
    let utc = Utc.with_ymd_and_hms(2026, 4, 10, 13, 5, 1).unwrap();
    let sh = to_shanghai(utc);
    assert_eq!(format_shanghai_clock(sh), "21:05:01");

    // Night session detection
    assert!(is_night_session(NaiveTime::from_hms_opt(21, 0, 0).unwrap()));
    assert!(is_night_session(NaiveTime::from_hms_opt(2, 29, 59).unwrap()));
    assert!(!is_night_session(NaiveTime::from_hms_opt(9, 0, 0).unwrap()));
    assert!(!is_night_session(NaiveTime::from_hms_opt(15, 0, 0).unwrap()));

    // Today vs Yesterday position check uses TradingDay, never calendar date
    assert!(is_today_position("20260413", "20260413"));
    assert!(!is_today_position("20260410", "20260413"));
    assert!(!is_today_position("", "20260413"));
}

// ============================================================================
// 2. Domain Models, OrderRef Monotonicity & Pending Idempotency Guard
// ============================================================================

#[test]
fn instrument_margin_and_commission_estimates() {
    let rb = sample_instrument("rb2510", Exchange::SHFE, 1.0, 10);
    // 3500 * 10 * 2 lots * 0.12 = 8400
    assert!((rb.estimate_margin(Direction::Buy, 3500.0, 2) - 8400.0).abs() < 1e-6);
    // Short margin 13%: 3500 * 10 * 2 * 0.13 = 9100
    assert!((rb.estimate_margin(Direction::Sell, 3500.0, 2) - 9100.0).abs() < 1e-6);
    // CloseToday fee (0.0003) is 3x CloseYesterday fee (0.0001)
    let open_fee = rb.estimate_commission(OffsetFlag::Open, 3500.0, 1);
    let close_today_fee = rb.estimate_commission(OffsetFlag::CloseToday, 3500.0, 1);
    assert!((open_fee - 3.5).abs() < 1e-6);
    assert!((close_today_fee - 10.5).abs() < 1e-6);
}

#[test]
fn tick_change_depth_and_dbl_max_handling() {
    let mut tick = sample_tick("rb2510");
    assert!((tick.change() - 5.0).abs() < 1e-9);
    assert!((tick.change_pct() - (5.0 / 3500.0 * 100.0)).abs() < 1e-9);
    assert_eq!(tick.best_bid(), Some(3504.0));
    assert_eq!(tick.best_ask(), Some(3506.0));
    assert_eq!(tick.bids[4], DepthLevel::new(3500.0, 60));
    assert_eq!(tick.asks[4], DepthLevel::new(3510.0, 50));

    // CTP DBL_MAX sentinel should be treated as missing price
    tick.ask_price1 = f64::MAX;
    tick.asks[0] = DepthLevel::new(f64::MAX, 0);
    assert_eq!(tick.best_ask(), None);
}

#[test]
fn order_ref_generator_is_strictly_monotonic_across_threads() {
    let generator = Arc::new(OrderRefGenerator::from_max_order_ref_str("  100  "));
    assert_eq!(generator.current(), 100);

    let mut handles = Vec::new();
    for _ in 0..4 {
        let g = Arc::clone(&generator);
        handles.push(thread::spawn(move || {
            (0..250).map(|_| g.next_ref_u64()).collect::<Vec<_>>()
        }));
    }

    let mut all: Vec<u64> = handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 1000);
    assert_eq!(all[0], 101);
    assert_eq!(all[999], 1100);

    // advance_to never moves backwards
    generator.advance_to(500);
    assert_eq!(generator.next_ref(), "1101");
    generator.advance_to(2000);
    assert_eq!(generator.next_ref(), "2001");
}

#[test]
fn pending_order_guard_prevents_double_click_duplicates() {
    let mut guard = PendingOrderGuard::new();
    assert!(!guard.is_pending("rb2510"));
    assert!(guard.try_begin("rb2510").is_ok());
    assert!(guard.is_pending("rb2510"));

    // Second click while in-flight is rejected
    assert!(matches!(
        guard.try_begin("rb2510"),
        Err(CoreError::OrderTicketPending { .. })
    ));

    // Another contract can still submit independently
    assert!(guard.try_begin("cu2506").is_ok());
    assert_eq!(guard.pending_count(), 2);

    // Once acknowledged/rejected, ticket unlocks
    assert!(guard.complete("rb2510"));
    assert!(!guard.complete("rb2510"));
    assert!(guard.try_begin("rb2510").is_ok());
}

#[test]
fn position_summary_detail_and_account_pnl_delta() {
    let pos = PositionSummary {
        instrument_id: "rb2510".to_owned(),
        exchange: Exchange::SHFE,
        direction: Direction::Buy,
        total_volume: 10,
        today_volume: 4,
        yesterday_volume: 6,
        frozen_volume: 3,
        today_frozen: 1,
        yesterday_frozen: 2,
        avg_open_price: 3480.0,
        position_profit: 2500.0,
        use_margin: 42_000.0,
    };
    assert_eq!(pos.available_volume(), 7);
    assert_eq!(pos.available_today(), 3);
    assert_eq!(pos.available_yesterday(), 4);

    let detail_today = PositionDetail {
        instrument_id: "rb2510".to_owned(),
        exchange: Exchange::SHFE,
        direction: Direction::Buy,
        open_date: "20260413".to_owned(),
        trading_day: "20260413".to_owned(),
        trade_id: "T1".to_owned(),
        volume: 4,
        open_price: 3500.0,
        settlement_price: 3500.0,
        position_profit: 200.0,
        margin: 16_800.0,
    };
    let detail_yd = PositionDetail {
        open_date: "20260410".to_owned(),
        ..detail_today.clone()
    };
    assert!(detail_today.is_today());
    assert!(!detail_today.is_yesterday());
    assert!(detail_yd.is_yesterday());

    let account = AccountSnapshot {
        account_id: "123456".to_owned(),
        trading_day: "20260413".to_owned(),
        pre_balance: 500_000.0,
        dynamic_equity: 502_500.0,
        available: 460_500.0,
        curr_margin: 42_000.0,
        frozen_margin: 0.0,
        frozen_commission: 0.0,
        commission: 35.0,
        close_profit: 0.0,
        position_profit: 2500.0,
    };

    // Long 10 lots * 10 multiplier, price moves +5.0 -> +500.0 PnL delta
    let delta = AccountSnapshot::compute_position_pnl_delta(
        Direction::Buy,
        10,
        10,
        3505.0,
        3510.0,
    );
    assert!((delta - 500.0).abs() < 1e-9);

    let updated = account.with_floating_pnl_delta(delta);
    assert!((updated.position_profit - 3000.0).abs() < 1e-9);
    assert!((updated.dynamic_equity - 503_000.0).abs() < 1e-9);
    assert!((updated.available - 461_000.0).abs() < 1e-9);
    // Original authoritative baseline untouched
    assert!((account.dynamic_equity - 502_500.0).abs() < 1e-9);

    // Short position moving up loses money
    let short_delta = AccountSnapshot::compute_position_pnl_delta(
        Direction::Sell,
        2,
        10,
        3500.0,
        3510.0,
    );
    assert!((short_delta - (-200.0)).abs() < 1e-9);
}

// ============================================================================
// 3. Order Pricing & SHFE/INE Offset Splitting Engine
// ============================================================================

#[test]
fn pricing_modes_slippage_and_limit_clamping() {
    let rb = sample_instrument("rb2510", Exchange::SHFE, 1.0, 10);
    let tick = sample_tick("rb2510");

    // Counterparty: Buy -> Ask1 (3506) + 2 ticks = 3508; Sell -> Bid1 (3504) - 2 ticks = 3502
    assert_eq!(
        resolve_order_price(PricingMode::Counterparty, Direction::Buy, 2, &rb, &tick).unwrap(),
        PriceTicks(3508)
    );
    assert_eq!(
        resolve_order_price(PricingMode::Counterparty, Direction::Sell, 2, &rb, &tick).unwrap(),
        PriceTicks(3502)
    );

    // Queue: Buy -> Bid1 (3504); Sell -> Ask1 (3506)
    assert_eq!(
        resolve_order_price(PricingMode::Queue, Direction::Buy, 0, &rb, &tick).unwrap(),
        PriceTicks(3504)
    );
    assert_eq!(
        resolve_order_price(PricingMode::Queue, Direction::Sell, 0, &rb, &tick).unwrap(),
        PriceTicks(3506)
    );

    // Market (limit-simulated): Buy -> UpperLimit (3800), Sell -> LowerLimit (3200)
    assert_eq!(
        resolve_order_price(PricingMode::Market, Direction::Buy, 0, &rb, &tick).unwrap(),
        PriceTicks(3800)
    );
    assert_eq!(
        resolve_order_price(PricingMode::Market, Direction::Sell, 0, &rb, &tick).unwrap(),
        PriceTicks(3200)
    );

    // Limit with excessive slippage is safely clamped to exchange limits
    assert_eq!(
        resolve_order_price(
            PricingMode::Limit(PriceTicks(3795)),
            Direction::Buy,
            20,
            &rb,
            &tick
        )
        .unwrap(),
        PriceTicks(3800)
    );
    assert_eq!(
        resolve_order_price(
            PricingMode::Limit(PriceTicks(3205)),
            Direction::Sell,
            20,
            &rb,
            &tick
        )
        .unwrap(),
        PriceTicks(3200)
    );
}

#[test]
fn shfe_ine_auto_offset_splitting_yesterday_vs_today_first() {
    let long_pos = PositionSummary {
        instrument_id: "rb2510".to_owned(),
        exchange: Exchange::SHFE,
        direction: Direction::Buy,
        total_volume: 10,
        today_volume: 4,
        yesterday_volume: 6,
        frozen_volume: 3,
        today_frozen: 1,     // available_today = 3
        yesterday_frozen: 2, // available_yesterday = 4
        avg_open_price: 3500.0,
        position_profit: 0.0,
        use_margin: 0.0,
    };

    // Selling 9 lots with CloseYesterdayFirst: 4 CloseYesterday + 3 CloseToday + 2 Open
    let slices_yd = plan_order_offsets(
        &Exchange::SHFE,
        Direction::Sell,
        OffsetIntent::Auto(AutoOffsetPriority::CloseYesterdayFirst),
        9,
        Some(&long_pos),
        Some(100),
    )
    .unwrap();
    assert_eq!(
        slices_yd,
        vec![
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::CloseYesterday,
                volume: 4
            },
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::CloseToday,
                volume: 3
            },
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::Open,
                volume: 2
            },
        ]
    );

    // Selling 5 lots with CloseTodayFirst: 3 CloseToday + 2 CloseYesterday
    let slices_td = plan_order_offsets(
        &Exchange::INE,
        Direction::Sell,
        OffsetIntent::Auto(AutoOffsetPriority::CloseTodayFirst),
        5,
        Some(&long_pos),
        Some(100),
    )
    .unwrap();
    assert_eq!(
        slices_td,
        vec![
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::CloseToday,
                volume: 3
            },
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::CloseYesterday,
                volume: 2
            },
        ]
    );

    // Explicit Close on SHFE never emits raw OffsetFlag::Close
    let explicit_close = plan_order_offsets(
        &Exchange::SHFE,
        Direction::Sell,
        OffsetIntent::Explicit(OffsetFlag::Close),
        6,
        Some(&long_pos),
        None,
    )
    .unwrap();
    assert_eq!(
        explicit_close,
        vec![
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::CloseYesterday,
                volume: 4
            },
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::CloseToday,
                volume: 2
            },
        ]
    );
}

#[test]
fn shfe_ine_auto_offset_caps_close_at_total_available_when_frozen_is_aggregate() {
    // Aggregate CTP position row where only total `frozen_volume` is populated
    // (`today_frozen == 0`, `yesterday_frozen == 0`, `available_volume == 6`).
    let agg_pos = PositionSummary {
        instrument_id: "rb2510".to_owned(),
        exchange: Exchange::SHFE,
        direction: Direction::Buy,
        total_volume: 10,
        today_volume: 5,
        yesterday_volume: 5,
        frozen_volume: 4,
        today_frozen: 0,
        yesterday_frozen: 0,
        avg_open_price: 3500.0,
        position_profit: 0.0,
        use_margin: 0.0,
    };

    // Requesting 8 lots with CloseYesterdayFirst must close at most 6 (5 yd + 1 td) and open 2.
    let slices_yd = plan_order_offsets(
        &Exchange::SHFE,
        Direction::Sell,
        OffsetIntent::Auto(AutoOffsetPriority::CloseYesterdayFirst),
        8,
        Some(&agg_pos),
        None,
    )
    .unwrap();
    assert_eq!(
        slices_yd,
        vec![
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::CloseYesterday,
                volume: 5
            },
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::CloseToday,
                volume: 1
            },
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::Open,
                volume: 2
            },
        ]
    );

    // Same with CloseTodayFirst on INE: 5 td + 1 yd + 2 open.
    let slices_td = plan_order_offsets(
        &Exchange::INE,
        Direction::Sell,
        OffsetIntent::Auto(AutoOffsetPriority::CloseTodayFirst),
        8,
        Some(&agg_pos),
        None,
    )
    .unwrap();
    assert_eq!(
        slices_td,
        vec![
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::CloseToday,
                volume: 5
            },
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::CloseYesterday,
                volume: 1
            },
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::Open,
                volume: 2
            },
        ]
    );
}

#[test]
fn non_shfe_offset_and_guardrails_and_quick_actions() {
    let dce_pos = PositionSummary {
        instrument_id: "m2509".to_owned(),
        exchange: Exchange::DCE,
        direction: Direction::Buy,
        total_volume: 5,
        today_volume: 2,
        yesterday_volume: 3,
        frozen_volume: 1,
        today_frozen: 0,
        yesterday_frozen: 1,
        avg_open_price: 3000.0,
        position_profit: 0.0,
        use_margin: 0.0,
    };

    // DCE Auto: closes 4 with generic Close, opens 2
    let slices = plan_order_offsets(
        &Exchange::DCE,
        Direction::Sell,
        OffsetIntent::Auto(AutoOffsetPriority::CloseYesterdayFirst),
        6,
        Some(&dce_pos),
        Some(10),
    )
    .unwrap();
    assert_eq!(
        slices,
        vec![
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::Close,
                volume: 4
            },
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::Open,
                volume: 2
            },
        ]
    );

    // Max volume guardrail
    assert!(matches!(
        plan_order_offsets(
            &Exchange::DCE,
            Direction::Buy,
            OffsetIntent::Explicit(OffsetFlag::Open),
            101,
            None,
            Some(100),
        ),
        Err(CoreError::VolumeExceedsMax {
            requested: 101,
            max_allowed: 100
        })
    ));

    // Zero/negative volume rejected
    assert!(matches!(
        plan_order_offsets(
            &Exchange::DCE,
            Direction::Buy,
            OffsetIntent::Explicit(OffsetFlag::Open),
            0,
            None,
            None,
        ),
        Err(CoreError::InvalidVolume(0))
    ));

    // Close & Reverse quick actions
    let close_all = plan_close_position(&dce_pos, AutoOffsetPriority::CloseYesterdayFirst);
    assert_eq!(
        close_all,
        vec![OrderSlice {
            direction: Direction::Sell,
            offset: OffsetFlag::Close,
            volume: 4
        }]
    );

    let reverse = plan_reverse_position(&dce_pos, AutoOffsetPriority::CloseYesterdayFirst);
    assert_eq!(
        reverse,
        vec![
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::Close,
                volume: 4
            },
            OrderSlice {
                direction: Direction::Sell,
                offset: OffsetFlag::Open,
                volume: 4
            },
        ]
    );
}

// ============================================================================
// 4. Q7 brokers.xml Parser
// ============================================================================

#[test]
fn parses_q7_brokers_xml_schema_and_normalizes_addresses() {
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<root>
  <broker BrokerID="9999" BrokerName="SimNow 仿真" BrokerEName="simnow">
    <FloatProfitAlgorithm>浮盈不计</FloatProfitAlgorithm>
    <Servers>
      <Server>
        <Name>电信1</Name>
        <Trading>
          <item>tcp://180.168.146.187:10201</item>
          <item>180.168.146.187:10202</item>
        </Trading>
        <MarketData>
          <item>tcp://180.168.146.187:10211</item>
        </MarketData>
      </Server>
      <Server>
        <Name>7x24测试</Name>
        <Trading>
          <item>tcp://180.168.146.187:10130</item>
        </Trading>
        <MarketData>
          <item>180.168.146.187:10131</item>
        </MarketData>
      </Server>
    </Servers>
  </broker>
</root>"#;

    let brokers = parse_brokers_xml(xml).unwrap();
    assert_eq!(brokers.len(), 1);
    let b = &brokers[0];
    assert_eq!(b.broker_id, "9999");
    assert_eq!(b.broker_name, "SimNow 仿真");
    assert_eq!(b.broker_ename.as_deref(), Some("simnow"));
    assert_eq!(b.servers.len(), 2);

    assert_eq!(b.servers[0].name, "电信1");
    assert_eq!(
        b.servers[0].trading_fronts,
        vec![
            "tcp://180.168.146.187:10201",
            "tcp://180.168.146.187:10202"
        ]
    );
    assert_eq!(
        b.servers[0].market_data_fronts,
        vec!["tcp://180.168.146.187:10211"]
    );
    assert_eq!(
        b.servers[1].market_data_fronts,
        vec!["tcp://180.168.146.187:10131"]
    );
}

#[test]
fn rejects_malformed_brokers_xml() {
    let bad = "<root><broker BrokerID=\"9999\"><Servers></broker></root>";
    assert!(matches!(
        parse_brokers_xml(bad),
        Err(CoreError::BrokerXmlParse(_))
    ));
}

// ============================================================================
// 5. Cross-Platform Config Persistence (TOML & JSON)
// ============================================================================

#[test]
fn cross_platform_app_data_dir_paths() {
    let mac = resolve_platform_app_data_dir(PlatformKind::MacOs, Path::new("/Users/alice"));
    assert_eq!(
        mac,
        Path::new("/Users/alice/Library/Application Support/Rapier Desk")
    );

    let linux = resolve_platform_app_data_dir(PlatformKind::Linux, Path::new("/home/alice"));
    assert_eq!(
        linux,
        Path::new("/home/alice/.local/share/Rapier Desk")
    );

    let win = resolve_platform_app_data_dir(PlatformKind::Windows, Path::new("C:/Users/alice"));
    assert_eq!(
        win,
        Path::new("C:/Users/alice/AppData/Roaming/Rapier Desk")
    );

    // Host OS default app data dir resolves and ends with APP_DIR_NAME
    let host_dir = default_app_data_dir().unwrap();
    assert_eq!(
        host_dir.file_name().and_then(|n| n.to_str()),
        Some(APP_DIR_NAME)
    );
}

#[test]
fn config_store_roundtrip_toml_and_json() {
    let dir = tempdir().unwrap();
    let store = AppConfigStore::new(dir.path().to_path_buf());

    // Empty dir returns defaults
    let default_cfg = store.load_or_default().unwrap();
    assert_eq!(default_cfg, AppConfig::default());
    assert_eq!(default_cfg.effective_ui_refresh_ms(), 16);

    let mut cfg = AppConfig {
        watchlist: vec!["rb2510".to_owned(), "IF2506".to_owned()],
        default_order_volume: 3,
        max_order_volume: 50,
        default_slippage_ticks: 2,
        auto_offset_priority: AutoOffsetPriority::CloseTodayFirst,
        confirm_order_entry: true,
        confirm_quick_actions: true,
        last_broker_id: Some("9999".to_owned()),
        last_server_name: Some("电信1".to_owned()),
        brokers_xml_path: Some(dir.path().join("brokers.xml")),
        remember_credentials: false,
        ui_refresh_interval_ms: 5, // below guardrail -> clamped to 16
        theme_mode: ThemePreference::Light,
        locale: LocalePreference::En,
        layout: LayoutConfig {
            window_width: 1600.0,
            window_height: 1000.0,
            show_depth_panel: true,
            active_bottom_tab: "orders".to_owned(),
        },
    };
    assert_eq!(cfg.effective_ui_refresh_ms(), 16);
    cfg.ui_refresh_interval_ms = 100;
    assert_eq!(cfg.effective_ui_refresh_ms(), 33);

    // Save & load TOML
    let toml_path = store.save(&cfg, ConfigFormat::Toml).unwrap();
    assert!(toml_path.exists());
    let loaded_toml = store.load_or_default().unwrap();
    assert_eq!(loaded_toml, cfg);

    // Save & load JSON
    let json_path = store.save(&cfg, ConfigFormat::Json).unwrap();
    assert!(json_path.exists());
    let loaded_json = AppConfigStore::load_from_path(&json_path).unwrap();
    assert_eq!(loaded_json, cfg);
}

#[test]
fn theme_and_locale_preferences_defaults_roundtrip_and_backward_compat() {
    // 1. Verify defaults and canonical locale codes
    assert_eq!(ThemePreference::default(), ThemePreference::Dark);
    assert_eq!(LocalePreference::default(), LocalePreference::ZhCn);
    assert_eq!(LocalePreference::ZhCn.as_code(), "zh-CN");
    assert_eq!(LocalePreference::En.as_code(), "en");
    assert_eq!(LocalePreference::from_code("zh-CN"), LocalePreference::ZhCn);
    assert_eq!(LocalePreference::from_code("en"), LocalePreference::En);
    assert_eq!(LocalePreference::from_code("en-US"), LocalePreference::En);

    let default_cfg = AppConfig::default();
    assert_eq!(default_cfg.theme_mode, ThemePreference::Dark);
    assert_eq!(default_cfg.locale, LocalePreference::ZhCn);

    // 2. Roundtrip TOML & JSON for both preference variants
    for (theme, locale) in [
        (ThemePreference::Dark, LocalePreference::ZhCn),
        (ThemePreference::Light, LocalePreference::En),
    ] {
        let cfg = AppConfig {
            theme_mode: theme,
            locale,
            ..AppConfig::default()
        };
        let toml_raw = cfg.to_string_format(ConfigFormat::Toml).unwrap();
        let from_toml = AppConfig::from_str_format(&toml_raw, ConfigFormat::Toml).unwrap();
        assert_eq!(from_toml.theme_mode, theme);
        assert_eq!(from_toml.locale, locale);

        let json_raw = cfg.to_string_format(ConfigFormat::Json).unwrap();
        let from_json = AppConfig::from_str_format(&json_raw, ConfigFormat::Json).unwrap();
        assert_eq!(from_json.theme_mode, theme);
        assert_eq!(from_json.locale, locale);
    }

    // 3. Backward compatibility: legacy TOML and JSON omitting `theme_mode` & `locale`
    let legacy_toml = r#"
watchlist = ["rb2510"]
default_order_volume = 2
max_order_volume = 80
default_slippage_ticks = 1
confirm_order_entry = false
confirm_quick_actions = true
ui_refresh_interval_ms = 16
"#;
    let parsed_toml = AppConfig::from_str_format(legacy_toml, ConfigFormat::Toml).unwrap();
    assert_eq!(parsed_toml.theme_mode, ThemePreference::Dark);
    assert_eq!(parsed_toml.locale, LocalePreference::ZhCn);
    assert_eq!(parsed_toml.default_order_volume, 2);

    let legacy_json = r#"{
  "watchlist": ["IF2506"],
  "default_order_volume": 5
}"#;
    let parsed_json = AppConfig::from_str_format(legacy_json, ConfigFormat::Json).unwrap();
    assert_eq!(parsed_json.theme_mode, ThemePreference::Dark);
    assert_eq!(parsed_json.locale, LocalePreference::ZhCn);
    assert_eq!(parsed_json.default_order_volume, 5);
}


#[test]
fn parses_gb2312_encoded_brokers_xml_bytes() {
    let xml_utf8 = r#"<?xml version="1.0" encoding="GB2312" ?>
<root>
    <broker BrokerID="0052" BrokerName="A安粮期货" BrokerEName="alqh">
        <Servers>
            <Server>
                <Name>次席</Name>
                <Trading><item>101.226.249.90:33205</item></Trading>
                <MarketData><item>101.226.249.90:33213</item></MarketData>
            </Server>
        </Servers>
    </broker>
</root>"#;
    let (gb_bytes, _, _) = encoding_rs::GB18030.encode(xml_utf8);
    let parsed = rapier_core::parse_brokers_xml_bytes(&gb_bytes).expect("GB2312 XML must parse");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].broker_id, "0052");
    assert_eq!(parsed[0].broker_name, "A安粮期货");
    assert_eq!(parsed[0].broker_ename.as_deref(), Some("alqh"));
    assert_eq!(parsed[0].servers[0].name, "次席");
    assert_eq!(
        parsed[0].servers[0].trading_fronts[0],
        "tcp://101.226.249.90:33205"
    );
}


#[test]
fn intraday_series_aggregates_ticks_resamples_and_computes_sma() {
    let mut series = rapier_core::IntradaySeries::new("rb2510", 3450.0, 1.0, 10);
    let make_tick = |time: &str, price: f64, vol: i32| rapier_core::Tick {
        instrument_id: "rb2510".to_owned(),
        trading_day: "20261218".to_owned(),
        action_day: "20261218".to_owned(),
        update_time: time.to_owned(),
        update_millisec: 0,
        last_price: price,
        pre_settlement_price: 3450.0,
        pre_close_price: 3450.0,
        open_price: 3450.0,
        highest_price: price,
        lowest_price: price,
        bid_price1: price - 1.0,
        bid_volume1: 10,
        ask_price1: price + 1.0,
        ask_volume1: 10,
        bids: Default::default(),
        asks: Default::default(),
        volume: vol,
        turnover: 0.0,
        open_interest: 80_000.0,
        upper_limit_price: 3700.0,
        lower_limit_price: 3200.0,
    };

    // Two ticks in same minute 09:00 -> merged in place
    series.ingest_tick(&make_tick("09:00:05", 3450.0, 100));
    series.ingest_tick(&make_tick("09:00:30", 3460.0, 120));
    assert_eq!(series.bars_1m.len(), 1);
    assert_eq!(series.bars_1m[0].open, 3450.0);
    assert_eq!(series.bars_1m[0].high, 3460.0);
    assert_eq!(series.bars_1m[0].close, 3460.0);

    // Subsequent minutes 09:01..09:04 -> 5 total 1m bars -> 1 5m bar
    for (m, p) in [(1, 3455.0), (2, 3470.0), (3, 3440.0), (4, 3465.0)] {
        series.ingest_tick(&make_tick(&format!("09:0{m}:10"), p, 120 + m * 10));
    }
    assert_eq!(series.bars_1m.len(), 5);

    let bars_5m = series.bars_for_period(rapier_core::ChartPeriod::Min5);
    assert_eq!(bars_5m.len(), 1);
    assert_eq!(bars_5m[0].open, 3450.0);
    assert_eq!(bars_5m[0].high, 3470.0);
    assert_eq!(bars_5m[0].low, 3440.0);
    assert_eq!(bars_5m[0].close, 3465.0);

    let sma3 = rapier_core::compute_sma(&series.bars_1m, 3);
    assert_eq!(sma3.len(), 5);
    assert!(sma3[0].is_none() && sma3[1].is_none());
    assert!((sma3[2].unwrap() - (3460.0 + 3455.0 + 3470.0) / 3.0).abs() < 1e-9);

    let sample = rapier_core::IntradaySeries::seed_intraday_sample("rb2510", 3452.0, 3450.0, 1.0, 10);
    assert_eq!(sample.bars_1m.len(), 210);
    assert_eq!(sample.timeshare.len(), 210);
    assert_eq!(sample.bars_for_period(rapier_core::ChartPeriod::Min5).len(), 42);
}

// ============================================================================
// 6. Credentials Abstraction & Redaction
// ============================================================================

#[test]
fn saved_credentials_roundtrip_and_debug_redacts_secrets() {
    let creds = SavedCredentials {
        user_id: "88001234".to_owned(),
        password: "SuperSecretPassword!".to_owned(),
        app_id: "client_rapier_1.0".to_owned(),
        auth_code: "AUTH-SECRET-9876".to_owned(),
    };
    assert!(!creds.is_empty());
    assert!(SavedCredentials::default().is_empty());
    assert!(
        SavedCredentials {
            user_id: "  ".to_owned(),
            password: String::new(),
            app_id: "\t".to_owned(),
            auth_code: String::new(),
        }
        .is_empty()
    );

    let json = serde_json::to_string(&creds).unwrap();
    let decoded: SavedCredentials = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded, creds);

    let dbg = format!("{creds:?}");
    assert!(dbg.contains("88001234"));
    assert!(dbg.contains("client_rapier_1.0"));
    assert!(!dbg.contains("SuperSecretPassword!"));
    assert!(!dbg.contains("AUTH-SECRET-9876"));
    assert!(dbg.contains("[REDACTED]"));
}

#[test]
fn memory_credential_store_crud_and_idempotent_delete() {
    let store = MemoryCredentialStore::new();
    assert_eq!(broker_credential_account(" 9999 "), "broker:9999");

    // Load missing returns None
    assert_eq!(store.load("9999").unwrap(), None);

    // Save & load
    let initial = SavedCredentials {
        user_id: "10001".to_owned(),
        password: "pw1".to_owned(),
        app_id: "app1".to_owned(),
        auth_code: "auth1".to_owned(),
    };
    store.save("9999", &initial).unwrap();
    assert_eq!(store.load("9999").unwrap(), Some(initial));

    // Overwrite
    let updated = SavedCredentials {
        user_id: "10001".to_owned(),
        password: "pw2".to_owned(),
        app_id: "app1".to_owned(),
        auth_code: "auth2".to_owned(),
    };
    store.save("9999", &updated).unwrap();
    assert_eq!(store.load("9999").unwrap(), Some(updated));

    // Other broker unaffected
    assert_eq!(store.load("0052").unwrap(), None);

    // Delete & idempotent second delete
    store.delete("9999").unwrap();
    assert_eq!(store.load("9999").unwrap(), None);
    store.delete("9999").unwrap();
}

#[test]
fn app_config_remember_credentials_defaults_true_and_never_stores_secrets() {
    let legacy_toml = r#"
watchlist = ["rb2510"]
default_order_volume = 1
"#;
    let parsed = AppConfig::from_str_format(legacy_toml, ConfigFormat::Toml).unwrap();
    assert!(parsed.remember_credentials);

    let serialized = parsed.to_string_format(ConfigFormat::Toml).unwrap();
    assert!(serialized.contains("remember_credentials = true"));
    assert!(!serialized.contains("password"));
    assert!(!serialized.contains("auth_code"));
    assert!(!serialized.contains("app_id"));
}
