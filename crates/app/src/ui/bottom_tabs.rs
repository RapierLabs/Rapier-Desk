use std::ops::Range;

use gpui::{
    AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px, uniform_list,
};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::tab::{Tab, TabBar};
use rapier_core::{Direction, OffsetFlag, OrderStatus};
use rust_i18n::t;

use crate::engine::types::{EngineCommand, format_price};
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
    let visible_positions_count = app
        .snapshot
        .position_summaries
        .iter()
        .filter(|p| p.total_volume > 0)
        .count();
    let counts = [
        visible_positions_count,
        app.snapshot.position_details.len(),
        app.snapshot.active_orders.len(),
        app.snapshot.all_orders.len(),
        app.snapshot.trades.len(),
    ];

    let tab_bar =
        TabBar::new("bottom-dock-tabs")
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
        BottomTab::PositionDetail => render_position_detail(app, &theme, cx),
        BottomTab::WorkingOrders => render_working_orders(app, &theme, cx),
        BottomTab::AllOrders => render_all_orders(app, &theme, cx),
        BottomTab::Trades => render_trades(app, &theme, cx),
    };

    div()
        .flex()
        .flex_col()
        .flex_shrink_0()
        .w_full()
        .h(px(188.0))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border)
        .rounded(px(4.0))
        .overflow_hidden()
        .child(div().flex_shrink_0().child(tab_bar))
        .child(body)
        .into_any_element()
}

