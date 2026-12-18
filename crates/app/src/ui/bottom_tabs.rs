use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::tab::{Tab, TabBar};
use rapier_core::{Direction, OffsetFlag, OrderStatus};
use rust_i18n::t;

use crate::engine::types::EngineCommand;
use crate::ui::theme::{Theme, ThemePalette, format_signed_money};
use crate::ui::{BottomTab, PendingConfirmAction, RapierDeskApp};

const TABS: &[(BottomTab, &str)] = &[
    (BottomTab::PositionSummary, "tabs.position_summary"),
    (BottomTab::PositionDetail, "tabs.position_detail"),
    (BottomTab::WorkingOrders, "tabs.working_orders"),
    (BottomTab::AllOrders, "tabs.all_orders"),
    (BottomTab::Trades, "tabs.trades"),
];

pub fn render_bottom_tabs(
    app: &RapierDeskApp,
    _window: &mut Window,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let theme = Theme::current();
    let counts = [
        app.snapshot.position_summaries.len(),
        app.snapshot.position_details.len(),
        app.snapshot.active_orders.len(),
        app.snapshot.all_orders.len(),
        app.snapshot.trades.len(),
    ];

    let tab_bar = TabBar::new("bottom-dock-tabs")
        .underline()
        .small()
        .selected_index(app.active_bottom_tab.index())
        .on_click(cx.listener(|this, idx: &usize, _, cx| {
            this.active_bottom_tab = BottomTab::from_index(*idx);
            cx.notify();
        }))
        .children(TABS.iter().enumerate().map(|(idx, &(_, key))| {
            Tab::new().label(format!("{} ({})", t!(key), counts[idx]))
        }));

    let body = match app.active_bottom_tab {
        BottomTab::PositionSummary => render_position_summary(app, &theme, cx),
        BottomTab::PositionDetail => render_position_detail(app, &theme),
        BottomTab::WorkingOrders => render_working_orders(app, &theme, cx),
        BottomTab::AllOrders => render_all_orders(app, &theme),
        BottomTab::Trades => render_trades(app, &theme),
    };

    div()
        .flex()
        .flex_col()
        .w_full()
        .h(px(188.0))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border)
        .rounded(px(4.0))
        .overflow_hidden()
        .child(tab_bar)
        .child(body)
        .into_any_element()
}

