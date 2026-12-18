use rapier_core::{Direction, Exchange, OffsetFlag, PriceTicks, round_to_tick};

use crate::engine::state::{
    EngineState, compute_order_price_ticks, resolve_offset_legs, shanghai_time_str,
    shanghai_trading_day,
};
use crate::engine::types::{
    AutoClosePriority, InstrumentInfo, LoginRequest, NoticeLevel, OffsetMode, OrderInsertRequest,
    OrderRecord, OrderStatus, PositionDetailRow, PricingMode, QuoteRow, SessionPhase, TickFlash,
};

/// Deterministic fast PRNG (xorshift64*) for realistic simulation market ticks without extra deps.
pub struct SimDriver {
    rng: u64,
    pending_login: Option<LoginRequest>,
}

impl SimDriver {
    pub fn new() -> Self {
        Self {
            rng: 0x5EED_CAFE_BABE_1234,
            pending_login: None,
        }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn next_range_i32(&mut self, min: i32, max: i32) -> i32 {
        let span = (max - min + 1).max(1) as u64;
        min + (self.next_u64() % span) as i32
    }

    pub fn handle_login(&mut self, state: &mut EngineState, req: LoginRequest) {
        let trading_day = shanghai_trading_day();
        state.account.broker_id = req.broker.broker_id.clone();
        state.account.broker_name = req.broker.broker_name.clone();
        state.account.account_id = req.user_id.clone();
        state.account.trading_day = trading_day.clone();
        state.account.is_simulation = req.broker.is_simulation;
        state.account.md_connected = true;
        state.account.td_connected = true;

        tracing::info!(
            broker_id = %req.broker.broker_id,
            user_id = %req.user_id,
            app_id = %req.app_id,
            is_sim = req.broker.is_simulation,
            "Login initiated"
        );

        if !req.broker.is_simulation {
            // Live CTP wiring point: once ctp-bridge exposes Trader/MD session APIs,
            // dispatch live ReqAuthenticate -> ReqUserLogin here.
            state.phase = SessionPhase::Disconnected;
            state.account.md_connected = false;
            state.account.td_connected = false;
            state.push_notice(
                NoticeLevel::Warning,
                format!(
                    "Live CTP front {} ready for ctp-bridge session wiring; use Built-in Simulation for offline trading",
                    req.broker.primary_trading_front()
                ),
            );
            return;
        }

        if req.simulate_password_change {
            self.pending_login = Some(req);
            state.phase = SessionPhase::PasswordChangeRequired {
                reason: "Broker policy requires updating your initial password before trading."
                    .to_owned(),
            };
            state.push_notice(
                NoticeLevel::Warning,
                "Password change required by broker before settlement confirmation",
            );
            return;
        }

        self.enter_settlement_pending(state, &trading_day);
    }

    pub fn handle_password_change(
        &mut self,
        state: &mut EngineState,
        old_password: &str,
        new_password: &str,
    ) {
        if new_password.len() < 6 {
            state.push_notice(
                NoticeLevel::Error,
                "New password must be at least 6 characters",
            );
            return;
        }
        if new_password == old_password {
            state.push_notice(
                NoticeLevel::Error,
                "New password must differ from current password",
            );
            return;
        }
        let trading_day = state.account.trading_day.clone();
        self.pending_login = None;
        tracing::info!(user_id = %state.account.account_id, "Password updated successfully");
        state.push_notice(NoticeLevel::Success, "Password updated successfully");
        self.enter_settlement_pending(state, &trading_day);
    }

    fn enter_settlement_pending(&mut self, state: &mut EngineState, trading_day: &str) {
        let content = format!(
            "========================================================================\n\
             RAPIER DESK — CLIENT DAILY SETTLEMENT STATEMENT (交易结算单)\n\
             ========================================================================\n\
             Broker       : {} ({})\n\
             Account ID   : {}\n\
             Trading Day  : {} (Asia/Shanghai +08:00)\n\
             Currency     : CNY\n\
             ------------------------------------------------------------------------\n\
             Balance b/f  :  1,000,000.00      Deposit/Withdraw :          0.00\n\
             Realized PnL :          0.00      Commission       :          0.00\n\
             Margin Used  :     82,450.00      Available Funds  :    917,550.00\n\
             ------------------------------------------------------------------------\n\
             Carried Positions (Yesterday Lots):\n\
               rb2505  SHFE  LONG   3 lots  @  3,486.0   (Yesterday)\n\
               au2506  SHFE  LONG   1 lot   @    682.40  (Yesterday)\n\
               IF2506  CFFEX SHORT  1 lot   @  3,948.0   (Yesterday)\n\
             ------------------------------------------------------------------------\n\
             Risk Notice:\n\
             Please review all balances, margins, and carried positions carefully.\n\
             Order entry remains locked until you confirm this settlement statement.\n\
             ========================================================================",
            state.account.broker_name,
            state.account.broker_id,
            state.account.account_id,
            trading_day,
        );

        state.phase = SessionPhase::SettlementPending {
            content,
            trading_day: trading_day.to_owned(),
        };
        state.dirty = true;
    }

    pub fn handle_confirm_settlement(&mut self, state: &mut EngineState) {
        if !matches!(state.phase, SessionPhase::SettlementPending { .. }) {
            return;
        }
        self.seed_instruments_and_positions(state);
        state.phase = SessionPhase::Ready;
        tracing::info!(
            account_id = %state.account.account_id,
            trading_day = %state.account.trading_day,
            instruments = state.instruments.len(),
            "Settlement confirmed; instrument dictionary & simulation market ready"
        );
        state.push_notice(
            NoticeLevel::Success,
            format!(
                "Settlement confirmed ({}) — {} contracts subscribed",
                state.account.trading_day,
                state.instruments.len()
            ),
        );
    }

    fn seed_instruments_and_positions(&mut self, state: &mut EngineState) {
        state.instruments.clear();
        state.quote_index.clear();
        state.quotes.clear();
        state.orders.clear();
        state.trades.clear();
        state.position_details.clear();
        state.account.close_profit = 0.0;
        state.account.commission_paid = 0.0;
        state.initial_balance = 1_000_000.0;

        struct ContractSpec<'a> {
            id: &'a str,
            ex: Exchange,
            prod: &'a str,
            name: &'a str,
            mult: i32,
            tick: f64,
            margin: f64,
            comm: f64,
            pre_settle: f64,
        }

        let specs: &[ContractSpec<'_>] = &[
            ContractSpec { id: "rb2505", ex: Exchange::SHFE, prod: "rb", name: "Rebar 螺纹钢", mult: 10, tick: 1.0, margin: 0.10, comm: 4.0, pre_settle: 3495.0 },
            ContractSpec { id: "hc2505", ex: Exchange::SHFE, prod: "hc", name: "Hot Coil 热卷", mult: 10, tick: 1.0, margin: 0.10, comm: 4.0, pre_settle: 3580.0 },
            ContractSpec { id: "au2506", ex: Exchange::SHFE, prod: "au", name: "Gold 沪金", mult: 1000, tick: 0.02, margin: 0.12, comm: 10.0, pre_settle: 684.50 },
            ContractSpec { id: "ag2506", ex: Exchange::SHFE, prod: "ag", name: "Silver 沪银", mult: 15, tick: 1.0, margin: 0.12, comm: 6.0, pre_settle: 8120.0 },
            ContractSpec { id: "cu2505", ex: Exchange::SHFE, prod: "cu", name: "Copper 沪铜", mult: 5, tick: 10.0, margin: 0.10, comm: 18.0, pre_settle: 78450.0 },
            ContractSpec { id: "al2505", ex: Exchange::SHFE, prod: "al", name: "Aluminum 沪铝", mult: 5, tick: 5.0, margin: 0.10, comm: 6.0, pre_settle: 20680.0 },
            ContractSpec { id: "sc2505", ex: Exchange::INE, prod: "sc", name: "Crude Oil 原油", mult: 1000, tick: 0.1, margin: 0.12, comm: 20.0, pre_settle: 562.4 },
            ContractSpec { id: "ec2506", ex: Exchange::INE, prod: "ec", name: "Container 欧线", mult: 50, tick: 0.1, margin: 0.15, comm: 12.0, pre_settle: 2145.0 },
            ContractSpec { id: "i2505", ex: Exchange::DCE, prod: "i", name: "Iron Ore 铁矿石", mult: 100, tick: 0.5, margin: 0.12, comm: 8.0, pre_settle: 792.5 },
            ContractSpec { id: "m2505", ex: Exchange::DCE, prod: "m", name: "Soymeal 豆粕", mult: 10, tick: 1.0, margin: 0.09, comm: 2.5, pre_settle: 2865.0 },
            ContractSpec { id: "p2505", ex: Exchange::DCE, prod: "p", name: "Palm Oil 棕榈油", mult: 10, tick: 2.0, margin: 0.10, comm: 3.5, pre_settle: 9124.0 },
            ContractSpec { id: "jm2505", ex: Exchange::DCE, prod: "jm", name: "Coking Coal 焦煤", mult: 60, tick: 0.5, margin: 0.13, comm: 9.0, pre_settle: 1142.5 },
            ContractSpec { id: "MA505", ex: Exchange::CZCE, prod: "MA", name: "Methanol 甲醇", mult: 10, tick: 1.0, margin: 0.09, comm: 2.5, pre_settle: 2568.0 },
            ContractSpec { id: "TA505", ex: Exchange::CZCE, prod: "TA", name: "PTA 精对苯", mult: 5, tick: 2.0, margin: 0.09, comm: 3.0, pre_settle: 4986.0 },
            ContractSpec { id: "IF2506", ex: Exchange::CFFEX, prod: "IF", name: "CSI 300 沪深300", mult: 300, tick: 0.2, margin: 0.12, comm: 28.0, pre_settle: 3942.0 },
            ContractSpec { id: "IC2506", ex: Exchange::CFFEX, prod: "IC", name: "CSI 500 中证500", mult: 200, tick: 0.2, margin: 0.12, comm: 26.0, pre_settle: 5890.0 },
            ContractSpec { id: "IM2506", ex: Exchange::CFFEX, prod: "IM", name: "CSI 1000 中证1000", mult: 200, tick: 0.2, margin: 0.12, comm: 26.0, pre_settle: 6245.0 },
            ContractSpec { id: "lc2507", ex: Exchange::GFEX, prod: "lc", name: "Lithium 碳酸锂", mult: 1, tick: 20.0, margin: 0.12, comm: 12.0, pre_settle: 76400.0 },
            ContractSpec { id: "si2506", ex: Exchange::GFEX, prod: "si", name: "Silicon 工业硅", mult: 5, tick: 5.0, margin: 0.11, comm: 8.0, pre_settle: 10865.0 },
        ];

        let now_str = shanghai_time_str();
        for s in specs {
            let up = round_to_tick(s.pre_settle * 1.08, s.tick);
            let dn = round_to_tick(s.pre_settle * 0.92, s.tick);
            state.instruments.insert(
                s.id.to_owned(),
                InstrumentInfo {
                    instrument_id: s.id.to_owned(),
                    exchange: s.ex.clone(),
                    product_id: s.prod.to_owned(),
                    name: s.name.to_owned(),
                    volume_multiple: s.mult,
                    price_tick: s.tick,
                    long_margin_ratio: s.margin,
                    short_margin_ratio: s.margin,
                    commission_per_lot: s.comm,
                    pre_settlement_price: s.pre_settle,
                    upper_limit_price: up,
                    lower_limit_price: dn,
                },
            );

            let offset_ticks = self.next_range_i32(-8, 8);
            let last = round_to_tick(s.pre_settle + (offset_ticks as f64) * s.tick, s.tick).clamp(dn, up);
            let quote = self.build_quote_row(
                s.id, s.name, s.ex.clone(), s.tick, s.mult, last, s.pre_settle, up, dn, &now_str,
            );
            state.upsert_quote(quote);
        }

        // Seed realistic Yesterday & Today positions so Position Summary/Detail & SHFE/INE offset logic are immediately visible.
        let today = state.account.trading_day.clone();
        let yd_id1 = state.allocate_detail_id();
        let td_id2 = state.allocate_detail_id();
        let yd_id3 = state.allocate_detail_id();
        let yd_id4 = state.allocate_detail_id();

        state.position_details.push(PositionDetailRow {
            detail_id: yd_id1,
            instrument_id: "rb2505".to_owned(),
            exchange: Exchange::SHFE,
            direction: Direction::Buy,
            open_date: "20261217".to_owned(),
            is_today: false,
            volume: 3,
            open_price: 3486.0,
            last_price: 3495.0,
            position_profit: 0.0,
        });
        state.position_details.push(PositionDetailRow {
            detail_id: td_id2,
            instrument_id: "rb2505".to_owned(),
            exchange: Exchange::SHFE,
            direction: Direction::Buy,
            open_date: today.clone(),
            is_today: true,
            volume: 2,
            open_price: 3498.0,
            last_price: 3495.0,
            position_profit: 0.0,
        });
        state.position_details.push(PositionDetailRow {
            detail_id: yd_id3,
            instrument_id: "au2506".to_owned(),
            exchange: Exchange::SHFE,
            direction: Direction::Buy,
            open_date: "20261217".to_owned(),
            is_today: false,
            volume: 1,
            open_price: 682.40,
            last_price: 684.50,
            position_profit: 0.0,
        });
        state.position_details.push(PositionDetailRow {
            detail_id: yd_id4,
            instrument_id: "IF2506".to_owned(),
            exchange: Exchange::CFFEX,
            direction: Direction::Sell,
            open_date: "20261217".to_owned(),
            is_today: false,
            volume: 1,
            open_price: 3948.0,
            last_price: 3942.0,
            position_profit: 0.0,
        });

        // Seed one resting working order so the Working Orders tab & one-click Cancel are immediately testable.
        let resting_ref = state.allocate_order_ref();
        state.orders.push(OrderRecord {
            order_ref: resting_ref.clone(),
            order_sys_id: Some("SHFE-90012".to_owned()),
            instrument_id: "rb2505".to_owned(),
            exchange: Exchange::SHFE,
            direction: Direction::Buy,
            offset: OffsetFlag::Open,
            limit_price_ticks: PriceTicks::from_price(3470.0, 1.0),
            limit_price: 3470.0,
            volume_total_original: 2,
            volume_traded: 0,
            status: OrderStatus::Working,
            status_msg: "Resting in order book".to_owned(),
            insert_time: now_str,
        });
        state.dirty = true;
    }