fn render_position_summary(
    app: &RapierDeskApp,
    theme: &ThemePalette,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let header = table_header(
        &[
            (t!("tabs.col.contract").into_owned(), 96.0, false),
            (t!("tabs.col.long_short").into_owned(), 64.0, false),
            (t!("tabs.col.volume").into_owned(), 72.0, true),
            (t!("tabs.col.available").into_owned(), 72.0, true),
            (t!("tabs.col.frozen").into_owned(), 72.0, true),
            (t!("tabs.col.avg_position_price").into_owned(), 96.0, true),
            (t!("tabs.col.last").into_owned(), 96.0, true),
            (t!("tabs.col.unrealized_pnl").into_owned(), 124.0, true),
            (t!("tabs.col.actions").into_owned(), 124.0, true),
        ],
        theme,
    );

    let row_count = app
        .snapshot
        .position_summaries
        .iter()
        .filter(|p| p.total_volume > 0)
        .count();

    let body: AnyElement = if row_count == 0 {
        empty_row(&t!("tabs.empty.positions"), theme)
    } else {
        uniform_list(
            "pos-summary-list",
            row_count,
            cx.processor(move |this, range: Range<usize>, _window, cx| {
                let row_theme = Theme::current();
                let row_hover = row_theme.bg_row_hover;
                let none_str = t!("common.none_placeholder").into_owned();
                let visible: Vec<_> = this
                    .snapshot
                    .position_summaries
                    .iter()
                    .filter(|p| p.total_volume > 0)
                    .collect();
                let mut items = Vec::with_capacity(range.len());
                for i in range {
                    let Some(&pos) = visible.get(i) else {
                        continue;
                    };
                    let inst_sel = pos.instrument_id.clone();
                    let inst_close = pos.instrument_id.clone();
                    let inst_rev = pos.instrument_id.clone();
                    let dir = pos.direction;
                    let avail_vol = pos.available_volume();

                    let (dir_label, dir_color) = match dir {
                        Direction::Buy => (t!("common.dir.long").into_owned(), row_theme.up_red),
                        Direction::Sell => {
                            (t!("common.dir.short").into_owned(), row_theme.down_green)
                        }
                    };
                    let frozen_color = if pos.frozen_volume > 0 {
                        row_theme.accent_amber
                    } else {
                        row_theme.text_muted
                    };
                    let last_price_str = this
                        .snapshot
                        .quotes
                        .iter()
                        .find(|q| q.instrument_id == pos.instrument_id)
                        .map(|q| format_price(q.last_price(), q.price_tick))
                        .unwrap_or_else(|| none_str.clone());

                    let actions = div()
                        .w(px(124.0))
                        .flex_shrink_0()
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
                                .bg(if dir == Direction::Buy {
                                    row_theme.up_red_bg
                                } else {
                                    row_theme.down_green_bg
                                })
                                .border_1()
                                .border_color(dir_color)
                                .text_color(dir_color)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.close_position_one_click(&inst_close, dir, avail_vol);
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
                                .bg(row_theme.accent_cyan_bg)
                                .border_1()
                                .border_color(row_theme.accent_cyan)
                                .text_color(row_theme.accent_cyan)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.trigger_quick_action(
                                        PendingConfirmAction::ReversePosition(
                                            inst_rev.clone(),
                                            dir,
                                        ),
                                    );
                                    cx.notify();
                                }))
                                .child(t!("tabs.action.reverse").into_owned()),
                        );

                    items.push(
                        div()
                            .id(SharedString::from(format!("pos-sum-{i}")))
                            .flex()
                            .items_center()
                            .h(px(26.0))
                            .px(px(8.0))
                            .bg(if i.is_multiple_of(2) {
                                row_theme.bg_panel
                            } else {
                                row_theme.bg_panel_alt
                            })
                            .border_b_1()
                            .border_color(row_theme.border)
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
                            .child(cell_left(
                                &pos.instrument_id,
                                96.0,
                                row_theme.text_primary,
                                true,
                            ))
                            .child(cell_left(&dir_label, 64.0, dir_color, true))
                            .child(cell_right(
                                &pos.total_volume.to_string(),
                                72.0,
                                row_theme.text_primary,
                                true,
                            ))
                            .child(cell_right(
                                &avail_vol.to_string(),
                                72.0,
                                row_theme.accent_cyan,
                                true,
                            ))
                            .child(cell_right(
                                &pos.frozen_volume.to_string(),
                                72.0,
                                frozen_color,
                                false,
                            ))
                            .child(cell_right(
                                &format!("{:.2}", pos.avg_open_price),
                                96.0,
                                row_theme.text_secondary,
                                false,
                            ))
                            .child(cell_right(
                                &last_price_str,
                                96.0,
                                row_theme.text_primary,
                                false,
                            ))
                            .child(cell_right(
                                &format_signed_money(pos.position_profit),
                                124.0,
                                row_theme.pnl_color(pos.position_profit),
                                true,
                            ))
                            .child(actions),
                    );
                }
                items
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .child(header)
        .child(body)
        .into_any_element()
}

