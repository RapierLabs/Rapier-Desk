use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};
use rapier_core::{AutoOffsetPriority, Direction, resolve_order_price, round_to_tick};
use rust_i18n::t;

use crate::engine::types::{OffsetMode, TicketPricingMode, format_price};
use crate::ui::theme::{Theme, ThemePalette};
use crate::ui::{PendingConfirmAction, RapierDeskApp};

const PRICING_MODES: &[TicketPricingMode] = &[
    TicketPricingMode::Counterparty,
    TicketPricingMode::Queue,
    TicketPricingMode::Market,
    TicketPricingMode::Limit,
];

const OFFSET_MODES: &[OffsetMode] = &[
    OffsetMode::Auto,
    OffsetMode::Open,
    OffsetMode::Close,
    OffsetMode::CloseToday,
    OffsetMode::CloseYesterday,
];

pub fn render_order_ticket(
    app: &RapierDeskApp,
    _window: &mut Window,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let theme = Theme::current();
    let quote = app.selected_quote();
    let is_shfe_ine = quote
        .map(|q| q.exchange.requires_today_yesterday_offset())
        .unwrap_or(false);
    let is_pending = app.local_pending_token.is_some();

    let preview_price = match (app.selected_instrument_info(), quote) {
        (Some(inst), Some(q)) => {
            let core_mode = app.ticket_pricing.to_core_mode(
                app.ticket_limit_price,
                q.last_price(),
                inst.price_tick,
            );
            resolve_order_price(
                core_mode,
                app.ticket_direction,
                app.ticket_slippage_ticks,
                inst,
                &q.tick,
            )
            .map(|t| format_price(inst.ticks_to_price(t), inst.price_tick))
            .unwrap_or_else(|_| t!("common.none_placeholder").into_owned())
        }
        _ => t!("common.none_placeholder").into_owned(),
    };

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(24.0))
        .px(px(10.0))
        .bg(theme.bg_header)
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.text_secondary)
                        .child(t!("ticket.title").into_owned()),
                )
                .when(is_shfe_ine, |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(3.0))
                            .bg(theme.accent_amber_bg)
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.accent_amber)
                            .child(t!("ticket.td_yd_badge").into_owned()),
                    )
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(
                    quote
                        .map(|q| {
                            t!(
                                "ticket.contract_meta",
                                exch = q.exchange.as_code(),
                                tick = q.price_tick,
                                mult = q.volume_multiple
                            )
                            .into_owned()
                        })
                        .unwrap_or_else(|| t!("ticket.no_contract").into_owned()),
                ),
        );

    // Direction Toggle: Buy (Red) / Sell (Green)
    let is_buy = app.ticket_direction == Direction::Buy;
    let buy_hover = if is_buy {
        theme.up_red_hover
    } else {
        theme.bg_row_hover
    };
    let sell_hover = if !is_buy {
        theme.down_green_hover
    } else {
        theme.bg_row_hover
    };
    let dir_row = div()
        .flex()
        .gap(px(6.0))
        .child(
            div()
                .id("ticket-dir-buy")
                .flex_1()
                .h(px(25.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .cursor_pointer()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .bg(if is_buy {
                    theme.up_red_solid
                } else {
                    theme.bg_input
                })
                .border_1()
                .border_color(if is_buy {
                    theme.up_red
                } else {
                    theme.border
                })
                .text_color(if is_buy {
                    theme.text_on_solid
                } else {
                    theme.up_red
                })
                .hover(move |s| s.bg(buy_hover))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ticket_direction = Direction::Buy;
                    cx.notify();
                }))
                .child(t!("ticket.buy").into_owned()),
        )
        .child(
            div()
                .id("ticket-dir-sell")
                .flex_1()
                .h(px(25.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .cursor_pointer()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .bg(if !is_buy {
                    theme.down_green_solid
                } else {
                    theme.bg_input
                })
                .border_1()
                .border_color(if !is_buy {
                    theme.down_green
                } else {
                    theme.border
                })
                .text_color(if !is_buy {
                    theme.text_on_solid
                } else {
                    theme.down_green
                })
                .hover(move |s| s.bg(sell_hover))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ticket_direction = Direction::Sell;
                    cx.notify();
                }))
                .child(t!("ticket.sell").into_owned()),
        );

    // Offset Mode Selector
    let mut offset_row = div().flex().gap(px(3.0));
    for &mode in OFFSET_MODES {
        let active = app.ticket_offset == mode;
        let hover_bg = if active {
            theme.accent_cyan_bg
        } else {
            theme.bg_row_hover
        };
        offset_row = offset_row.child(
            div()
                .id(SharedString::from(format!("offset-{}", mode.label())))
                .flex_1()
                .h(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.0))
                .cursor_pointer()
                .text_xs()
                .font_weight(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .bg(if active {
                    theme.accent_cyan_bg
                } else {
                    theme.bg_input
                })
                .border_1()
                .border_color(if active {
                    theme.accent_cyan
                } else {
                    theme.border
                })
                .text_color(if active {
                    theme.accent_cyan
                } else {
                    theme.text_secondary
                })
                .hover(move |s| s.bg(hover_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ticket_offset = mode;
                    cx.notify();
                }))
                .child(offset_mode_label(mode)),
        );
    }

    // SHFE/INE Auto-close priority toggle
    let row_hover = theme.bg_row_hover;
    let priority_row = div()
        .flex()
        .items_center()
        .justify_between()
        .text_xs()
        .child(
            div()
                .text_color(theme.text_muted)
                .child(t!("ticket.auto_priority_label").into_owned()),
        )
        .child(
            div()
                .id("toggle-auto-priority")
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(3.0))
                .cursor_pointer()
                .bg(theme.bg_input)
                .border_1()
                .border_color(theme.border_strong)
                .text_color(theme.accent_amber)
                .hover(move |s| s.bg(row_hover))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.config.auto_offset_priority = match this.config.auto_offset_priority {
                        AutoOffsetPriority::CloseYesterdayFirst => {
                            AutoOffsetPriority::CloseTodayFirst
                        }
                        AutoOffsetPriority::CloseTodayFirst => {
                            AutoOffsetPriority::CloseYesterdayFirst
                        }
                    };
                    this.persist_config_async();
                    cx.notify();
                }))
                .child(priority_label(app.config.auto_offset_priority)),
        );

    // Pricing Mode Selector
    let mut pricing_row = div().flex().gap(px(3.0));
    for &mode in PRICING_MODES {
        let active = app.ticket_pricing == mode;
        let hover_bg = if active {
            theme.accent_cyan_bg
        } else {
            theme.bg_row_hover
        };
        pricing_row = pricing_row.child(
            div()
                .id(SharedString::from(format!("pricing-{}", mode.label())))
                .flex_1()
                .h(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(3.0))
                .cursor_pointer()
                .text_xs()
                .bg(if active {
                    theme.accent_cyan_bg
                } else {
                    theme.bg_input
                })
                .border_1()
                .border_color(if active {
                    theme.accent_cyan
                } else {
                    theme.border
                })
                .text_color(if active {
                    theme.accent_cyan
                } else {
                    theme.text_secondary
                })
                .hover(move |s| s.bg(hover_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ticket_pricing = mode;
                    if mode == TicketPricingMode::Limit
                        && this.ticket_limit_price.is_none()
                        && let Some(q) = this.selected_quote()
                    {
                        this.ticket_limit_price = Some(q.last_price());
                    }
                    cx.notify();
                }))
                .child(pricing_mode_label(mode)),
        );
    }

    // Price & Slippage (±N ticks) Stepper Row
    let price_and_slippage_row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(t!("ticket.price").into_owned()),
                )
                .child(
                    div()
                        .id("price-dec")
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .hover(move |s| s.bg(row_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(q) = this.selected_quote().cloned() {
                                let base = this.ticket_limit_price.unwrap_or(q.last_price());
                                this.ticket_pricing = TicketPricingMode::Limit;
                                this.ticket_limit_price = Some(
                                    round_to_tick(base - q.price_tick, q.price_tick)
                                        .max(q.tick.lower_limit_price),
                                );
                                cx.notify();
                            }
                        }))
                        .child("-"),
                )
                .child(
                    div()
                        .w(px(72.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(theme.border_strong)
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(preview_price),
                )
                .child(
                    div()
                        .id("price-inc")
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .hover(move |s| s.bg(row_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(q) = this.selected_quote().cloned() {
                                let base = this.ticket_limit_price.unwrap_or(q.last_price());
                                this.ticket_pricing = TicketPricingMode::Limit;
                                this.ticket_limit_price = Some(
                                    round_to_tick(base + q.price_tick, q.price_tick)
                                        .min(q.tick.upper_limit_price),
                                );
                                cx.notify();
                            }
                        }))
                        .child("+"),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(t!("ticket.slippage").into_owned()),
                )
                .child(
                    div()
                        .id("slip-dec")
                        .w(px(20.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .hover(move |s| s.bg(row_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ticket_slippage_ticks = (this.ticket_slippage_ticks - 1).max(-20);
                            cx.notify();
                        }))
                        .child("-"),
                )
                .child(
                    div()
                        .w(px(34.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.accent_cyan)
                        .child(format!("{:+}t", app.ticket_slippage_ticks)),
                )
                .child(
                    div()
                        .id("slip-inc")
                        .w(px(20.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .hover(move |s| s.bg(row_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ticket_slippage_ticks = (this.ticket_slippage_ticks + 1).min(20);
                            cx.notify();
                        }))
                        .child("+"),
                ),
        );

    // Volume Row + Presets + Max-Volume Guardrail
    let accent_cyan = theme.accent_cyan;
    let vol_row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(t!("ticket.lots").into_owned()),
                )
                .child(
                    div()
                        .id("vol-dec")
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .hover(move |s| s.bg(row_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ticket_volume = (this.ticket_volume - 1).max(1);
                            cx.notify();
                        }))
                        .child("-"),
                )
                .child(
                    div()
                        .w(px(42.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(if app.ticket_volume > app.config.max_order_volume {
                            theme.up_red
                        } else {
                            theme.border_strong
                        })
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(app.ticket_volume.to_string()),
                )
                .child(
                    div()
                        .id("vol-inc")
                        .w(px(22.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.text_primary)
                        .hover(move |s| s.bg(row_hover))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ticket_volume = (this.ticket_volume + 1).min(999);
                            cx.notify();
                        }))
                        .child("+"),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(3.0))
                .children([1, 2, 5, 10].into_iter().map(|preset| {
                    div()
                        .id(SharedString::from(format!("vol-preset-{preset}")))
                        .px(px(6.0))
                        .h(px(22.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(3.0))
                        .cursor_pointer()
                        .bg(theme.bg_input)
                        .border_1()
                        .border_color(theme.border)
                        .text_xs()
                        .text_color(theme.text_secondary)
                        .hover(move |s| s.border_color(accent_cyan).bg(row_hover))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.ticket_volume = preset;
                            cx.notify();
                        }))
                        .child(preset.to_string())
                }))
                .child(
                    div()
                        .ml(px(2.0))
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(
                            t!("ticket.max_lots", max = app.config.max_order_volume).into_owned(),
                        ),
                ),
        );

    // Primary Submit Button with local Pending double-click guard
    let submit_label = if is_pending {
        t!("ticket.pending").into_owned()
    } else {
        let offset = offset_mode_label(app.ticket_offset);
        if is_buy {
            t!(
                "ticket.submit_buy",
                instrument = &app.selected_instrument,
                volume = app.ticket_volume,
                offset = offset
            )
            .into_owned()
        } else {
            t!(
                "ticket.submit_sell",
                instrument = &app.selected_instrument,
                volume = app.ticket_volume,
                offset = offset
            )
            .into_owned()
        }
    };

    let submit_hover = if is_pending {
        theme.accent_amber_bg
    } else if is_buy {
        theme.up_red_hover
    } else {
        theme.down_green_hover
    };
    let submit_btn = div()
        .id("ticket-submit-order")
        .w_full()
        .h(px(30.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .cursor_pointer()
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .bg(if is_pending {
            theme.accent_amber_bg
        } else if is_buy {
            theme.up_red_solid
        } else {
            theme.down_green_solid
        })
        .border_1()
        .border_color(if is_pending {
            theme.accent_amber
        } else if is_buy {
            theme.up_red
        } else {
            theme.down_green
        })
        .text_color(if is_pending {
            theme.accent_amber
        } else {
            theme.text_on_solid
        })
        .hover(move |s| s.bg(submit_hover))
        .on_click(cx.listener(|this, _, _, cx| {
            this.submit_current_ticket();
            cx.notify();
        }))
        .child(submit_label);

    // Quick Actions Bar + Optional Double-Confirm Toggle
    let quick_actions_row1 = div()
        .flex()
        .gap(px(4.0))
        .child(quick_btn(
            "qa-cancel-contract",
            t!("ticket.cancel_contract").into_owned(),
            theme.bg_input,
            theme.text_secondary,
            &theme,
            cx.listener(|this, _, _, cx| {
                this.trigger_quick_action(PendingConfirmAction::CancelByContract(
                    this.selected_instrument.clone(),
                ));
                cx.notify();
            }),
        ))
        .child(quick_btn(
            "qa-cancel-all",
            t!("ticket.cancel_all").into_owned(),
            theme.bg_input,
            theme.accent_amber,
            &theme,
            cx.listener(|this, _, _, cx| {
                this.trigger_quick_action(PendingConfirmAction::CancelAll);
                cx.notify();
            }),
        ));

    let quick_actions_row2 = div()
        .flex()
        .gap(px(4.0))
        .child(quick_btn(
            "qa-reverse",
            t!("ticket.reverse").into_owned(),
            theme.bg_input,
            theme.accent_cyan,
            &theme,
            cx.listener(|this, _, _, cx| {
                this.trigger_reverse_selected();
                cx.notify();
            }),
        ))
        .child(quick_btn(
            "qa-close-all",
            t!("ticket.close_all").into_owned(),
            theme.up_red_bg,
            theme.up_red,
            &theme,
            cx.listener(|this, _, _, cx| {
                this.trigger_quick_action(PendingConfirmAction::CloseAll);
                cx.notify();
            }),
        ));

    let confirm_toggle = div()
        .flex()
        .items_center()
        .justify_between()
        .text_xs()
        .child(
            div()
                .text_color(theme.text_muted)
                .child(t!("ticket.double_confirm_guard").into_owned()),
        )
        .child(
            div()
                .id("toggle-double-confirm")
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(3.0))
                .cursor_pointer()
                .bg(if app.config.confirm_quick_actions {
                    theme.accent_cyan_bg
                } else {
                    theme.bg_input
                })
                .border_1()
                .border_color(if app.config.confirm_quick_actions {
                    theme.accent_cyan
                } else {
                    theme.border
                })
                .text_color(if app.config.confirm_quick_actions {
                    theme.accent_cyan
                } else {
                    theme.text_muted
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.config.confirm_quick_actions = !this.config.confirm_quick_actions;
                    this.persist_config_async();
                    cx.notify();
                }))
                .child(if app.config.confirm_quick_actions {
                    t!("common.on").into_owned()
                } else {
                    t!("common.off").into_owned()
                }),
        );

    // Inline confirmation bar when Double-Confirm is triggered
    let confirm_yes_hover = theme.up_red_hover;
    let confirm_bar = app.pending_confirm.as_ref().map(|action| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .p(px(6.0))
            .rounded(px(4.0))
            .bg(theme.accent_amber_bg)
            .border_1()
            .border_color(theme.accent_amber)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.accent_amber)
                    .child(t!("ticket.confirm_prompt", action = action.label()).into_owned()),
            )
            .child(
                div()
                    .flex()
                    .gap(px(4.0))
                    .child(
                        div()
                            .id("confirm-action-yes")
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .cursor_pointer()
                            .bg(theme.up_red_solid)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.text_on_solid)
                            .hover(move |s| s.bg(confirm_yes_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.execute_pending_confirm();
                                cx.notify();
                            }))
                            .child(t!("common.yes").into_owned()),
                    )
                    .child(
                        div()
                            .id("confirm-action-no")
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .cursor_pointer()
                            .bg(theme.bg_input)
                            .border_1()
                            .border_color(theme.border)
                            .text_xs()
                            .text_color(theme.text_secondary)
                            .hover(move |s| s.bg(row_hover))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pending_confirm = None;
                                cx.notify();
                            }))
                            .child(t!("common.no").into_owned()),
                    ),
            )
    });

    div()
        .flex()
        .flex_col()
        .flex_1()
        .w_full()
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border)
        .rounded(px(4.0))
        .overflow_hidden()
        .child(header)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(5.0))
                .p(px(8.0))
                .child(dir_row)
                .child(offset_row)
                .child(priority_row)
                .child(pricing_row)
                .child(price_and_slippage_row)
                .child(vol_row)
                .child(submit_btn)
                .child(div().h(px(1.0)).w_full().bg(theme.border))
                .child(quick_actions_row1)
                .child(quick_actions_row2)
                .child(confirm_toggle)
                .children(confirm_bar),
        )
        .into_any_element()
}