    #[allow(clippy::too_many_arguments)]
    fn build_quote_row(
        &mut self,
        id: &str,
        name: &str,
        exchange: Exchange,
        tick: f64,
        mult: i32,
        last: f64,
        pre_settle: f64,
        up: f64,
        dn: f64,
        now_str: &str,
    ) -> QuoteRow {
        let mut bid_prices = [0.0; 5];
        let mut ask_prices = [0.0; 5];
        let mut bid_volumes = [0; 5];
        let mut ask_volumes = [0; 5];

        for lvl in 0..5 {
            bid_prices[lvl] = round_to_tick((last - ((lvl as f64) + 1.0) * tick).max(dn), tick);
            ask_prices[lvl] = round_to_tick((last + ((lvl as f64) + 1.0) * tick).min(up), tick);
            bid_volumes[lvl] = self.next_range_i32(8, 260);
            ask_volumes[lvl] = self.next_range_i32(8, 260);
        }

        let change = round_to_tick(last - pre_settle, tick);
        let change_pct = if pre_settle > 0.0 {
            (change / pre_settle) * 100.0
        } else {
            0.0
        };

        QuoteRow {
            instrument_id: id.to_owned(),
            name: name.to_owned(),
            exchange,
            price_tick: tick,
            volume_multiple: mult,
            last_price: last,
            pre_settlement_price: pre_settle,
            change,
            change_pct,
            bid_prices,
            bid_volumes,
            ask_prices,
            ask_volumes,
            volume: self.next_range_i32(18_000, 420_000) as i64,
            open_interest: self.next_range_i32(25_000, 680_000) as i64,
            upper_limit_price: up,
            lower_limit_price: dn,
            update_time: now_str.to_owned(),
            flash: TickFlash::None,
        }
    }

