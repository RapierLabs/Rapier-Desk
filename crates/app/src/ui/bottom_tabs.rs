use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};
use rapier_core::{Direction, OffsetFlag, OrderStatus};

use crate::engine::types::{EngineCommand, order_status_label};
use crate::ui::theme::{Theme, format_signed_money};
use crate::ui::{BottomTab, PendingConfirmAction, RapierDeskApp};

const TABS: &[(BottomTab, &str)] = &[
    (BottomTab::PositionSummary, "1 Position Summary 持仓汇总"),
    (BottomTab::PositionDetail, "2 Position Detail 持仓明细"),
    (BottomTab::WorkingOrders, "3 Working Orders 挂单"),
    (BottomTab::AllOrders, "4 All Orders 委托"),
    (BottomTab::Trades, "5 Trades 成交"),
];

pub fn render_bottom_tabs(
    app: &RapierDeskApp,
    _window: &mut Window,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let counts = [
        app.snapshot.position_summaries.len(),
        app.snapshot.position_details.len(),
        app.snapshot.active_orders.len(),
        app.snapshot.all_orders.len(),
        app.snapshot.trades.len(),
    ];

    let mut tab_bar = div()
        .flex()
        .items_center()
        .h(px(30.0))
        .px(px(6.0))
        .gap(px(4.0))
        .bg(Theme::bg_header())
        .border_b_1()
        .border_color(Theme::border());

    for (idx, &(tab, label)) in TABS.iter().enumerate() {
        let active = app.active_bottom_tab == tab;
        let count = counts[idx];
        tab_bar = tab_bar.child(
            div()
                .id(SharedString::from(format!("bottom-tab-{idx}")))
                .flex()
                .items_center()
                .gap(px(5.0))
                .px(px(9.0))
                .h(px(24.0))
                .rounded(px(3.0))
                .cursor_pointer()
                .text_xs()
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .bg(if active {
                    Theme::accent_cyan_bg()
                } else {
                    Theme::bg_panel()
                })
                .border_1()
                .border_color(if active {
                    Theme::accent_cyan()
                } else {
                    Theme::border()
                })
                .text_color(if active {
                    Theme::accent_cyan()
                } else {
                    Theme::text_secondary()
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.active_bottom_tab = tab;
                    cx.notify();
                }))
                .child(label)
                .child(
                    div()
                        .px(px(4.0))
                        .rounded(px(2.0))
                        .bg(Theme::bg_panel_alt())
                        .text_color(Theme::text_muted())
                        .child(count.to_string()),
                ),
        );
    }

    let body = match app.active_bottom_tab {
        BottomTab::PositionSummary => render_position_summary(app, cx),
        BottomTab::PositionDetail => render_position_detail(app),
        BottomTab::WorkingOrders => render_working_orders(app, cx),
        BottomTab::AllOrders => render_all_orders(app),
        BottomTab::Trades => render_trades(app),
    };

    div()
        .flex()
        .flex_col()
        .w_full()
        .h(px(188.0))
        .bg(Theme::bg_panel())
        .border_1()
        .border_color(Theme::border())
        .rounded(px(4.0))
        .overflow_hidden()
        .child(tab_bar)
        .child(body)
        .into_any_element()
}

