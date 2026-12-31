#![allow(dead_code)]

use rapier_core::LocalePreference;

/// Set the active global `rust-i18n` locale from a persisted [`LocalePreference`].
pub fn set_locale(locale: LocalePreference) {
    rust_i18n::set_locale(locale.as_code());
}

/// Return the active global `rust-i18n` locale as a [`LocalePreference`].
pub fn current_locale() -> LocalePreference {
    let active = rust_i18n::locale();
    LocalePreference::from_code(&active)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_i18n::t;

    const ALL_KEYS: &[&str] = &[
        // common.yml
        "common.app_name",
        "common.theme_dark",
        "common.theme_light",
        "common.locale_zh",
        "common.locale_en",
        "common.yes",
        "common.no",
        "common.cancel",
        "common.confirm",
        "common.on",
        "common.off",
        "common.ready",
        "common.none_placeholder",
        "common.dir.buy",
        "common.dir.sell",
        "common.dir.long",
        "common.dir.short",
        "common.offset.auto",
        "common.offset.open",
        "common.offset.close",
        "common.offset.close_today",
        "common.offset.close_yesterday",
        "common.phase.disconnected",
        "common.phase.connecting",
        "common.phase.authenticating",
        "common.phase.logging_in",
        "common.phase.password_change",
        "common.phase.settlement_pending",
        "common.phase.ready",
        "common.order_status.pending_submit",
        "common.order_status.accepted",
        "common.order_status.part_traded_queueing",
        "common.order_status.part_traded_not_queueing",
        "common.order_status.all_traded",
        "common.order_status.canceled",
        "common.order_status.rejected",
        "common.order_status.unknown",
        "common.menu.show_window",
        "common.menu.hide_window",
        "common.menu.quit",
        // login.yml
        "login.title",
        "login.subtitle",
        "login.badge",
        "login.user_id",
        "login.user_id_placeholder",
        "login.password",
        "login.password_placeholder",
        "login.auth_code",
        "login.auth_code_placeholder",
        "login.app_id",
        "login.app_id_placeholder",
        "login.remember_credentials",
        "login.clear_saved_credentials",
        "login.broker_label",
        "login.broker_placeholder",
        "login.broker_search_placeholder",
        "login.server_label",
        "login.server_placeholder",
        "login.server_default",
        "login.server_numbered",
        "login.server_summary_multi",
        "login.fronts_preview",
        "login.brokers_xml_label",
        "login.brokers_xml_placeholder",
        "login.reload_brokers",
        "login.connect_btn",
        "login.sim_btn",
        "login.pwd_modal.title",
        "login.pwd_modal.new_password",
        "login.pwd_modal.new_password_placeholder",
        "login.pwd_modal.cancel",
        "login.pwd_modal.submit",
        "login.settlement.title",
        "login.settlement.trading_day",
        "login.settlement.locked_hint",
        "login.settlement.disconnect",
        "login.settlement.confirm",
        // workspace.yml
        "workspace.mode_sim",
        "workspace.mode_live",
        "workspace.equity",
        "workspace.available",
        "workspace.margin",
        "workspace.frozen",
        "workspace.realized_pnl",
        "workspace.unrealized_pnl",
        "workspace.commission",
        "workspace.risk_ratio",
        "workspace.trading_day_short",
        "workspace.refresh_account",
        "workspace.logout",
        "workspace.status.shortcuts",
        "workspace.status.ticks_flush",
        // quote_board.yml
        "quote.title",
        "quote.filter_all",
        "quote.contracts_count",
        "quote.col.contract",
        "quote.col.name",
        "quote.col.exchange",
        "quote.col.last",
        "quote.col.change",
        "quote.col.change_pct",
        "quote.col.bid1",
        "quote.col.bid_vol",
        "quote.col.ask1",
        "quote.col.ask_vol",
        "quote.col.volume",
        "quote.col.open_interest",
        "quote.col.limits",
        "depth.title",
        "depth.empty",
        "depth.ask_level",
        "depth.bid_level",
        "depth.spread",
        // order_ticket.yml
        "ticket.title",
        "ticket.td_yd_badge",
        "ticket.no_contract",
        "ticket.contract_meta",
        "ticket.buy",
        "ticket.sell",
        "ticket.auto_priority_label",
        "ticket.priority_yd_first",
        "ticket.priority_td_first",
        "ticket.pricing.counterparty",
        "ticket.pricing.queue",
        "ticket.pricing.market",
        "ticket.pricing.limit",
        "ticket.price",
        "ticket.slippage",
        "ticket.lots",
        "ticket.max_lots",
        "ticket.pending",
        "ticket.submit_buy",
        "ticket.submit_sell",
        "ticket.cancel_contract",
        "ticket.cancel_all",
        "ticket.reverse",
        "ticket.close_all",
        "ticket.double_confirm_guard",
        "ticket.confirm_prompt",
        "ticket.confirm_cancel_contract",
        "ticket.confirm_cancel_all",
        "ticket.confirm_reverse",
        "ticket.confirm_close_all",
        // bottom_tabs.yml
        "tabs.position_summary",
        "tabs.position_detail",
        "tabs.working_orders",
        "tabs.all_orders",
        "tabs.trades",
        "tabs.col.contract",
        "tabs.col.exchange",
        "tabs.col.direction",
        "tabs.col.long_short",
        "tabs.col.long_total",
        "tabs.col.long_avail",
        "tabs.col.long_avg",
        "tabs.col.short_total",
        "tabs.col.short_avail",
        "tabs.col.short_avg",
        "tabs.col.total",
        "tabs.col.available",
        "tabs.col.today",
        "tabs.col.yesterday",
        "tabs.col.frozen",
        "tabs.col.avg_open",
        "tabs.col.avg_position_price",
        "tabs.col.last",
        "tabs.col.unrealized_pnl",
        "tabs.col.margin",
        "tabs.col.actions",
        "tabs.col.lot_id",
        "tabs.col.type",
        "tabs.col.open_date",
        "tabs.col.volume",
        "tabs.col.open_price",
        "tabs.col.last_price",
        "tabs.col.order_ref",
        "tabs.col.offset",
        "tabs.col.limit_price",
        "tabs.col.traded_orig",
        "tabs.col.status",
        "tabs.col.time",
        "tabs.col.action",
        "tabs.col.message",
        "tabs.col.trade_id",
        "tabs.col.fill_price",
        "tabs.col.date",
        "tabs.col.time_cst",
        "tabs.empty.positions",
        "tabs.empty.position_details",
        "tabs.empty.working_orders",
        "tabs.empty.all_orders",
        "tabs.empty.trades",
        "tabs.badge.today",
        "tabs.badge.yesterday",
        "tabs.action.close",
        "tabs.action.close_long",
        "tabs.action.close_short",
        "tabs.action.reverse",
        "tabs.action.cancel",
        // chart.yml
        "chart.back_to_quotes",
        "chart.reset_view",
        "chart.empty",
        "chart.double_click_hint",
        "chart.period.timeshare",
        "chart.period.1m",
        "chart.period.3m",
        "chart.period.5m",
        "chart.period.15m",
        "chart.period.30m",
        "chart.period.60m",
        "chart.hud.time",
        "chart.hud.price",
        "chart.hud.avg",
        "chart.hud.open",
        "chart.hud.high",
        "chart.hud.low",
        "chart.hud.close",
        "chart.hud.vol",
        "chart.hud.chg",
        "chart.hud.pre_settle",
    ];

    #[test]
    fn locale_switching_and_all_keys_resolve_in_zh_cn_and_en() {
        let locales = rust_i18n::available_locales!();
        assert!(
            locales.iter().any(|l| l.as_ref() == "zh-CN"),
            "zh-CN locale missing from available_locales: {locales:?}"
        );
        assert!(
            locales.iter().any(|l| l.as_ref() == "en"),
            "en locale missing from available_locales: {locales:?}"
        );

        for pref in [LocalePreference::ZhCn, LocalePreference::En] {
            set_locale(pref);
            assert_eq!(current_locale(), pref);
            let code = pref.as_code();

            for &key in ALL_KEYS {
                let resolved = t!(key, locale = code);
                assert!(
                    !resolved.trim().is_empty(),
                    "key `{key}` resolved to empty string for locale `{code}`"
                );
                assert_ne!(
                    resolved.as_ref(),
                    key,
                    "key `{key}` fell back to raw key string for locale `{code}`"
                );
            }
        }

        // Verify interpolation works in both locales
        set_locale(LocalePreference::ZhCn);
        assert_eq!(
            t!("login.broker_label", count = 42).as_ref(),
            "期货公司 (共 42 项)"
        );
        assert_eq!(t!("workspace.equity").as_ref(), "动态权益");

        set_locale(LocalePreference::En);
        assert_eq!(
            t!("login.broker_label", count = 42).as_ref(),
            "Broker (42 total)"
        );
        assert_eq!(t!("workspace.equity").as_ref(), "Equity");

        // Restore default locale
        set_locale(LocalePreference::default());
    }
}