    /// Generate a burst of simulated market ticks and match any crossed working orders.
    pub fn step_market(&mut self, state: &mut EngineState) {
        if !state.phase.is_ready() || state.quotes.is_empty() {
            return;
        }
        let now_str = shanghai_time_str();
        let updates = 4.min(state.quotes.len());
        for _ in 0..updates {
            let idx = (self.next_u64() as usize) % state.quotes.len();
            let q = state.quotes[idx].clone();
            let step_ticks = self.next_range_i32(-2, 2);
            let tick = q.price_tick;
            let new_last = round_to_tick(
                (q.last_price + (step_ticks as f64) * tick)
                    .clamp(q.lower_limit_price, q.upper_limit_price),
                tick,
            );
            let mut next = self.build_quote_row(
                &q.instrument_id,
                &q.name,
                q.exchange,
                tick,
                q.volume_multiple,
                new_last,
                q.pre_settlement_price,
                q.upper_limit_price,
                q.lower_limit_price,
                &now_str,
            );
            next.volume = q.volume + self.next_range_i32(1, 45) as i64;
            next.open_interest = (q.open_interest + self.next_range_i32(-12, 18) as i64).max(100);
            state.upsert_quote(next);
        }

        self.match_working_orders(state);
    }

    pub fn handle_submit_order(&mut self, state: &mut EngineState, req: OrderInsertRequest) {
        // Always release the local pending token once the engine processes the request.
        state.pending_client_tokens.remove(&req.client_token);

        if let Err(reason) = state.validate_order_request(&req) {
            tracing::warn!(
                instrument_id = %req.instrument_id,
                reason = %reason,
                "Order rejected by pre-trade guardrail"
            );
            state.push_notice(NoticeLevel::Error, reason);
            return;
        }

        let summaries = state.recompute_account_and_positions();
        let inst = state.instruments[&req.instrument_id].clone();
        let quote = state.quote(&req.instrument_id).unwrap().clone();
        let opp_dir = match req.direction {
            Direction::Buy => Direction::Sell,
            Direction::Sell => Direction::Buy,
        };
        let opp_pos = summaries
            .iter()
            .find(|p| p.instrument_id == req.instrument_id && p.direction == opp_dir);

        let legs = resolve_offset_legs(
            req.offset_mode,
            req.auto_priority,
            &inst,
            req.direction,
            req.volume,
            opp_pos,
        );

        let price_ticks = compute_order_price_ticks(
            req.pricing_mode,
            req.direction,
            req.limit_price,
            req.slippage_ticks,
            &quote,
        );
        let limit_price = price_ticks.to_price(inst.price_tick);
        let now_str = shanghai_time_str();

        for (offset, leg_vol) in legs {
            let order_ref = state.allocate_order_ref();
            let sys_id = format!(
                "{}-{}",
                crate::engine::types::exchange_code(&inst.exchange),
                self.next_range_i32(10000, 99999)
            );

            // Validate closeable volume if explicit close offset.
            if matches!(
                offset,
                OffsetFlag::Close | OffsetFlag::CloseToday | OffsetFlag::CloseYesterday
            ) {
                let avail_for_offset = opp_pos
                    .map(|p| match offset {
                        OffsetFlag::CloseToday => p.today_volume.min(p.available_volume()),
                        OffsetFlag::CloseYesterday => p.yesterday_volume.min(p.available_volume()),
                        _ => p.available_volume(),
                    })
                    .unwrap_or(0);
                if avail_for_offset < leg_vol {
                    let msg = format!(
                        "Insufficient {:?} position for {} (need {}, avail {})",
                        offset, req.instrument_id, leg_vol, avail_for_offset
                    );
                    state.orders.push(OrderRecord {
                        order_ref: order_ref.clone(),
                        order_sys_id: None,
                        instrument_id: req.instrument_id.clone(),
                        exchange: inst.exchange.clone(),
                        direction: req.direction,
                        offset,
                        limit_price_ticks: price_ticks,
                        limit_price,
                        volume_total_original: leg_vol,
                        volume_traded: 0,
                        status: OrderStatus::Rejected,
                        status_msg: msg.clone(),
                        insert_time: now_str.clone(),
                    });
                    tracing::warn!(order_ref = %order_ref, reason = %msg, "Order rejected");
                    state.push_notice(NoticeLevel::Error, msg);
                    continue;
                }
            }

            tracing::info!(
                order_ref = %order_ref,
                instrument_id = %req.instrument_id,
                ?req.direction,
                ?offset,
                limit_price,
                volume = leg_vol,
                "Order inserted"
            );

            state.orders.push(OrderRecord {
                order_ref: order_ref.clone(),
                order_sys_id: Some(sys_id),
                instrument_id: req.instrument_id.clone(),
                exchange: inst.exchange.clone(),
                direction: req.direction,
                offset,
                limit_price_ticks: price_ticks,
                limit_price,
                volume_total_original: leg_vol,
                volume_traded: 0,
                status: OrderStatus::Working,
                status_msg: "Accepted by exchange".to_owned(),
                insert_time: now_str.clone(),
            });

            state.push_notice(
                NoticeLevel::Info,
                format!(
                    "Order #{order_ref} {:?} {:?} {} x{} @ {}",
                    req.direction,
                    offset,
                    req.instrument_id,
                    leg_vol,
                    crate::engine::types::format_price(limit_price, inst.price_tick)
                ),
            );
        }

        self.match_working_orders(state);
    }