fn render_position_summary(app: &RapierDeskApp, cx: &mut Context<RapierDeskApp>) -> AnyElement {
    let header = table_header(&[
        ("Contract", 86.0, false),
        ("Exch", 56.0, false),
        ("Dir", 64.0, false),
        ("Total", 56.0, true),
        ("Avail", 56.0, true),
        ("Today", 56.0, true),
        ("Yest", 56.0, true),
        ("Frozen", 56.0, true),
        ("Avg Open", 82.0, true),
        ("Last", 82.0, true),
        ("Unrealized PnL", 112.0, true),
        ("Margin", 104.0, true),
        ("Actions", 136.0, true),
    ]);

    let mut rows = div().flex().flex_col().flex_1().overflow_hidden();
    if app.snapshot.position_summaries.is_empty() {
        rows = rows.child(empty_row("No open positions"));
    } else {
        for (i, pos) in app.snapshot.position_summaries.iter().enumerate() {
            let inst_close = pos.instrument_id.clone();
            let inst_rev = pos.instrument_id.clone();
            let inst_sel = pos.instrument_id.clone();
            let dir = pos.direction;
            let avail = pos.available_volume();
            let dir_color = if dir == Direction::Buy {
                Theme::up_red()
            } else {
                Theme::down_green()
            };
            let dir_label = if dir == Direction::Buy {
                "LONG 多"
            } else {
                "SHORT 空"
            };

            rows = rows.child(
                div()
                    .id(SharedString::from(format!("pos-sum-{i}")))
                    .flex()
                    .items_center()
                    .h(px(26.0))
                    .px(px(8.0))
                    .bg(if i.is_multiple_of(2) {
                        Theme::bg_panel()
                    } else {
                        Theme::bg_panel_alt()
                    })
                    .border_b_1()
                    .border_color(Theme::border())
                    .hover(|s| s.bg(Theme::bg_row_hover()))
                    .text_xs()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_instrument(&inst_sel);
                        cx.notify();
                    }))
                    .child(cell_left(&pos.instrument_id, 86.0, Theme::text_primary(), true))
                    .child(cell_left(pos.exchange.as_code(), 56.0, Theme::text_muted(), false))
                    .child(cell_left(dir_label, 64.0, dir_color, true))
                    .child(cell_right(&pos.total_volume.to_string(), 56.0, Theme::text_primary(), true))
                    .child(cell_right(&avail.to_string(), 56.0, Theme::accent_cyan(), true))
                    .child(cell_right(&pos.today_volume.to_string(), 56.0, Theme::text_secondary(), false))
                    .child(cell_right(&pos.yesterday_volume.to_string(), 56.0, Theme::text_secondary(), false))
                    .child(cell_right(&pos.frozen_volume.to_string(), 56.0, Theme::accent_amber(), false))
                    .child(cell_right(&format!("{:.2}", pos.avg_open_price), 82.0, Theme::text_secondary(), false))
                    .child(cell_right(
                        &app.snapshot
                            .quotes
                            .iter()
                            .find(|q| q.instrument_id == pos.instrument_id)
                            .map(|q| format!("{:.2}", q.last_price()))
                            .unwrap_or_else(|| "--".to_owned()),
                        82.0,
                        Theme::text_primary(),
                        false,
                    ))
                    .child(cell_right(
                        &format_signed_money(pos.position_profit),
                        112.0,
                        Theme::pnl_color(pos.position_profit),
                        true,
                    ))
                    .child(cell_right(&format!("{:.0}", pos.use_margin), 104.0, Theme::text_secondary(), false))
                    .child(
                        div()
                            .w(px(136.0))
                            .flex()
                            .justify_end()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .id(SharedString::from(format!("pos-close-{i}")))
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .bg(Theme::up_red_bg())
                                    .border_1()
                                    .border_color(Theme::up_red())
                                    .text_color(Theme::up_red())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.close_position_one_click(&inst_close, dir, avail);
                                        cx.notify();
                                    }))
                                    .child("Close"),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("pos-rev-{i}")))
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .bg(Theme::accent_cyan_bg())
                                    .border_1()
                                    .border_color(Theme::accent_cyan())
                                    .text_color(Theme::accent_cyan())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.trigger_quick_action(
                                            PendingConfirmAction::ReversePosition(inst_rev.clone(), dir),
                                        );
                                        cx.notify();
                                    }))
                                    .child("Rev"),
                            ),
                    ),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .flex_1()
        .child(header)
        .child(rows)
        .into_any_element()
}

