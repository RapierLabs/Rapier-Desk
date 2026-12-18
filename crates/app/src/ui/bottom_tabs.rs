use std::collections::BTreeMap;

use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::tab::{Tab, TabBar};
use rapier_core::{Direction, Exchange, OffsetFlag, OrderStatus, PositionSummary};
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
    let grouped_positions = group_positions_by_contract(&app.snapshot.position_summaries);
    let counts = [
        grouped_positions.len(),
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

struct ContractPositionRow<'a> {
    instrument_id: String,
    exchange: Exchange,
    long: Option<&'a PositionSummary>,
    short: Option<&'a PositionSummary>,
}

fn group_positions_by_contract(summaries: &[PositionSummary]) -> Vec<ContractPositionRow<'_>> {
    let mut map: BTreeMap<String, ContractPositionRow<'_>> = BTreeMap::new();
    for pos in summaries {
        let entry = map
            .entry(pos.instrument_id.clone())
            .or_insert_with(|| ContractPositionRow {
                instrument_id: pos.instrument_id.clone(),
                exchange: pos.exchange.clone(),
                long: None,
                short: None,
            });
        match pos.direction {
            Direction::Buy => entry.long = Some(pos),
            Direction::Sell => entry.short = Some(pos),
        }
    }
    map.into_values().collect()
}