fn render_position_summary(
    app: &RapierDeskApp,
    theme: &ThemePalette,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let row_hover = theme.bg_row_hover;
    let header = table_header(
        &[
            (t!("tabs.col.contract").into_owned(), 86.0, false),
            (t!("tabs.col.exchange").into_owned(), 56.0, false),
            (t!("tabs.col.direction").into_owned(), 64.0, false),
            (t!("tabs.col.total").into_owned(), 56.0, true),
            (t!("tabs.col.available").into_owned(), 56.0, true),
            (t!("tabs.col.today").into_owned(), 56.0, true),
            (t!("tabs.col.yesterday").into_owned(), 56.0, true),
            (t!("tabs.col.frozen").into_owned(), 56.0, true),
            (t!("tabs.col.avg_open").into_owned(), 82.0, true),
            (t!("tabs.col.last").into_owned(), 82.0, true),
            (t!("tabs.col.unrealized_pnl").into_owned(), 112.0, true),
            (t!("tabs.col.margin").into_owned(), 104.0, true),
            (t!("tabs.col.actions").into_owned(), 136.0, true),
        ],
        theme,
    );

    let mut rows = div().flex().flex_col().flex_1().overflow_hidden();
    if app.snapshot.position_summaries.is_empty() {
        rows = rows.child(empty_row(&t!("tabs.empty.positions"), theme));
    } else {
        for (i, pos) in app.snapshot.position_summaries.iter().enumerate() {
            let inst_close = pos.instrument_id.clone();
            let inst_rev = pos.instrument_id.clone();
            let inst_sel = pos.instrument_id.clone();
            let dir = pos.direction;
            let avail = pos.available_volume();
            let dir_color = if dir == Direction::Buy {
                theme.up_red
            } else {
                theme.down_green
            };
            let dir_label = if dir == Direction::Buy {
                t!("common.dir.long").into_owned()
            } else {
                t!("common.dir.short").into_owned()
            };

            rows = rows.child(
                div()
                    .id(SharedString::from(format!("pos-sum-{i}")))
                    .flex()
                    .items_center()
                    .h(px(26.0))
                    .px(px(8.0))
                    .bg(if i.is_multiple_of(2) {
                        theme.bg_panel
                    } else {
                        theme.bg_panel_alt
                    })
                    .border_b_1()
                    .border_color(theme.border)
                    .hover(move |s| s.bg(row_hover))
                    .text_xs()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_instrument(&inst_sel);
                        cx.notify();
                    }))
                    .child(cell_left(&pos.instrument_id, 86.0, theme.text_primary, true))
                    .child(cell_left(pos.exchange.as_code(), 56.0, theme.text_muted, false))
                    .child(cell_left(&dir_label, 64.0, dir_color, true))
                    .child(cell_right(&pos.total_volume.to_string(), 56.0, theme.text_primary, true))
                    .child(cell_right(&avail.to_string(), 56.0, theme.accent_cyan, true))
                    .child(cell_right(&pos.today_volume.to_string(), 56.0, theme.text_secondary, false))
                    .child(cell_right(&pos.yesterday_volume.to_string(), 56.0, theme.text_secondary, false))
                    .child(cell_right(&pos.frozen_volume.to_string(), 56.0, theme.accent_amber, false))
                    .child(cell_right(&format!("{:.2}", pos.avg_open_price), 82.0, theme.text_secondary, false))
                    .child(cell_right(
                        &app.snapshot
                            .quotes
                            .iter()
                            .find(|q| q.instrument_id == pos.instrument_id)
                            .map(|q| format!("{:.2}", q.last_price()))
                            .unwrap_or_else(|| t!("common.none_placeholder").into_owned()),
                        82.0,
                        theme.text_primary,
                        false,
                    ))
                    .child(cell_right(
                        &format_signed_money(pos.position_profit),
                        112.0,
                        theme.pnl_color(pos.position_profit),
                        true,
                    ))
                    .child(cell_right(&format!("{:.0}", pos.use_margin), 104.0, theme.text_secondary, false))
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
                                    .bg(theme.up_red_bg)
                                    .border_1()
                                    .border_color(theme.up_red)
                                    .text_color(theme.up_red)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.close_position_one_click(&inst_close, dir, avail);
                                        cx.notify();
                                    }))
                                    .child(t!("tabs.action.close").into_owned()),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("pos-rev-{i}")))
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .cursor_pointer()
                                    .bg(theme.accent_cyan_bg)
                                    .border_1()
                                    .border_color(theme.accent_cyan)
                                    .text_color(theme.accent_cyan)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.trigger_quick_action(
                                            PendingConfirmAction::ReversePosition(inst_rev.clone(), dir),
                                        );
                                        cx.notify();
                                    }))
                                    .child(t!("tabs.action.reverse").into_owned()),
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