fn render_position_detail(app: &RapierDeskApp) -> AnyElement {
    let header = table_header(&[
        ("Lot ID", 64.0, false),
        ("Contract", 86.0, false),
        ("Exch", 56.0, false),
        ("Dir", 64.0, false),
        ("Type", 84.0, false),
        ("Open Date", 90.0, false),
        ("Volume", 64.0, true),
        ("Open Price", 90.0, true),
        ("Last Price", 90.0, true),
        ("Unrealized PnL", 120.0, true),
    ]);

    let mut rows = div().flex().flex_col().flex_1().overflow_hidden();
    if app.snapshot.position_details.is_empty() {
        rows = rows.child(empty_row("No position detail lots"));
    } else {
        for (i, d) in app.snapshot.position_details.iter().enumerate() {
            let is_today = d.is_today();
            let last_price_str = app
                .snapshot
                .quotes
                .iter()
                .find(|q| q.instrument_id == d.instrument_id)
                .map(|q| format!("{:.2}", q.last_price()))
                .unwrap_or_else(|| "--".to_owned());
            let dir_color = if d.direction == Direction::Buy {
                Theme::up_red()
            } else {
                Theme::down_green()
            };
            let dir_label = if d.direction == Direction::Buy {
                "LONG 多"
            } else {
                "SHORT 空"
            };
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(25.0))
                    .px(px(8.0))
                    .bg(if i.is_multiple_of(2) {
                        Theme::bg_panel()
                    } else {
                        Theme::bg_panel_alt()
                    })
                    .border_b_1()
                    .border_color(Theme::border())
                    .text_xs()
                    .child(cell_left(&d.trade_id, 64.0, Theme::text_muted(), false))
                    .child(cell_left(&d.instrument_id, 86.0, Theme::text_primary(), true))
                    .child(cell_left(d.exchange.as_code(), 56.0, Theme::text_muted(), false))
                    .child(cell_left(dir_label, 64.0, dir_color, true))
                    .child(
                        div()
                            .w(px(84.0))
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .bg(if is_today {
                                        Theme::accent_cyan_bg()
                                    } else {
                                        Theme::accent_amber_bg()
                                    })
                                    .text_color(if is_today {
                                        Theme::accent_cyan()
                                    } else {
                                        Theme::accent_amber()
                                    })
                                    .child(if is_today { "Today 今仓" } else { "Yest 昨仓" }),
                            ),
                    )
                    .child(cell_left(&d.open_date, 90.0, Theme::text_secondary(), false))
                    .child(cell_right(&d.volume.to_string(), 64.0, Theme::text_primary(), true))
                    .child(cell_right(&format!("{:.2}", d.open_price), 90.0, Theme::text_secondary(), false))
                    .child(cell_right(&last_price_str, 90.0, Theme::text_primary(), false))
                    .child(cell_right(
                        &format_signed_money(d.position_profit),
                        120.0,
                        Theme::pnl_color(d.position_profit),
                        true,
                    )),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .flex_1()
        .child(header)
        .child(rows)
        .into_any_element()
}

fn render_working_orders(app: &RapierDeskApp, cx: &mut Context<RapierDeskApp>) -> AnyElement {
    let header = table_header(&[
        ("OrderRef", 84.0, false),
        ("Contract", 84.0, false),
        ("Exch", 56.0, false),
        ("Dir", 54.0, false),
        ("Offset", 78.0, false),
        ("Limit Price", 86.0, true),
        ("Traded / Orig", 88.0, true),
        ("Status", 84.0, false),
        ("Time", 76.0, false),
        ("Action", 80.0, true),
    ]);

    let mut rows = div().flex().flex_col().flex_1().overflow_hidden();
    if app.snapshot.active_orders.is_empty() {
        rows = rows.child(empty_row("No active working orders"));
    } else {
        for (i, ord) in app.snapshot.active_orders.iter().enumerate() {
            let order_ref = ord.order_ref.clone();
            let dir_color = if ord.direction == Direction::Buy {
                Theme::up_red()
            } else {
                Theme::down_green()
            };
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(26.0))
                    .px(px(8.0))
                    .bg(if i.is_multiple_of(2) {
                        Theme::bg_panel()
                    } else {
                        Theme::bg_panel_alt()
                    })
                    .border_b_1()
                    .border_color(Theme::border())
                    .text_xs()
                    .child(cell_left(&ord.order_ref, 84.0, Theme::text_muted(), false))
                    .child(cell_left(&ord.instrument_id, 84.0, Theme::text_primary(), true))
                    .child(cell_left(ord.exchange.as_code(), 56.0, Theme::text_muted(), false))
                    .child(cell_left(
                        if ord.direction == Direction::Buy { "BUY" } else { "SELL" },
                        54.0,
                        dir_color,
                        true,
                    ))
                    .child(cell_left(offset_label(ord.offset), 78.0, Theme::text_secondary(), false))
                    .child(cell_right(&format!("{:.2}", ord.limit_price()), 86.0, Theme::text_primary(), true))
                    .child(cell_right(
                        &format!("{} / {}", ord.volume_traded, ord.volume_total_original),
                        88.0,
                        Theme::text_secondary(),
                        false,
                    ))
                    .child(cell_left(order_status_label(ord.status), 84.0, Theme::accent_amber(), true))
                    .child(cell_left(&ord.insert_time, 76.0, Theme::text_muted(), false))
                    .child(
                        div()
                            .w(px(80.0))
                            .flex()
                            .justify_end()
                            .child(
                                div()
                                    .id(SharedString::from(format!("cancel-ord-{i}")))
                                    .px(px(8.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .bg(Theme::up_red_bg())
                                    .border_1()
                                    .border_color(Theme::up_red())
                                    .text_color(Theme::up_red())
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send_cmd(EngineCommand::CancelOrder {
                                            order_ref: order_ref.clone(),
                                        });
                                        cx.notify();
                                    }))
                                    .child("Cancel"),
                            ),
                    ),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .flex_1()
        .child(header)
        .child(rows)
        .into_any_element()
}