    fn match_working_orders(&mut self, state: &mut EngineState) {
        let mut fills: Vec<(usize, f64, i32)> = Vec::new();
        for (idx, ord) in state.orders.iter().enumerate() {
            if !ord.status.is_active() {
                continue;
            }
            let Some(quote) = state.quote(&ord.instrument_id) else {
                continue;
            };
            let rem = ord.volume_remaining();
            if rem <= 0 {
                continue;
            }
            let tick = quote.price_tick;
            let ask_ticks = PriceTicks::from_price(quote.ask1(), tick);
            let bid_ticks = PriceTicks::from_price(quote.bid1(), tick);

            let crossed = match ord.direction {
                Direction::Buy => ord.limit_price_ticks >= ask_ticks,
                Direction::Sell => ord.limit_price_ticks <= bid_ticks,
            };

            if crossed {
                let fill_price = match ord.direction {
                    Direction::Buy => quote.ask1().min(ord.limit_price),
                    Direction::Sell => quote.bid1().max(ord.limit_price),
                };
                fills.push((idx, fill_price, rem));
            }
        }

        for (idx, fill_price, fill_vol) in fills {
            let (order_ref, inst_id, dir, offset) = {
                let ord = &mut state.orders[idx];
                ord.volume_traded += fill_vol;
                ord.status = if ord.volume_remaining() == 0 {
                    OrderStatus::Filled
                } else {
                    OrderStatus::PartiallyFilled
                };
                ord.status_msg = "All traded".to_owned();
                (
                    ord.order_ref.clone(),
                    ord.instrument_id.clone(),
                    ord.direction,
                    ord.offset,
                )
            };
            state.apply_fill(&order_ref, &inst_id, dir, offset, fill_price, fill_vol);
            state.push_notice(
                NoticeLevel::Success,
                format!("Filled #{order_ref} {inst_id} {:?} x{fill_vol} @ {fill_price:.2}", dir),
            );
        }
    }