fn render_position_summary(
    app: &RapierDeskApp,
    theme: &ThemePalette,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let row_hover = theme.bg_row_hover;
    let grouped = group_positions_by_contract(&app.snapshot.position_summaries);
    let header = table_header(
        &[
            (t!("tabs.col.contract").into_owned(), 86.0, false),
            (t!("tabs.col.exchange").into_owned(), 56.0, false),
            (t!("tabs.col.long_total").into_owned(), 62.0, true),
            (t!("tabs.col.long_avail").into_owned(), 62.0, true),
            (t!("tabs.col.long_avg").into_owned(), 82.0, true),
            (t!("tabs.col.short_total").into_owned(), 62.0, true),
            (t!("tabs.col.short_avail").into_owned(), 62.0, true),
            (t!("tabs.col.short_avg").into_owned(), 82.0, true),
            (t!("tabs.col.last").into_owned(), 82.0, true),
            (t!("tabs.col.unrealized_pnl").into_owned(), 112.0, true),
            (t!("tabs.col.margin").into_owned(), 98.0, true),
            (t!("tabs.col.actions").into_owned(), 156.0, true),
        ],
        theme,
    );

    let none_str = t!("common.none_placeholder").into_owned();
    let mut rows = div().flex().flex_col().flex_1().overflow_hidden();
    if grouped.is_empty() {
        rows = rows.child(empty_row(&t!("tabs.empty.positions"), theme));
    } else {
        for (i, row_data) in grouped.iter().enumerate() {
            let inst_sel = row_data.instrument_id.clone();

            let (long_total_str, long_avail_str, long_avg_str, long_avail_vol) =
                if let Some(p) = row_data.long {
                    let av = p.available_volume();
                    (
                        p.total_volume.to_string(),
                        av.to_string(),
                        format!("{:.2}", p.avg_open_price),
                        av,
                    )
                } else {
                    (none_str.clone(), none_str.clone(), none_str.clone(), 0)
                };

            let (short_total_str, short_avail_str, short_avg_str, short_avail_vol) =
                if let Some(p) = row_data.short {
                    let av = p.available_volume();
                    (
                        p.total_volume.to_string(),
                        av.to_string(),
                        format!("{:.2}", p.avg_open_price),
                        av,
                    )
                } else {
                    (none_str.clone(), none_str.clone(), none_str.clone(), 0)
                };

            let total_pnl = row_data.long.map_or(0.0, |p| p.position_profit)
                + row_data.short.map_or(0.0, |p| p.position_profit);
            let total_margin = row_data.long.map_or(0.0, |p| p.use_margin)
                + row_data.short.map_or(0.0, |p| p.use_margin);

            let last_price_str = app
                .snapshot
                .quotes
                .iter()
                .find(|q| q.instrument_id == row_data.instrument_id)
                .map(|q| format!("{:.2}", q.last_price()))
                .unwrap_or_else(|| none_str.clone());

            let mut actions = div()
                .w(px(156.0))
                .flex_shrink_0()
                .flex()
                .justify_end()
                .gap(px(4.0));

            if row_data.long.is_some() {
                let inst_close = row_data.instrument_id.clone();
                actions = actions.child(
                    div()
                        .id(SharedString::from(format!("pos-close-long-{i}")))
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(theme.up_red_bg)
                        .border_1()
                        .border_color(theme.up_red)
                        .text_color(theme.up_red)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.close_position_one_click(
                                &inst_close,
                                Direction::Buy,
                                long_avail_vol,
                            );
                            cx.notify();
                        }))
                        .child(t!("tabs.action.close_long").into_owned()),
                );
            }
            if row_data.short.is_some() {
                let inst_close = row_data.instrument_id.clone();
                actions = actions.child(
                    div()
                        .id(SharedString::from(format!("pos-close-short-{i}")))
                        .px(px(6.0))
                        .py(px(1.0))
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(theme.down_green_bg)
                        .border_1()
                        .border_color(theme.down_green)
                        .text_color(theme.down_green)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.close_position_one_click(
                                &inst_close,
                                Direction::Sell,
                                short_avail_vol,
                            );
                            cx.notify();
                        }))
                        .child(t!("tabs.action.close_short").into_owned()),
                );
            }
            if row_data.long.is_some() ^ row_data.short.is_some() {
                let inst_rev = row_data.instrument_id.clone();
                let dir = if row_data.long.is_some() {
                    Direction::Buy
                } else {
                    Direction::Sell
                };
                actions = actions.child(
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
                            this.trigger_quick_action(PendingConfirmAction::ReversePosition(
                                inst_rev.clone(),
                                dir,
                            ));
                            cx.notify();
                        }))
                        .child(t!("tabs.action.reverse").into_owned()),
                );
            }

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
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                        if event.click_count() >= 2 {
                            this.open_chart_for(&inst_sel);
                        } else {
                            this.select_instrument(&inst_sel);
                        }
                        cx.notify();
                    }))
                    .child(cell_left(&row_data.instrument_id, 86.0, theme.text_primary, true))
                    .child(cell_left(row_data.exchange.as_code(), 56.0, theme.text_muted, false))
                    .child(cell_right(
                        &long_total_str,
                        62.0,
                        if row_data.long.is_some() {
                            theme.up_red
                        } else {
                            theme.text_muted
                        },
                        row_data.long.is_some(),
                    ))
                    .child(cell_right(
                        &long_avail_str,
                        62.0,
                        if row_data.long.is_some() {
                            theme.accent_cyan
                        } else {
                            theme.text_muted
                        },
                        row_data.long.is_some(),
                    ))
                    .child(cell_right(
                        &long_avg_str,
                        82.0,
                        if row_data.long.is_some() {
                            theme.text_secondary
                        } else {
                            theme.text_muted
                        },
                        false,
                    ))
                    .child(cell_right(
                        &short_total_str,
                        62.0,
                        if row_data.short.is_some() {
                            theme.down_green
                        } else {
                            theme.text_muted
                        },
                        row_data.short.is_some(),
                    ))
                    .child(cell_right(
                        &short_avail_str,
                        62.0,
                        if row_data.short.is_some() {
                            theme.accent_cyan
                        } else {
                            theme.text_muted
                        },
                        row_data.short.is_some(),
                    ))
                    .child(cell_right(
                        &short_avg_str,
                        82.0,
                        if row_data.short.is_some() {
                            theme.text_secondary
                        } else {
                            theme.text_muted
                        },
                        false,
                    ))
                    .child(cell_right(&last_price_str, 82.0, theme.text_primary, false))
                    .child(cell_right(
                        &format_signed_money(total_pnl),
                        112.0,
                        theme.pnl_color(total_pnl),
                        true,
                    ))
                    .child(cell_right(
                        &format!("{total_margin:.0}"),
                        98.0,
                        theme.text_secondary,
                        false,
                    ))
                    .child(actions),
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
            (t!("tabs.col.lot_id").into_owned(), 112.0, false),
            (t!("tabs.col.contract").into_owned(), 86.0, false),
            (t!("tabs.col.exchange").into_owned(), 58.0, false),
            (t!("tabs.col.direction").into_owned(), 56.0, false),
            (t!("tabs.col.type").into_owned(), 72.0, false),
            (t!("tabs.col.open_date").into_owned(), 92.0, false),
            (t!("tabs.col.volume").into_owned(), 68.0, true),
            (t!("tabs.col.open_price").into_owned(), 96.0, true),
            (t!("tabs.col.last_price").into_owned(), 96.0, true),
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
                    .child(cell_left(&d.trade_id, 112.0, theme.text_muted, false))
                    .child(cell_left(&d.instrument_id, 86.0, theme.text_primary, true))
                    .child(cell_left(d.exchange.as_code(), 58.0, theme.text_muted, false))
                    .child(cell_left(&dir_label, 56.0, dir_color, true))
                    .child(
                        div()
                            .w(px(72.0))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .pr(px(8.0))
                            .overflow_hidden()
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
                    .child(cell_left(&d.open_date, 92.0, theme.text_secondary, false))
                    .child(cell_right(&d.volume.to_string(), 68.0, theme.text_primary, true))
                    .child(cell_right(&format!("{:.2}", d.open_price), 96.0, theme.text_secondary, false))
                    .child(cell_right(&last_price_str, 96.0, theme.text_primary, false))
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
        let mut cell = div()
            .w(px(*w))
            .flex_shrink_0()
            .flex()
            .items_center()
            .pr(px(8.0))
            .overflow_hidden()
            .whitespace_nowrap();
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
        .flex_shrink_0()
        .flex()
        .items_center()
        .pr(px(8.0))
        .overflow_hidden()
        .whitespace_nowrap()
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
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .pr(px(8.0))
        .overflow_hidden()
        .whitespace_nowrap()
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
