use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};
use rapier_core::{AutoOffsetPriority, Direction, resolve_order_price, round_to_tick};

use crate::engine::types::{
    OffsetMode, TicketPricingMode, auto_priority_label, format_price,
};
use crate::ui::theme::Theme;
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
            .unwrap_or_else(|_| "--".to_owned())
        }
        _ => "--".to_owned(),
    };

    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(24.0))
        .px(px(10.0))
        .bg(Theme::bg_header())
        .border_b_1()
        .border_color(Theme::border())
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_secondary())
                        .child("ORDER TICKET 下单板"),
                )
                .when(is_shfe_ine, |el| {
                    el.child(
                        div()
                            .px(px(5.0))
                            .py(px(1.0))
                            .rounded(px(3.0))
                            .bg(Theme::accent_amber_bg())
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(Theme::accent_amber())
                            .child("TD/YD"),
                    )
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(Theme::text_muted())
                .child(
                    quote
                        .map(|q| {
                            format!(
                                "{} · Tick {} · x{}",
                                q.exchange.as_code(),
                                q.price_tick,
                                q.volume_multiple
                            )
                        })
                        .unwrap_or_else(|| "No Contract".to_owned()),
                ),
        );

    // Direction Toggle: Buy (Red) / Sell (Green)
    let is_buy = app.ticket_direction == Direction::Buy;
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
                    Theme::up_red_solid()
                } else {
                    Theme::bg_input()
                })
                .border_1()
                .border_color(if is_buy {
                    Theme::up_red()
                } else {
                    Theme::border()
                })
                .text_color(if is_buy {
                    Theme::text_primary()
                } else {
                    Theme::up_red()
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ticket_direction = Direction::Buy;
                    cx.notify();
                }))
                .child("BUY 买多 (F1)"),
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
                    Theme::down_green_solid()
                } else {
                    Theme::bg_input()
                })
                .border_1()
                .border_color(if !is_buy {
                    Theme::down_green()
                } else {
                    Theme::border()
                })
                .text_color(if !is_buy {
                    Theme::text_primary()
                } else {
                    Theme::down_green()
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.ticket_direction = Direction::Sell;
                    cx.notify();
                }))
                .child("SELL 卖空 (F2)"),
        );

    // Offset Mode Selector
    let mut offset_row = div().flex().gap(px(3.0));
    for &mode in OFFSET_MODES {
        let active = app.ticket_offset == mode;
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
                    Theme::accent_cyan_bg()
                } else {
                    Theme::bg_input()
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
                    this.ticket_offset = mode;
                    cx.notify();
                }))
                .child(mode.label()),
        );
    }

    // SHFE/INE Auto-close priority toggle
    let priority_row = div()
        .flex()
        .items_center()
        .justify_between()
        .text_xs()
        .child(
            div()
                .text_color(Theme::text_muted())
                .child("SHFE/INE Auto Priority"),
        )
        .child(
            div()
                .id("toggle-auto-priority")
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(3.0))
                .cursor_pointer()
                .bg(Theme::bg_input())
                .border_1()
                .border_color(Theme::border_strong())
                .text_color(Theme::accent_amber())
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
                .child(auto_priority_label(app.config.auto_offset_priority)),
        );

    // Pricing Mode Selector
    let mut pricing_row = div().flex().gap(px(3.0));
    for &mode in PRICING_MODES {
        let active = app.ticket_pricing == mode;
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
                    Theme::accent_cyan_bg()
                } else {
                    Theme::bg_input()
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
                    this.ticket_pricing = mode;
                    if mode == TicketPricingMode::Limit
                        && this.ticket_limit_price.is_none()
                        && let Some(q) = this.selected_quote()
                    {
                        this.ticket_limit_price = Some(q.last_price());
                    }
                    cx.notify();
                }))
                .child(mode.short_cn()),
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
                        .text_color(Theme::text_muted())
                        .child("Price"),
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
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(Theme::border())
                        .text_xs()
                        .text_color(Theme::text_primary())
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
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(Theme::border_strong())
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(Theme::text_primary())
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
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(Theme::border())
                        .text_xs()
                        .text_color(Theme::text_primary())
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
                        .text_color(Theme::text_muted())
                        .child("Slip"),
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
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(Theme::border())
                        .text_xs()
                        .text_color(Theme::text_primary())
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
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(Theme::border())
                        .text_xs()
                        .text_color(Theme::accent_cyan())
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
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(Theme::border())
                        .text_xs()
                        .text_color(Theme::text_primary())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ticket_slippage_ticks = (this.ticket_slippage_ticks + 1).min(20);
                            cx.notify();
                        }))
                        .child("+"),
                ),
        );

    // Volume Row + Presets + Max-Volume Guardrail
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
                        .text_color(Theme::text_muted())
                        .child("Lots"),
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
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(Theme::border())
                        .text_xs()
                        .text_color(Theme::text_primary())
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
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(if app.ticket_volume > app.config.max_order_volume {
                            Theme::up_red()
                        } else {
                            Theme::border_strong()
                        })
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(Theme::text_primary())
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
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(Theme::border())
                        .text_xs()
                        .text_color(Theme::text_primary())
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
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(Theme::border())
                        .text_xs()
                        .text_color(Theme::text_secondary())
                        .hover(|s| s.border_color(Theme::accent_cyan()))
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
                        .text_color(Theme::text_muted())
                        .child(format!("Max {}", app.config.max_order_volume)),
                ),
        );

    // Primary Submit Button with local Pending double-click guard
    let submit_label = if is_pending {
        "PENDING... 委托中".to_owned()
    } else {
        let dir_text = if is_buy { "BUY 买入" } else { "SELL 卖出" };
        format!(
            "{dir_text} {} x{} ({})",
            app.selected_instrument,
            app.ticket_volume,
            app.ticket_offset.label()
        )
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
            Theme::accent_amber_bg()
        } else if is_buy {
            Theme::up_red_solid()
        } else {
            Theme::down_green_solid()
        })
        .border_1()
        .border_color(if is_pending {
            Theme::accent_amber()
        } else if is_buy {
            Theme::up_red()
        } else {
            Theme::down_green()
        })
        .text_color(if is_pending {
            Theme::accent_amber()
        } else {
            Theme::text_primary()
        })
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
            "Cancel Contract",
            Theme::bg_input(),
            Theme::text_secondary(),
            cx.listener(|this, _, _, cx| {
                this.trigger_quick_action(PendingConfirmAction::CancelByContract(
                    this.selected_instrument.clone(),
                ));
                cx.notify();
            }),
        ))
        .child(quick_btn(
            "qa-cancel-all",
            "Cancel All 全撤",
            Theme::bg_input(),
            Theme::accent_amber(),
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
            "Reverse 反手",
            Theme::bg_input(),
            Theme::accent_cyan(),
            cx.listener(|this, _, _, cx| {
                this.trigger_reverse_selected();
                cx.notify();
            }),
        ))
        .child(quick_btn(
            "qa-close-all",
            "Close All 全平",
            Theme::up_red_bg(),
            Theme::up_red(),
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
                .text_color(Theme::text_muted())
                .child("Double-Confirm Guard"),
        )
        .child(
            div()
                .id("toggle-double-confirm")
                .px(px(6.0))
                .py(px(2.0))
                .rounded(px(3.0))
                .cursor_pointer()
                .bg(if app.config.confirm_quick_actions {
                    Theme::accent_cyan_bg()
                } else {
                    Theme::bg_input()
                })
                .border_1()
                .border_color(if app.config.confirm_quick_actions {
                    Theme::accent_cyan()
                } else {
                    Theme::border()
                })
                .text_color(if app.config.confirm_quick_actions {
                    Theme::accent_cyan()
                } else {
                    Theme::text_muted()
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.config.confirm_quick_actions = !this.config.confirm_quick_actions;
                    this.persist_config_async();
                    cx.notify();
                }))
                .child(if app.config.confirm_quick_actions {
                    "ON"
                } else {
                    "OFF"
                }),
        );

    // Inline confirmation bar when Double-Confirm is triggered
    let confirm_bar = app.pending_confirm.as_ref().map(|action| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .p(px(6.0))
            .rounded(px(4.0))
            .bg(Theme::accent_amber_bg())
            .border_1()
            .border_color(Theme::accent_amber())
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(Theme::accent_amber())
                    .child(format!("Confirm: {}?", action.label())),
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
                            .bg(Theme::up_red_solid())
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(Theme::text_primary())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.execute_pending_confirm();
                                cx.notify();
                            }))
                            .child("YES"),
                    )
                    .child(
                        div()
                            .id("confirm-action-no")
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(3.0))
                            .cursor_pointer()
                            .bg(Theme::bg_input())
                            .border_1()
                            .border_color(Theme::border())
                            .text_xs()
                            .text_color(Theme::text_secondary())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.pending_confirm = None;
                                cx.notify();
                            }))
                            .child("NO"),
                    ),
            )
    });

    div()
        .flex()
        .flex_col()
        .flex_1()
        .w_full()
        .bg(Theme::bg_panel())
        .border_1()
        .border_color(Theme::border())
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
                .child(div().h(px(1.0)).w_full().bg(Theme::border()))
                .child(quick_actions_row1)
                .child(quick_actions_row2)
                .child(confirm_toggle)
                .children(confirm_bar),
        )
        .into_any_element()
}

fn quick_btn(
    id: &'static str,
    label: &'static str,
    bg: gpui::Rgba,
    text_color: gpui::Rgba,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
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
        .border_color(Theme::border_strong())
        .hover(|s| s.border_color(Theme::accent_cyan()))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(text_color)
        .on_click(on_click)
        .child(label)
        .into_any_element()
}