    pub fn handle_cancel_order(&mut self, state: &mut EngineState, order_ref: &str) {
        if let Some(ord) = state
            .orders
            .iter_mut()
            .find(|o| o.order_ref == order_ref && o.status.is_active())
        {
            ord.status = OrderStatus::Cancelled;
            ord.status_msg = "Cancelled by user".to_owned();
            let inst_id = ord.instrument_id.clone();
            tracing::info!(order_ref = %order_ref, instrument_id = %inst_id, "Order cancelled");
            state.push_notice(
                NoticeLevel::Warning,
                format!("Cancelled order #{order_ref} ({inst_id})"),
            );
        }
    }

    pub fn handle_cancel_by_contract(&mut self, state: &mut EngineState, instrument_id: &str) {
        let mut count = 0;
        for ord in &mut state.orders {
            if ord.instrument_id == instrument_id && ord.status.is_active() {
                ord.status = OrderStatus::Cancelled;
                ord.status_msg = "Cancelled by contract".to_owned();
                count += 1;
            }
        }
        tracing::info!(instrument_id = %instrument_id, count, "Cancelled orders by contract");
        state.push_notice(
            NoticeLevel::Warning,
            format!("Cancelled {count} working order(s) for {instrument_id}"),
        );
    }

    pub fn handle_cancel_all(&mut self, state: &mut EngineState) {
        let mut count = 0;
        for ord in &mut state.orders {
            if ord.status.is_active() {
                ord.status = OrderStatus::Cancelled;
                ord.status_msg = "Cancelled all".to_owned();
                count += 1;
            }
        }
        tracing::info!(count, "Cancelled all working orders");
        state.push_notice(
            NoticeLevel::Warning,
            format!("Cancelled all {count} working order(s)"),
        );
    }