fn render_position_detail(app: &RapierDeskApp, theme: &ThemePalette) -> AnyElement {
    let header = table_header(
        &[
            (t!("tabs.col.lot_id").into_owned(), 64.0, false),
            (t!("tabs.col.contract").into_owned(), 86.0, false),
            (t!("tabs.col.exchange").into_owned(), 56.0, false),
            (t!("tabs.col.direction").into_owned(), 64.0, false),
            (t!("tabs.col.type").into_owned(), 84.0, false),
            (t!("tabs.col.open_date").into_owned(), 90.0, false),
            (t!("tabs.col.volume").into_owned(), 64.0, true),
            (t!("tabs.col.open_price").into_owned(), 90.0, true),
            (t!("tabs.col.last_price").into_owned(), 90.0, true),
            (t!("tabs.col.unrealized_pnl").into_owned(), 120.0, true),
        ],
        theme,
    );

    let mut rows = div().flex().flex_col().flex_1().overflow_hidden();
    if app.snapshot.position_details.is_empty() {
        rows = rows.child(empty_row(&t!("tabs.empty.position_details"), theme));
    } else {
        for (i, d) in app.snapshot.position_details.iter().enumerate() {
            let is_today = d.is_today();
            let last_price_str = app
                .snapshot
                .quotes
                .iter()
                .find(|q| q.instrument_id == d.instrument_id)
                .map(|q| format!("{:.2}", q.last_price()))
                .unwrap_or_else(|| t!("common.none_placeholder").into_owned());
            let dir_color = if d.direction == Direction::Buy {
                theme.up_red
            } else {
                theme.down_green
            };
            let dir_label = if d.direction == Direction::Buy {
                t!("common.dir.long").into_owned()
            } else {
                t!("common.dir.short").into_owned()
            };
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(25.0))
                    .px(px(8.0))
                    .bg(if i.is_multiple_of(2) {
                        theme.bg_panel
                    } else {
                        theme.bg_panel_alt
                    })
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .child(cell_left(&d.trade_id, 64.0, theme.text_muted, false))
                    .child(cell_left(&d.instrument_id, 86.0, theme.text_primary, true))
                    .child(cell_left(d.exchange.as_code(), 56.0, theme.text_muted, false))
                    .child(cell_left(&dir_label, 64.0, dir_color, true))
                    .child(
                        div()
                            .w(px(84.0))
                            .child(
                                div()
                                    .px(px(5.0))
                                    .py(px(1.0))
                                    .rounded(px(3.0))
                                    .bg(if is_today {
                                        theme.accent_cyan_bg
                                    } else {
                                        theme.accent_amber_bg
                                    })
                                    .text_color(if is_today {
                                        theme.accent_cyan
                                    } else {
                                        theme.accent_amber
                                    })
                                    .child(if is_today {
                                        t!("tabs.badge.today").into_owned()
                                    } else {
                                        t!("tabs.badge.yesterday").into_owned()
                                    }),
                            ),
                    )
                    .child(cell_left(&d.open_date, 90.0, theme.text_secondary, false))
                    .child(cell_right(&d.volume.to_string(), 64.0, theme.text_primary, true))
                    .child(cell_right(&format!("{:.2}", d.open_price), 90.0, theme.text_secondary, false))
                    .child(cell_right(&last_price_str, 90.0, theme.text_primary, false))
                    .child(cell_right(
                        &format_signed_money(d.position_profit),
                        120.0,
                        theme.pnl_color(d.position_profit),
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

fn render_working_orders(
    app: &RapierDeskApp,
    theme: &ThemePalette,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let header = table_header(
        &[
            (t!("tabs.col.order_ref").into_owned(), 84.0, false),
            (t!("tabs.col.contract").into_owned(), 84.0, false),
            (t!("tabs.col.exchange").into_owned(), 56.0, false),
            (t!("tabs.col.direction").into_owned(), 54.0, false),
            (t!("tabs.col.offset").into_owned(), 78.0, false),
            (t!("tabs.col.limit_price").into_owned(), 86.0, true),
            (t!("tabs.col.traded_orig").into_owned(), 88.0, true),
            (t!("tabs.col.status").into_owned(), 84.0, false),
            (t!("tabs.col.time").into_owned(), 76.0, false),
            (t!("tabs.col.action").into_owned(), 80.0, true),
        ],
        theme,
    );

    let mut rows = div().flex().flex_col().flex_1().overflow_hidden();
    if app.snapshot.active_orders.is_empty() {
        rows = rows.child(empty_row(&t!("tabs.empty.working_orders"), theme));
    } else {
        for (i, ord) in app.snapshot.active_orders.iter().enumerate() {
            let order_ref = ord.order_ref.clone();
            let dir_color = if ord.direction == Direction::Buy {
                theme.up_red
            } else {
                theme.down_green
            };
            let dir_label = if ord.direction == Direction::Buy {
                t!("common.dir.buy").into_owned()
            } else {
                t!("common.dir.sell").into_owned()
            };
            let offset_text = offset_label(ord.offset);
            let status_text = localized_order_status(ord.status);
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(26.0))
                    .px(px(8.0))
                    .bg(if i.is_multiple_of(2) {
                        theme.bg_panel
                    } else {
                        theme.bg_panel_alt
                    })
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .child(cell_left(&ord.order_ref, 84.0, theme.text_muted, false))
                    .child(cell_left(&ord.instrument_id, 84.0, theme.text_primary, true))
                    .child(cell_left(ord.exchange.as_code(), 56.0, theme.text_muted, false))
                    .child(cell_left(&dir_label, 54.0, dir_color, true))
                    .child(cell_left(&offset_text, 78.0, theme.text_secondary, false))
                    .child(cell_right(&format!("{:.2}", ord.limit_price()), 86.0, theme.text_primary, true))
                    .child(cell_right(
                        &format!("{} / {}", ord.volume_traded, ord.volume_total_original),
                        88.0,
                        theme.text_secondary,
                        false,
                    ))
                    .child(cell_left(&status_text, 84.0, theme.accent_amber, true))
                    .child(cell_left(&ord.insert_time, 76.0, theme.text_muted, false))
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
                                    .bg(theme.up_red_bg)
                                    .border_1()
                                    .border_color(theme.up_red)
                                    .text_color(theme.up_red)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send_cmd(EngineCommand::CancelOrder {
                                            order_ref: order_ref.clone(),
                                        });
                                        cx.notify();
                                    }))
                                    .child(t!("tabs.action.cancel").into_owned()),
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

fn render_all_orders(app: &RapierDeskApp, theme: &ThemePalette) -> AnyElement {
    let header = table_header(
        &[
            (t!("tabs.col.order_ref").into_owned(), 84.0, false),
            (t!("tabs.col.contract").into_owned(), 84.0, false),
            (t!("tabs.col.direction").into_owned(), 54.0, false),
            (t!("tabs.col.offset").into_owned(), 78.0, false),
            (t!("tabs.col.limit_price").into_owned(), 86.0, true),
            (t!("tabs.col.traded_orig").into_owned(), 88.0, true),
            (t!("tabs.col.status").into_owned(), 80.0, false),
            (t!("tabs.col.time").into_owned(), 76.0, false),
            (t!("tabs.col.message").into_owned(), 280.0, false),
        ],
        theme,
    );

    let mut rows = div().flex().flex_col().flex_1().overflow_hidden();
    if app.snapshot.all_orders.is_empty() {
        rows = rows.child(empty_row(&t!("tabs.empty.all_orders"), theme));
    } else {
        for (i, ord) in app.snapshot.all_orders.iter().take(8).enumerate() {
            let status_color = match ord.status {
                OrderStatus::AllTraded => theme.down_green,
                OrderStatus::Accepted
                | OrderStatus::PartTradedQueueing
                | OrderStatus::PendingSubmit => theme.accent_amber,
                OrderStatus::Canceled | OrderStatus::PartTradedNotQueueing => theme.text_muted,
                OrderStatus::Rejected | OrderStatus::Unknown => theme.up_red,
            };
            let dir_label = if ord.direction == Direction::Buy {
                t!("common.dir.buy").into_owned()
            } else {
                t!("common.dir.sell").into_owned()
            };
            let offset_text = offset_label(ord.offset);
            let status_text = localized_order_status(ord.status);
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(25.0))
                    .px(px(8.0))
                    .bg(if i.is_multiple_of(2) {
                        theme.bg_panel
                    } else {
                        theme.bg_panel_alt
                    })
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .child(cell_left(&ord.order_ref, 84.0, theme.text_muted, false))
                    .child(cell_left(&ord.instrument_id, 84.0, theme.text_primary, true))
                    .child(cell_left(
                        &dir_label,
                        54.0,
                        if ord.direction == Direction::Buy {
                            theme.up_red
                        } else {
                            theme.down_green
                        },
                        true,
                    ))
                    .child(cell_left(&offset_text, 78.0, theme.text_secondary, false))
                    .child(cell_right(&format!("{:.2}", ord.limit_price()), 86.0, theme.text_primary, false))
                    .child(cell_right(
                        &format!("{} / {}", ord.volume_traded, ord.volume_total_original),
                        88.0,
                        theme.text_secondary,
                        false,
                    ))
                    .child(cell_left(&status_text, 80.0, status_color, true))
                    .child(cell_left(&ord.insert_time, 76.0, theme.text_muted, false))
                    .child(cell_left(&ord.status_msg, 280.0, theme.text_secondary, false)),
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

fn render_trades(app: &RapierDeskApp, theme: &ThemePalette) -> AnyElement {
    let header = table_header(
        &[
            (t!("tabs.col.trade_id").into_owned(), 86.0, false),
            (t!("tabs.col.order_ref").into_owned(), 84.0, false),
            (t!("tabs.col.contract").into_owned(), 84.0, false),
            (t!("tabs.col.exchange").into_owned(), 56.0, false),
            (t!("tabs.col.direction").into_owned(), 54.0, false),
            (t!("tabs.col.offset").into_owned(), 78.0, false),
            (t!("tabs.col.fill_price").into_owned(), 90.0, true),
            (t!("tabs.col.volume").into_owned(), 64.0, true),
            (t!("tabs.col.date").into_owned(), 84.0, true),
            (t!("tabs.col.time_cst").into_owned(), 84.0, true),
        ],
        theme,
    );

    let mut rows = div().flex().flex_col().flex_1().overflow_hidden();
    if app.snapshot.trades.is_empty() {
        rows = rows.child(empty_row(&t!("tabs.empty.trades"), theme));
    } else {
        for (i, tr) in app.snapshot.trades.iter().take(8).enumerate() {
            let dir_label = if tr.direction == Direction::Buy {
                t!("common.dir.buy").into_owned()
            } else {
                t!("common.dir.sell").into_owned()
            };
            let offset_text = offset_label(tr.offset);
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .h(px(25.0))
                    .px(px(8.0))
                    .bg(if i.is_multiple_of(2) {
                        theme.bg_panel
                    } else {
                        theme.bg_panel_alt
                    })
                    .border_b_1()
                    .border_color(theme.border)
                    .text_xs()
                    .child(cell_left(&tr.trade_id, 86.0, theme.accent_cyan, false))
                    .child(cell_left(&tr.order_ref, 84.0, theme.text_muted, false))
                    .child(cell_left(&tr.instrument_id, 84.0, theme.text_primary, true))
                    .child(cell_left(tr.exchange.as_code(), 56.0, theme.text_muted, false))
                    .child(cell_left(
                        &dir_label,
                        54.0,
                        if tr.direction == Direction::Buy {
                            theme.up_red
                        } else {
                            theme.down_green
                        },
                        true,
                    ))
                    .child(cell_left(&offset_text, 78.0, theme.text_secondary, false))
                    .child(cell_right(&format!("{:.2}", tr.price), 90.0, theme.text_primary, true))
                    .child(cell_right(&tr.volume.to_string(), 64.0, theme.text_primary, true))
                    .child(cell_right(&tr.trade_date, 84.0, theme.text_muted, false))
                    .child(cell_right(&tr.trade_time, 84.0, theme.text_secondary, false)),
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

fn table_header(cols: &[(String, f32, bool)], theme: &ThemePalette) -> AnyElement {
    let mut row = div()
        .flex()
        .items_center()
        .h(px(23.0))
        .px(px(8.0))
        .bg(theme.bg_panel_alt)
        .border_b_1()
        .border_color(theme.border)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_muted);

    for (label, w, right) in cols {
        let mut cell = div().w(px(*w)).flex().items_center();
        if *right {
            cell = cell.justify_end();
        }
        row = row.child(cell.child(label.clone()));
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

fn empty_row(msg: &str, theme: &ThemePalette) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_center()
        .h(px(72.0))
        .text_xs()
        .text_color(theme.text_muted)
        .child(msg.to_owned())
        .into_any_element()
}

fn offset_label(offset: OffsetFlag) -> String {
    match offset {
        OffsetFlag::Open => t!("common.offset.open").into_owned(),
        OffsetFlag::Close => t!("common.offset.close").into_owned(),
        OffsetFlag::CloseToday => t!("common.offset.close_today").into_owned(),
        OffsetFlag::CloseYesterday => t!("common.offset.close_yesterday").into_owned(),
    }
}

fn localized_order_status(status: OrderStatus) -> String {
    match status {
        OrderStatus::PendingSubmit => t!("common.order_status.pending_submit").into_owned(),
        OrderStatus::Accepted => t!("common.order_status.accepted").into_owned(),
        OrderStatus::PartTradedQueueing => {
            t!("common.order_status.part_traded_queueing").into_owned()
        }
        OrderStatus::PartTradedNotQueueing => {
            t!("common.order_status.part_traded_not_queueing").into_owned()
        }
        OrderStatus::AllTraded => t!("common.order_status.all_traded").into_owned(),
        OrderStatus::Canceled => t!("common.order_status.canceled").into_owned(),
        OrderStatus::Rejected => t!("common.order_status.rejected").into_owned(),
        OrderStatus::Unknown => t!("common.order_status.unknown").into_owned(),
    }
}