fn render_position_detail(
    app: &RapierDeskApp,
    theme: &ThemePalette,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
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

    let row_count = app.snapshot.position_details.len();
    let body: AnyElement = if row_count == 0 {
        empty_row(&t!("tabs.empty.position_details"), theme)
    } else {
        uniform_list(
            "pos-detail-list",
            row_count,
            cx.processor(move |this, range: Range<usize>, _window, _cx| {
                let row_theme = Theme::current();
                let none_str = t!("common.none_placeholder").into_owned();
                let mut items = Vec::with_capacity(range.len());
                for i in range {
                    let Some(d) = this.snapshot.position_details.get(i) else {
                        continue;
                    };
                    let is_today = d.is_today();
                    let last_price_str = this
                        .snapshot
                        .quotes
                        .iter()
                        .find(|q| q.instrument_id == d.instrument_id)
                        .map(|q| format_price(q.last_price(), q.price_tick))
                        .unwrap_or_else(|| none_str.clone());
                    let dir_color = if d.direction == Direction::Buy {
                        row_theme.up_red
                    } else {
                        row_theme.down_green
                    };
                    let dir_label = if d.direction == Direction::Buy {
                        t!("common.dir.long").into_owned()
                    } else {
                        t!("common.dir.short").into_owned()
                    };
                    items.push(
                        div()
                            .flex()
                            .items_center()
                            .h(px(25.0))
                            .px(px(8.0))
                            .bg(if i.is_multiple_of(2) {
                                row_theme.bg_panel
                            } else {
                                row_theme.bg_panel_alt
                            })
                            .border_b_1()
                            .border_color(row_theme.border)
                            .text_xs()
                            .child(cell_left(&d.trade_id, 112.0, row_theme.text_muted, false))
                            .child(cell_left(
                                &d.instrument_id,
                                86.0,
                                row_theme.text_primary,
                                true,
                            ))
                            .child(cell_left(
                                d.exchange.as_code(),
                                58.0,
                                row_theme.text_muted,
                                false,
                            ))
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
                                                row_theme.accent_cyan_bg
                                            } else {
                                                row_theme.accent_amber_bg
                                            })
                                            .text_color(if is_today {
                                                row_theme.accent_cyan
                                            } else {
                                                row_theme.accent_amber
                                            })
                                            .child(if is_today {
                                                t!("tabs.badge.today").into_owned()
                                            } else {
                                                t!("tabs.badge.yesterday").into_owned()
                                            }),
                                    ),
                            )
                            .child(cell_left(
                                &d.open_date,
                                92.0,
                                row_theme.text_secondary,
                                false,
                            ))
                            .child(cell_right(
                                &d.volume.to_string(),
                                68.0,
                                row_theme.text_primary,
                                true,
                            ))
                            .child(cell_right(
                                &format!("{:.2}", d.open_price),
                                96.0,
                                row_theme.text_secondary,
                                false,
                            ))
                            .child(cell_right(
                                &last_price_str,
                                96.0,
                                row_theme.text_primary,
                                false,
                            ))
                            .child(cell_right(
                                &format_signed_money(d.position_profit),
                                120.0,
                                row_theme.pnl_color(d.position_profit),
                                true,
                            )),
                    );
                }
                items
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .child(header)
        .child(body)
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

    let row_count = app.snapshot.active_orders.len();
    let body: AnyElement = if row_count == 0 {
        empty_row(&t!("tabs.empty.working_orders"), theme)
    } else {
        uniform_list(
            "working-orders-list",
            row_count,
            cx.processor(move |this, range: Range<usize>, _window, cx| {
                let row_theme = Theme::current();
                let mut items = Vec::with_capacity(range.len());
                for i in range {
                    let Some(ord) = this.snapshot.active_orders.get(i) else {
                        continue;
                    };
                    let order_ref = ord.order_ref.clone();
                    let order_sys_id = ord.order_sys_id.clone().unwrap_or_default();
                    let front_id = ord.front_id;
                    let session_id = ord.session_id;
                    let dir_color = if ord.direction == Direction::Buy {
                        row_theme.up_red
                    } else {
                        row_theme.down_green
                    };
                    let dir_label = if ord.direction == Direction::Buy {
                        t!("common.dir.buy").into_owned()
                    } else {
                        t!("common.dir.sell").into_owned()
                    };
                    let offset_text = offset_label(ord.offset);
                    let status_text = localized_order_status(ord.status);
                    items.push(
                        div()
                            .flex()
                            .items_center()
                            .h(px(26.0))
                            .px(px(8.0))
                            .bg(if i.is_multiple_of(2) {
                                row_theme.bg_panel
                            } else {
                                row_theme.bg_panel_alt
                            })
                            .border_b_1()
                            .border_color(row_theme.border)
                            .text_xs()
                            .child(cell_left(&ord.order_ref, 84.0, row_theme.text_muted, false))
                            .child(cell_left(
                                &ord.instrument_id,
                                84.0,
                                row_theme.text_primary,
                                true,
                            ))
                            .child(cell_left(
                                ord.exchange.as_code(),
                                56.0,
                                row_theme.text_muted,
                                false,
                            ))
                            .child(cell_left(&dir_label, 54.0, dir_color, true))
                            .child(cell_left(
                                &offset_text,
                                78.0,
                                row_theme.text_secondary,
                                false,
                            ))
                            .child(cell_right(
                                &format!("{:.2}", ord.limit_price()),
                                86.0,
                                row_theme.text_primary,
                                true,
                            ))
                            .child(cell_right(
                                &format!("{} / {}", ord.volume_traded, ord.volume_total_original),
                                88.0,
                                row_theme.text_secondary,
                                false,
                            ))
                            .child(cell_left(&status_text, 84.0, row_theme.accent_amber, true))
                            .child(cell_left(
                                &ord.insert_time,
                                76.0,
                                row_theme.text_muted,
                                false,
                            ))
                            .child(
                                div().w(px(80.0)).flex().justify_end().child(
                                    div()
                                        .id(SharedString::from(format!("cancel-ord-{i}")))
                                        .px(px(8.0))
                                        .py(px(1.0))
                                        .rounded(px(3.0))
                                        .cursor_pointer()
                                        .bg(row_theme.up_red_bg)
                                        .border_1()
                                        .border_color(row_theme.up_red)
                                        .text_color(row_theme.up_red)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.send_cmd(EngineCommand::CancelOrder {
                                                front_id,
                                                session_id,
                                                order_ref: order_ref.clone(),
                                                order_sys_id: order_sys_id.clone(),
                                            });
                                            cx.notify();
                                        }))
                                        .child(t!("tabs.action.cancel").into_owned()),
                                ),
                            ),
                    );
                }
                items
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .child(header)
        .child(body)
        .into_any_element()
}

fn render_all_orders(
    app: &RapierDeskApp,
    theme: &ThemePalette,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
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

    let row_count = app.snapshot.all_orders.len();
    let body: AnyElement = if row_count == 0 {
        empty_row(&t!("tabs.empty.all_orders"), theme)
    } else {
        uniform_list(
            "all-orders-list",
            row_count,
            cx.processor(move |this, range: Range<usize>, _window, _cx| {
                let row_theme = Theme::current();
                let mut items = Vec::with_capacity(range.len());
                for i in range {
                    let Some(ord) = this.snapshot.all_orders.get(i) else {
                        continue;
                    };
                    let status_color = match ord.status {
                        OrderStatus::AllTraded => row_theme.down_green,
                        OrderStatus::Accepted
                        | OrderStatus::PartTradedQueueing
                        | OrderStatus::PendingSubmit => row_theme.accent_amber,
                        OrderStatus::Canceled | OrderStatus::PartTradedNotQueueing => {
                            row_theme.text_muted
                        }
                        OrderStatus::Rejected | OrderStatus::Unknown => row_theme.up_red,
                    };
                    let dir_label = if ord.direction == Direction::Buy {
                        t!("common.dir.buy").into_owned()
                    } else {
                        t!("common.dir.sell").into_owned()
                    };
                    let offset_text = offset_label(ord.offset);
                    let status_text = localized_order_status(ord.status);
                    items.push(
                        div()
                            .flex()
                            .items_center()
                            .h(px(25.0))
                            .px(px(8.0))
                            .bg(if i.is_multiple_of(2) {
                                row_theme.bg_panel
                            } else {
                                row_theme.bg_panel_alt
                            })
                            .border_b_1()
                            .border_color(row_theme.border)
                            .text_xs()
                            .child(cell_left(&ord.order_ref, 84.0, row_theme.text_muted, false))
                            .child(cell_left(
                                &ord.instrument_id,
                                84.0,
                                row_theme.text_primary,
                                true,
                            ))
                            .child(cell_left(
                                &dir_label,
                                54.0,
                                if ord.direction == Direction::Buy {
                                    row_theme.up_red
                                } else {
                                    row_theme.down_green
                                },
                                true,
                            ))
                            .child(cell_left(
                                &offset_text,
                                78.0,
                                row_theme.text_secondary,
                                false,
                            ))
                            .child(cell_right(
                                &format!("{:.2}", ord.limit_price()),
                                86.0,
                                row_theme.text_primary,
                                false,
                            ))
                            .child(cell_right(
                                &format!("{} / {}", ord.volume_traded, ord.volume_total_original),
                                88.0,
                                row_theme.text_secondary,
                                false,
                            ))
                            .child(cell_left(&status_text, 80.0, status_color, true))
                            .child(cell_left(
                                &ord.insert_time,
                                76.0,
                                row_theme.text_muted,
                                false,
                            ))
                            .child(cell_left(
                                &ord.status_msg,
                                280.0,
                                row_theme.text_secondary,
                                false,
                            )),
                    );
                }
                items
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .child(header)
        .child(body)
        .into_any_element()
}

fn render_trades(
    app: &RapierDeskApp,
    theme: &ThemePalette,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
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

    let row_count = app.snapshot.trades.len();
    let body: AnyElement = if row_count == 0 {
        empty_row(&t!("tabs.empty.trades"), theme)
    } else {
        uniform_list(
            "trades-list",
            row_count,
            cx.processor(move |this, range: Range<usize>, _window, _cx| {
                let row_theme = Theme::current();
                let mut items = Vec::with_capacity(range.len());
                for i in range {
                    let Some(tr) = this.snapshot.trades.get(i) else {
                        continue;
                    };
                    let dir_label = if tr.direction == Direction::Buy {
                        t!("common.dir.buy").into_owned()
                    } else {
                        t!("common.dir.sell").into_owned()
                    };
                    let offset_text = offset_label(tr.offset);
                    items.push(
                        div()
                            .flex()
                            .items_center()
                            .h(px(25.0))
                            .px(px(8.0))
                            .bg(if i.is_multiple_of(2) {
                                row_theme.bg_panel
                            } else {
                                row_theme.bg_panel_alt
                            })
                            .border_b_1()
                            .border_color(row_theme.border)
                            .text_xs()
                            .child(cell_left(&tr.trade_id, 86.0, row_theme.accent_cyan, false))
                            .child(cell_left(&tr.order_ref, 84.0, row_theme.text_muted, false))
                            .child(cell_left(
                                &tr.instrument_id,
                                84.0,
                                row_theme.text_primary,
                                true,
                            ))
                            .child(cell_left(
                                tr.exchange.as_code(),
                                56.0,
                                row_theme.text_muted,
                                false,
                            ))
                            .child(cell_left(
                                &dir_label,
                                54.0,
                                if tr.direction == Direction::Buy {
                                    row_theme.up_red
                                } else {
                                    row_theme.down_green
                                },
                                true,
                            ))
                            .child(cell_left(
                                &offset_text,
                                78.0,
                                row_theme.text_secondary,
                                false,
                            ))
                            .child(cell_right(
                                &format!("{:.2}", tr.price),
                                90.0,
                                row_theme.text_primary,
                                true,
                            ))
                            .child(cell_right(
                                &tr.volume.to_string(),
                                64.0,
                                row_theme.text_primary,
                                true,
                            ))
                            .child(cell_right(
                                &tr.trade_date,
                                84.0,
                                row_theme.text_muted,
                                false,
                            ))
                            .child(cell_right(
                                &tr.trade_time,
                                84.0,
                                row_theme.text_secondary,
                                false,
                            )),
                    );
                }
                items
            }),
        )
        .flex_1()
        .min_h_0()
        .w_full()
        .into_any_element()
    };

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .child(header)
        .child(body)
        .into_any_element()
}

fn table_header(cols: &[(String, f32, bool)], theme: &ThemePalette) -> AnyElement {
    let mut row = div()
        .flex()
        .items_center()
        .flex_shrink_0()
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