fn render_all_orders(app: &RapierDeskApp) -> AnyElement {
    let header = table_header(&[
        ("OrderRef", 84.0, false),
        ("Contract", 84.0, false),
        ("Dir", 54.0, false),
        ("Offset", 78.0, false),
        ("Limit Price", 86.0, true),
        ("Traded / Orig", 88.0, true),
        ("Status", 80.0, false),
        ("Time", 76.0, false),
        ("Message", 280.0, false),
    ]);

    let mut rows = div().flex().flex_col().flex_1().overflow_hidden();
    if app.snapshot.all_orders.is_empty() {
        rows = rows.child(empty_row("No orders submitted in this session"));
    } else {
        for (i, ord) in app.snapshot.all_orders.iter().take(8).enumerate() {
            let status_color = match ord.status {
                OrderStatus::AllTraded => Theme::down_green(),
                OrderStatus::Accepted
                | OrderStatus::PartTradedQueueing
                | OrderStatus::PendingSubmit => Theme::accent_amber(),
                OrderStatus::Canceled | OrderStatus::PartTradedNotQueueing => Theme::text_muted(),
                OrderStatus::Rejected | OrderStatus::Unknown => Theme::up_red(),
            };
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(25.0))
                    .px(px(8.0))
                    .bg(if i.is_multiple_of(2) {
                        Theme::bg_panel()
                    } else {
                        Theme::bg_panel_alt()
                    })
                    .border_b_1()
                    .border_color(Theme::border())
                    .text_xs()
                    .child(cell_left(&ord.order_ref, 84.0, Theme::text_muted(), false))
                    .child(cell_left(&ord.instrument_id, 84.0, Theme::text_primary(), true))
                    .child(cell_left(
                        if ord.direction == Direction::Buy { "BUY" } else { "SELL" },
                        54.0,
                        if ord.direction == Direction::Buy {
                            Theme::up_red()
                        } else {
                            Theme::down_green()
                        },
                        true,
                    ))
                    .child(cell_left(offset_label(ord.offset), 78.0, Theme::text_secondary(), false))
                    .child(cell_right(&format!("{:.2}", ord.limit_price()), 86.0, Theme::text_primary(), false))
                    .child(cell_right(
                        &format!("{} / {}", ord.volume_traded, ord.volume_total_original),
                        88.0,
                        Theme::text_secondary(),
                        false,
                    ))
                    .child(cell_left(order_status_label(ord.status), 80.0, status_color, true))
                    .child(cell_left(&ord.insert_time, 76.0, Theme::text_muted(), false))
                    .child(cell_left(&ord.status_msg, 280.0, Theme::text_secondary(), false)),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .flex_1()
        .child(header)
        .child(rows)
        .into_any_element()
}

fn render_trades(app: &RapierDeskApp) -> AnyElement {
    let header = table_header(&[
        ("Trade ID", 86.0, false),
        ("OrderRef", 84.0, false),
        ("Contract", 84.0, false),
        ("Exch", 56.0, false),
        ("Dir", 54.0, false),
        ("Offset", 78.0, false),
        ("Fill Price", 90.0, true),
        ("Volume", 64.0, true),
        ("Date", 84.0, true),
        ("Time (CST)", 84.0, true),
    ]);

    let mut rows = div().flex().flex_col().flex_1().overflow_hidden();
    if app.snapshot.trades.is_empty() {
        rows = rows.child(empty_row("No executed trades yet"));
    } else {
        for (i, t) in app.snapshot.trades.iter().take(8).enumerate() {
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(25.0))
                    .px(px(8.0))
                    .bg(if i.is_multiple_of(2) {
                        Theme::bg_panel()
                    } else {
                        Theme::bg_panel_alt()
                    })
                    .border_b_1()
                    .border_color(Theme::border())
                    .text_xs()
                    .child(cell_left(&t.trade_id, 86.0, Theme::accent_cyan(), false))
                    .child(cell_left(&t.order_ref, 84.0, Theme::text_muted(), false))
                    .child(cell_left(&t.instrument_id, 84.0, Theme::text_primary(), true))
                    .child(cell_left(t.exchange.as_code(), 56.0, Theme::text_muted(), false))
                    .child(cell_left(
                        if t.direction == Direction::Buy { "BUY" } else { "SELL" },
                        54.0,
                        if t.direction == Direction::Buy {
                            Theme::up_red()
                        } else {
                            Theme::down_green()
                        },
                        true,
                    ))
                    .child(cell_left(offset_label(t.offset), 78.0, Theme::text_secondary(), false))
                    .child(cell_right(&format!("{:.2}", t.price), 90.0, Theme::text_primary(), true))
                    .child(cell_right(&t.volume.to_string(), 64.0, Theme::text_primary(), true))
                    .child(cell_right(&t.trade_date, 84.0, Theme::text_muted(), false))
                    .child(cell_right(&t.trade_time, 84.0, Theme::text_secondary(), false)),
            );
        }
    }

    div()
        .flex()
        .flex_col()
        .flex_1()
        .child(header)
        .child(rows)
        .into_any_element()
}

