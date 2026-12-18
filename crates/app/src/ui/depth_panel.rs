use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};
use rust_i18n::t;

use crate::engine::types::{TicketPricingMode, format_price};
use crate::ui::RapierDeskApp;
use crate::ui::theme::Theme;

pub fn render_depth_panel(
    app: &RapierDeskApp,
    _window: &mut Window,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let theme = Theme::current();
    let row_hover = theme.bg_row_hover;
    let quote = app.selected_quote();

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
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text_secondary)
                .child(t!("depth.title").into_owned()),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.accent_cyan)
                .child(
                    quote
                        .map(|q| format!("{} · {}", q.instrument_id, q.exchange.as_code()))
                        .unwrap_or_else(|| t!("common.none_placeholder").into_owned()),
                ),
        );

    let Some(q) = quote else {
        return div()
            .flex()
            .flex_col()
            .w_full()
            .bg(theme.bg_panel)
            .border_1()
            .border_color(theme.border)
            .rounded(px(4.0))
            .child(header)
            .child(
                div()
                    .p(px(12.0))
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(t!("depth.empty").into_owned()),
            )
            .into_any_element();
    };

    let max_vol = q
        .tick
        .asks
        .iter()
        .chain(q.tick.bids.iter())
        .map(|l| l.volume)
        .max()
        .unwrap_or(1)
        .max(1) as f32;

    let mut asks = div().flex().flex_col();
    for lvl in (0..5).rev() {
        let price = q.ask_price(lvl);
        let vol = q.ask_vol(lvl);
        let bar_w = ((vol as f32 / max_vol) * 90.0).clamp(4.0, 90.0);
        let tick = q.price_tick;
        asks = asks.child(
            div()
                .id(SharedString::from(format!("depth-ask-{lvl}")))
                .flex()
                .items_center()
                .justify_between()
                .h(px(18.0))
                .px(px(10.0))
                .cursor_pointer()
                .hover(move |s| s.bg(row_hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ticket_pricing = TicketPricingMode::Limit;
                    this.ticket_limit_price = Some(price);
                    cx.notify();
                }))
                .child(
                    div()
                        .w(px(42.0))
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(t!("depth.ask_level", level = lvl + 1).into_owned()),
                )
                .child(
                    div()
                        .w(px(76.0))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.down_green)
                        .child(format_price(price, tick)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(6.0))
                        .w(px(136.0))
                        .child(
                            div()
                                .h(px(10.0))
                                .w(px(bar_w))
                                .rounded(px(2.0))
                                .bg(theme.depth_ask_bar),
                        )
                        .child(
                            div()
                                .w(px(36.0))
                                .flex()
                                .justify_end()
                                .text_xs()
                                .text_color(theme.text_secondary)
                                .child(vol.to_string()),
                        ),
                ),
        );
    }

    let spread = (q.ask_price(0) - q.bid_price(0)).max(0.0);
    let last_color = theme.price_color(q.change);
    let mid_strip = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(23.0))
        .px(px(10.0))
        .bg(theme.bg_panel_alt)
        .border_y_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(last_color)
                        .child(format_price(q.last_price(), q.price_tick)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(last_color)
                        .child(format!("{:+.2}%", q.change_pct)),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_muted)
                .child(
                    t!(
                        "depth.spread",
                        spread = format_price(spread, q.price_tick)
                    )
                    .into_owned(),
                ),
        );

    let mut bids = div().flex().flex_col();
    for lvl in 0..5 {
        let price = q.bid_price(lvl);
        let vol = q.bid_vol(lvl);
        let bar_w = ((vol as f32 / max_vol) * 90.0).clamp(4.0, 90.0);
        let tick = q.price_tick;
        bids = bids.child(
            div()
                .id(SharedString::from(format!("depth-bid-{lvl}")))
                .flex()
                .items_center()
                .justify_between()
                .h(px(18.0))
                .px(px(10.0))
                .cursor_pointer()
                .hover(move |s| s.bg(row_hover))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.ticket_pricing = TicketPricingMode::Limit;
                    this.ticket_limit_price = Some(price);
                    cx.notify();
                }))
                .child(
                    div()
                        .w(px(42.0))
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(t!("depth.bid_level", level = lvl + 1).into_owned()),
                )
                .child(
                    div()
                        .w(px(76.0))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.up_red)
                        .child(format_price(price, tick)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(6.0))
                        .w(px(136.0))
                        .child(
                            div()
                                .h(px(10.0))
                                .w(px(bar_w))
                                .rounded(px(2.0))
                                .bg(theme.depth_bid_bar),
                        )
                        .child(
                            div()
                                .w(px(36.0))
                                .flex()
                                .justify_end()
                                .text_xs()
                                .text_color(theme.text_secondary)
                                .child(vol.to_string()),
                        ),
                ),
        );
    }

    div()
        .flex()
        .flex_col()
        .w_full()
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border)
        .rounded(px(4.0))
        .overflow_hidden()
        .child(header)
        .child(asks)
        .child(mid_strip)
        .child(bids)
        .into_any_element()
}
