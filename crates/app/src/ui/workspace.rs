use gpui::{AnyElement, Context, FontWeight, Window, div, prelude::*, px};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;

use crate::engine::state::shanghai_clock_str;
use crate::engine::types::{EngineCommand, NoticeLevel};
use crate::ui::RapierDeskApp;
use crate::ui::bottom_tabs::render_bottom_tabs;
use crate::ui::depth_panel::render_depth_panel;
use crate::ui::order_ticket::render_order_ticket;
use crate::ui::quote_board::render_quote_board;
use crate::ui::theme::{Theme, format_money, format_signed_money};

pub fn render_workspace(
    app: &RapierDeskApp,
    window: &mut Window,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let top_strip = render_top_account_strip(app, cx);
    let quote_board = render_quote_board(app, window, cx);
    let depth_panel = render_depth_panel(app, window, cx);
    let order_ticket = render_order_ticket(app, window, cx);
    let bottom_tabs = render_bottom_tabs(app, window, cx);
    let status_bar = render_status_bar(app);

    let middle = div()
        .flex()
        .flex_1()
        .w_full()
        .gap(px(6.0))
        .overflow_hidden()
        .child(quote_board)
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
        .bg(Theme::bg_canvas())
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

fn render_top_account_strip(app: &RapierDeskApp, cx: &mut Context<RapierDeskApp>) -> AnyElement {
    let acc_ui = &app.snapshot.account;
    let acc = &acc_ui.snapshot;
    let frozen_total = acc.frozen_margin + acc.frozen_commission;
    let risk_pct = acc.risk_ratio() * 100.0;
    let clock = shanghai_clock_str();

    let mode_badge = if acc_ui.is_simulation { "SIM" } else { "LIVE" };

    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(44.0))
        .px(px(10.0))
        .bg(Theme::bg_header())
        .border_b_1()
        .border_color(Theme::border_strong())
        .child(
            // Left: Brand + Connection status + Account ID
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::BOLD)
                                .text_color(Theme::text_primary())
                                .child("RAPIER DESK"),
                        )
                        .child(
                            div()
                                .px(px(5.0))
                                .py(px(1.0))
                                .rounded(px(3.0))
                                .bg(Theme::accent_cyan_bg())
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(Theme::accent_cyan())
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
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(Theme::border())
                        .child(
                            div()
                                .w(px(7.0))
                                .h(px(7.0))
                                .rounded(px(4.0))
                                .bg(if acc_ui.td_connected && acc_ui.md_connected {
                                    Theme::down_green()
                                } else {
                                    Theme::up_red()
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(Theme::text_secondary())
                                .child(format!("{} · TD/MD", acc.account_id)),
                        ),
                ),
        )
        .child(
            // Center: Multi-caliber Account Metrics
            div()
                .flex()
                .items_center()
                .gap(px(14.0))
                .child(metric_block(
                    "Equity 动态权益",
                    format_money(acc.dynamic_equity),
                    Theme::text_primary(),
                ))
                .child(metric_block(
                    "Available 可用",
                    format_money(acc.available),
                    Theme::accent_cyan(),
                ))
                .child(metric_block(
                    "Margin 占用",
                    format_money(acc.curr_margin),
                    Theme::text_secondary(),
                ))
                .child(metric_block(
                    "Frozen 冻结",
                    format_money(frozen_total),
                    Theme::accent_amber(),
                ))
                .child(metric_block(
                    "Realized 平仓",
                    format_signed_money(acc.close_profit),
                    Theme::pnl_color(acc.close_profit),
                ))
                .child(metric_block(
                    "Unrealized 持仓",
                    format_signed_money(acc.position_profit),
                    Theme::pnl_color(acc.position_profit),
                ))
                .child(metric_block(
                    "Fee 手续费",
                    format_money(acc.commission),
                    Theme::text_secondary(),
                ))
                .child(metric_block(
                    "Risk 风险度",
                    format!("{risk_pct:.1}%"),
                    if risk_pct > 75.0 {
                        Theme::up_red()
                    } else if risk_pct > 50.0 {
                        Theme::accent_amber()
                    } else {
                        Theme::down_green()
                    },
                )),
        )
        .child(
            // Right: Asia/Shanghai Clock + Disconnect
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(Theme::text_primary())
                                .child(format!("{clock} CST")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(Theme::text_muted())
                                .child(format!("TD {}", acc.trading_day)),
                        ),
                )
                .child(
                    Button::new("btn-top-refresh-account")
                        .outline()
                        .xsmall()
                        .label("刷新资金")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.send_cmd(EngineCommand::RefreshAccount);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("btn-top-logout")
                        .outline()
                        .xsmall()
                        .label("退出")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.send_cmd(EngineCommand::Disconnect);
                            cx.notify();
                        })),
                ),
        )
        .into_any_element()
}

fn metric_block(label: &str, value: String, value_color: gpui::Rgba) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .items_end()
        .child(
            div()
                .text_xs()
                .text_color(Theme::text_muted())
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

fn render_status_bar(app: &RapierDeskApp) -> AnyElement {
    let (notice_color, notice_text) = match &app.snapshot.last_notice {
        Some(n) => {
            let color = match n.level {
                NoticeLevel::Info => Theme::text_secondary(),
                NoticeLevel::Success => Theme::down_green(),
                NoticeLevel::Warning => Theme::accent_amber(),
                NoticeLevel::Error => Theme::up_red(),
            };
            (color, format!("[{}] {}", n.time, n.message))
        }
        None => (Theme::text_muted(), "Ready".to_owned()),
    };

    div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(24.0))
        .px(px(10.0))
        .bg(Theme::bg_header())
        .border_t_1()
        .border_color(Theme::border())
        .text_xs()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::accent_cyan())
                        .child(app.snapshot.phase.status_label()),
                )
                .child(div().text_color(notice_color).child(notice_text)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.0))
                .text_color(Theme::text_muted())
                .child("F1 Buy · F2 Sell · Esc Clear · 1-5 Tabs")
                .child(format!(
                    "Ticks: {} · {}ms UI Flush",
                    app.snapshot.tick_count,
                    app.config.effective_ui_refresh_ms()
                )),
        )
        .into_any_element()
}