fn quick_btn(
    id: &'static str,
    label: String,
    bg: gpui::Rgba,
    text_color: gpui::Rgba,
    theme: &ThemePalette,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let hover_border = theme.accent_cyan;
    div()
        .id(id)
        .flex_1()
        .h(px(24.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.0))
        .cursor_pointer()
        .bg(bg)
        .border_1()
        .border_color(theme.border_strong)
        .hover(move |s| s.border_color(hover_border))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(text_color)
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

fn offset_mode_label(mode: OffsetMode) -> String {
    match mode {
        OffsetMode::Auto => t!("common.offset.auto").into_owned(),
        OffsetMode::Open => t!("common.offset.open").into_owned(),
        OffsetMode::Close => t!("common.offset.close").into_owned(),
        OffsetMode::CloseToday => t!("common.offset.close_today").into_owned(),
        OffsetMode::CloseYesterday => t!("common.offset.close_yesterday").into_owned(),
    }
}

fn pricing_mode_label(mode: TicketPricingMode) -> String {
    match mode {
        TicketPricingMode::Counterparty => t!("ticket.pricing.counterparty").into_owned(),
        TicketPricingMode::Queue => t!("ticket.pricing.queue").into_owned(),
        TicketPricingMode::Market => t!("ticket.pricing.market").into_owned(),
        TicketPricingMode::Limit => t!("ticket.pricing.limit").into_owned(),
    }
}

fn priority_label(priority: AutoOffsetPriority) -> String {
    match priority {
        AutoOffsetPriority::CloseYesterdayFirst => t!("ticket.priority_yd_first").into_owned(),
        AutoOffsetPriority::CloseTodayFirst => t!("ticket.priority_td_first").into_owned(),
    }
}
