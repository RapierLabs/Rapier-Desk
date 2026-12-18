use gpui::{AnyElement, Context, FontWeight, Window, div, prelude::*, px};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use rapier_core::{LocalePreference, ThemePreference};
use rust_i18n::t;

use crate::engine::state::shanghai_clock_str;
use crate::engine::types::{EngineCommand, NoticeLevel, SessionPhase};
use crate::ui::RapierDeskApp;
use crate::ui::bottom_tabs::render_bottom_tabs;
use crate::ui::chart_panel::render_chart_panel;
use crate::ui::depth_panel::render_depth_panel;
use crate::ui::order_ticket::render_order_ticket;
use crate::ui::quote_board::render_quote_board;
use crate::ui::theme::{Theme, ThemePalette, format_money, format_signed_money};

pub fn render_workspace(
    app: &RapierDeskApp,
    window: &mut Window,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let theme = Theme::current();
    let top_strip = render_top_account_strip(app, &theme, cx);
    let main_left = if app.show_chart {
        render_chart_panel(app, window, cx)
    } else {
        render_quote_board(app, window, cx)
    };
    let depth_panel = render_depth_panel(app, window, cx);
    let order_ticket = render_order_ticket(app, window, cx);
    let bottom_tabs = render_bottom_tabs(app, window, cx);
    let status_bar = render_status_bar(app, &theme);

    let middle = div()
        .flex()
        .flex_1()
        .w_full()
        .gap(px(6.0))
        .overflow_hidden()
        .child(main_left)
        .child(
            div()
                .flex()
                .flex_col()
                .w(px(332.0))
                .h_full()
                .gap(px(6.0))
                .child(depth_panel)
                .child(order_ticket),
        );

    div()
        .flex()
        .flex_col()
        .size_full()
        .bg(theme.bg_canvas)
        .child(top_strip)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .w_full()
                .p(px(6.0))
                .gap(px(6.0))
                .overflow_hidden()
                .child(middle)
                .child(bottom_tabs),
        )
        .child(status_bar)
        .into_any_element()
}