    pub fn handle_reverse_position(
        &mut self,
        state: &mut EngineState,
        instrument_id: &str,
        direction: Direction,
        auto_priority: AutoClosePriority,
    ) {
        let summaries = state.recompute_account_and_positions();
        let Some(pos) = summaries
            .iter()
            .find(|p| p.instrument_id == instrument_id && p.direction == direction)
            .cloned()
        else {
            state.push_notice(
                NoticeLevel::Warning,
                format!("No {:?} position to reverse on {instrument_id}", direction),
            );
            return;
        };

        let avail = pos.available_volume();
        if avail <= 0 {
            state.push_notice(
                NoticeLevel::Warning,
                format!("No available volume to reverse on {instrument_id} (frozen)"),
            );
            return;
        }

        let opp_dir = match direction {
            Direction::Buy => Direction::Sell,
            Direction::Sell => Direction::Buy,
        };

        // Close existing position + open equal opposite volume at Counterparty price.
        let req = OrderInsertRequest {
            client_token: 0,
            instrument_id: instrument_id.to_owned(),
            direction: opp_dir,
            offset_mode: OffsetMode::Auto,
            auto_priority,
            pricing_mode: PricingMode::Counterparty,
            limit_price: None,
            slippage_ticks: 1,
            volume: avail * 2,
            max_order_volume: 0,
        };
        tracing::info!(instrument_id = %instrument_id, ?direction, avail, "Reversing position");
        self.handle_submit_order(state, req);
    }

    pub fn handle_close_all(&mut self, state: &mut EngineState, auto_priority: AutoClosePriority) {
        self.handle_cancel_all(state);
        let summaries = state.recompute_account_and_positions();
        if summaries.is_empty() {
            state.push_notice(NoticeLevel::Info, "No open positions to close");
            return;
        }
        for pos in summaries {
            let avail = pos.available_volume();
            if avail <= 0 {
                continue;
            }
            let opp_dir = match pos.direction {
                Direction::Buy => Direction::Sell,
                Direction::Sell => Direction::Buy,
            };
            let req = OrderInsertRequest {
                client_token: 0,
                instrument_id: pos.instrument_id.clone(),
                direction: opp_dir,
                offset_mode: OffsetMode::Auto,
                auto_priority,
                pricing_mode: PricingMode::Counterparty,
                limit_price: None,
                slippage_ticks: 2,
                volume: avail,
                max_order_volume: 0,
            };
            self.handle_submit_order(state, req);
        }
        tracing::info!("Close all positions executed");
    }
}