fn table_header(cols: &[(&str, f32, bool)]) -> AnyElement {
    let mut row = div()
        .flex()
        .items_center()
        .h(px(23.0))
        .px(px(8.0))
        .bg(Theme::bg_panel_alt())
        .border_b_1()
        .border_color(Theme::border())
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(Theme::text_muted());

    for &(label, w, right) in cols {
        let mut cell = div().w(px(w)).flex().items_center();
        if right {
            cell = cell.justify_end();
        }
        row = row.child(cell.child(label.to_owned()));
    }
    row.into_any_element()
}

fn cell_left(text: &str, width: f32, color: gpui::Rgba, bold: bool) -> AnyElement {
    div()
        .w(px(width))
        .overflow_hidden()
        .font_weight(if bold {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(color)
        .child(text.to_owned())
        .into_any_element()
}

fn cell_right(text: &str, width: f32, color: gpui::Rgba, bold: bool) -> AnyElement {
    div()
        .w(px(width))
        .flex()
        .justify_end()
        .overflow_hidden()
        .font_weight(if bold {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .text_color(color)
        .child(text.to_owned())
        .into_any_element()
}

fn empty_row(msg: &str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .h(px(72.0))
        .text_xs()
        .text_color(Theme::text_muted())
        .child(msg.to_owned())
        .into_any_element()
}

fn offset_label(offset: OffsetFlag) -> &'static str {
    match offset {
        OffsetFlag::Open => "Open 开仓",
        OffsetFlag::Close => "Close 平仓",
        OffsetFlag::CloseToday => "CloseTd 平今",
        OffsetFlag::CloseYesterday => "CloseYd 平昨",
    }
}