fn render_top_account_strip(
    app: &RapierDeskApp,
    theme: &ThemePalette,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let acc_ui = &app.snapshot.account;
    let acc = &acc_ui.snapshot;
    let frozen_total = acc.frozen_margin + acc.frozen_commission;
    let risk_pct = acc.risk_ratio() * 100.0;
    let clock = shanghai_clock_str();

    let mode_badge = if acc_ui.is_simulation {
        t!("workspace.mode_sim").into_owned()
    } else {
        t!("workspace.mode_live").into_owned()
    };
    let theme_btn_label = match app.config.theme_mode {
        ThemePreference::Dark => t!("common.theme_light").into_owned(),
        ThemePreference::Light => t!("common.theme_dark").into_owned(),
    };
    let locale_btn_label = match app.config.locale {
        LocalePreference::ZhCn => t!("common.locale_en").into_owned(),
        LocalePreference::En => t!("common.locale_zh").into_owned(),
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(44.0))
        .px(px(10.0))
        .bg(theme.bg_header)
        .border_b_1()
        .border_color(theme.border_strong)
        .child(
            // Left: Brand + Connection status + Account ID
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(t!("common.app_name").into_owned()),
                        )
                        .child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(3.0))
                                .bg(theme.accent_cyan_bg)
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.accent_cyan)
                                .child(mode_badge),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.0))
                        .px(px(7.0))
                        .py(px(2.0))
                        .rounded(px(4.0))
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded(px(4.0))
                                .bg(if acc_ui.td_connected && acc_ui.md_connected {
                                    theme.down_green
                                } else {
                                    theme.up_red
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_secondary)
                                .child(format!("{} · TD/MD", acc.account_id)),
                        ),
                ),
        )
        .child(
            // Center: Multi-caliber Account Metrics
            div()
                .flex()
                .items_center()
                .gap(px(11.0))
                .child(metric_block(
                    &t!("workspace.equity"),
                    format_money(acc.dynamic_equity),
                    theme.text_primary,
                    theme,
                ))
                .child(metric_block(
                    &t!("workspace.available"),
                    format_money(acc.available),
                    theme.accent_cyan,
                    theme,
                ))
                .child(metric_block(
                    &t!("workspace.margin"),
                    format_money(acc.curr_margin),
                    theme.text_secondary,
                    theme,
                ))
                .child(metric_block(
                    &t!("workspace.frozen"),
                    format_money(frozen_total),
                    theme.accent_amber,
                    theme,
                ))
                .child(metric_block(
                    &t!("workspace.realized_pnl"),
                    format_signed_money(acc.close_profit),
                    theme.pnl_color(acc.close_profit),
                    theme,
                ))
                .child(metric_block(
                    &t!("workspace.unrealized_pnl"),
                    format_signed_money(acc.position_profit),
                    theme.pnl_color(acc.position_profit),
                    theme,
                ))
                .child(metric_block(
                    &t!("workspace.commission"),
                    format_money(acc.commission),
                    theme.text_secondary,
                    theme,
                ))
                .child(metric_block(
                    &t!("workspace.risk_ratio"),
                    format!("{risk_pct:.1}%"),
                    if risk_pct > 75.0 {
                        theme.up_red
                    } else if risk_pct > 50.0 {
                        theme.accent_amber
                    } else {
                        theme.down_green
                    },
                    theme,
                )),
        )
        .child(
            // Right: Asia/Shanghai Clock + Theme/Locale Toggles + Refresh + Logout
            div()
                .flex()
                .items_center()
                .gap(px(5.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .mr(px(3.0))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(format!("{clock} CST")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(
                                    t!("workspace.trading_day_short", day = &acc.trading_day)
                                        .into_owned(),
                                ),
                        ),
                )
                .child(
                    Button::new("btn-top-toggle-theme")
                        .outline()
                        .xsmall()
                        .label(theme_btn_label)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_theme(window, cx);
                        })),
                )
                .child(
                    Button::new("btn-top-toggle-locale")
                        .outline()
                        .xsmall()
                        .label(locale_btn_label)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_locale(window, cx);
                        })),
                )
                .child(
                    Button::new("btn-top-refresh-account")
                        .outline()
                        .xsmall()
                        .label(t!("workspace.refresh_account").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.send_cmd(EngineCommand::RefreshAccount);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("btn-top-logout")
                        .outline()
                        .xsmall()
                        .label(t!("workspace.logout").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.send_cmd(EngineCommand::Disconnect);
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
}

fn metric_block(
    label: &str,
    value: String,
    value_color: gpui::Rgba,
    theme: &ThemePalette,
) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_end()
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(label.to_owned()),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(value_color)
                .child(value),
        )
        .into_any_element()
}

fn phase_label(phase: &SessionPhase) -> String {
    match phase {
        SessionPhase::Disconnected => t!("common.phase.disconnected").into_owned(),
        SessionPhase::Connecting => t!("common.phase.connecting").into_owned(),
        SessionPhase::Authenticating => t!("common.phase.authenticating").into_owned(),
        SessionPhase::LoggingIn => t!("common.phase.logging_in").into_owned(),
        SessionPhase::PasswordChangeRequired { .. } => {
            t!("common.phase.password_change").into_owned()
        }
        SessionPhase::SettlementPending { .. } => {
            t!("common.phase.settlement_pending").into_owned()
        }
        SessionPhase::Ready => t!("common.phase.ready").into_owned(),
    }
}

fn render_status_bar(app: &RapierDeskApp, theme: &ThemePalette) -> AnyElement {
    let (notice_color, notice_text) = match &app.snapshot.last_notice {
        Some(n) => {
            let color = match n.level {
                NoticeLevel::Info => theme.text_secondary,
                NoticeLevel::Success => theme.down_green,
                NoticeLevel::Warning => theme.accent_amber,
                NoticeLevel::Error => theme.up_red,
            };
            (color, format!("[{}] {}", n.time, n.message))
        }
        None => (theme.text_muted, t!("common.ready").into_owned()),
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(24.0))
        .px(px(10.0))
        .bg(theme.bg_header)
        .border_t_1()
        .border_color(theme.border)
        .text_xs()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.accent_cyan)
                        .child(phase_label(&app.snapshot.phase)),
                )
                .child(div().text_color(notice_color).child(notice_text)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .text_color(theme.text_muted)
                .child(t!("workspace.status.shortcuts").into_owned())
                .child(
                    t!(
                        "workspace.status.ticks_flush",
                        ticks = app.snapshot.tick_count,
                        ms = app.config.effective_ui_refresh_ms()
                    )
                    .into_owned(),
                ),
        )
        .into_any_element()
}
