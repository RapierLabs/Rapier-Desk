use std::ops::Range;

use gpui::{
    AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px, uniform_list,
};
use rust_i18n::t;

use crate::engine::types::{QuoteRow, TickFlash, format_price};
use crate::ui::theme::{Theme, ThemePalette};
use crate::ui::{ExchangeFilter, RapierDeskApp};

const EXCHANGES: &[(ExchangeFilter, &str)] = &[
    (ExchangeFilter::All, "ALL"),
    (ExchangeFilter::Shfe, "SHFE"),
    (ExchangeFilter::Ine, "INE"),
    (ExchangeFilter::Dce, "DCE"),
    (ExchangeFilter::Czce, "CZCE"),
    (ExchangeFilter::Cffex, "CFFEX"),
    (ExchangeFilter::Gfex, "GFEX"),
];

pub fn render_quote_board(
    app: &RapierDeskApp,
    _window: &mut Window,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let theme = Theme::current();
    let filtered_indices = app.filtered_quote_indices();
    let row_count = filtered_indices.len();

    // Header bar with exchange filter pills
    let mut filter_bar = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(30.0))
        .px(px(8.0))
        .bg(theme.bg_header)
        .border_b_1()
        .border_color(theme.border);

    let mut pills = div().flex().items_center().gap(px(4.0));
    pills = pills.child(
        div()
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_secondary)
            .mr(px(6.0))
            .child(t!("quote.title").into_owned()),
    );

    for &(filter, code) in EXCHANGES {
        let active = app.exchange_filter == filter;
        let label = if filter == ExchangeFilter::All {
            t!("quote.filter_all").into_owned()
        } else {
            code.to_owned()
        };
        let hover_bg = if active {
            theme.accent_cyan_bg
        } else {
            theme.bg_row_hover
        };
        pills = pills.child(
            div()
                .id(SharedString::from(format!("ex-filter-{code}")))
                .px(px(7.0))
                .py(px(2.0))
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
                    theme.bg_panel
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
                    this.exchange_filter = filter;
                    cx.notify();
                }))
                .child(label),
        );
    }

    filter_bar = filter_bar.child(pills).child(
        div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(t!("chart.double_click_hint").into_owned()),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(t!("quote.contracts_count", count = row_count).into_owned()),
            ),
    );

    // Table column header
    let col_header = div()
        .flex()
        .items_center()
        .h(px(24.0))
        .px(px(8.0))
        .bg(theme.bg_panel_alt)
        .border_b_1()
        .border_color(theme.border)
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text_muted)
        .child(col_cell(&t!("quote.col.contract"), 74.0, false))
        .child(col_cell(&t!("quote.col.name"), 126.0, false))
        .child(col_cell(&t!("quote.col.exchange"), 50.0, false))
        .child(col_cell(&t!("quote.col.last"), 74.0, true))
        .child(col_cell(&t!("quote.col.change"), 62.0, true))
        .child(col_cell(&t!("quote.col.change_pct"), 64.0, true))
        .child(col_cell(&t!("quote.col.bid1"), 72.0, true))
        .child(col_cell(&t!("quote.col.bid_vol"), 46.0, true))
        .child(col_cell(&t!("quote.col.ask1"), 72.0, true))
        .child(col_cell(&t!("quote.col.ask_vol"), 46.0, true))
        .child(col_cell(&t!("quote.col.volume"), 72.0, true))
        .child(col_cell(&t!("quote.col.open_interest"), 72.0, true))
        .child(col_cell(&t!("quote.col.limits"), 128.0, true));

    // Virtualized uniform_list over flat Vec<QuoteRow> (zero nested Entity<Row> maps)
    let list = uniform_list(
        "quote-board-virtual-list",
        row_count,
        cx.processor(move |this, range: Range<usize>, _window, cx| {
            let row_theme = Theme::current();
            let indices = this.filtered_quote_indices();
            let mut items = Vec::with_capacity(range.len());
            for list_idx in range {
                if let Some(&quote_idx) = indices.get(list_idx)
                    && let Some(q) = this.snapshot.quotes.get(quote_idx)
                {
                    let is_selected = this.selected_instrument == q.instrument_id;
                    items.push(render_quote_row(q, list_idx, is_selected, &row_theme, cx));
                }
            }
            items
        }),
    )
    .flex_1()
    .w_full();

    div()
        .flex()
        .flex_col()
        .flex_1()
        .h_full()
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border)
        .rounded(px(4.0))
        .overflow_hidden()
        .child(filter_bar)
        .child(col_header)
        .child(list)
        .into_any_element()
}

fn col_cell(label: &str, width: f32, align_right: bool) -> AnyElement {
    let mut el = div().w(px(width)).flex().items_center().overflow_hidden();
    if align_right {
        el = el.justify_end();
    }
    el.child(label.to_owned()).into_any_element()
}

fn render_quote_row(
    q: &QuoteRow,
    row_idx: usize,
    is_selected: bool,
    theme: &ThemePalette,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let inst_id = q.instrument_id.clone();
    let price_color = theme.price_color(q.change);
    let bg = if is_selected {
        theme.bg_row_selected
    } else if q.flash == TickFlash::Up {
        theme.up_red_bg
    } else if q.flash == TickFlash::Down {
        theme.down_green_bg
    } else if row_idx.is_multiple_of(2) {
        theme.bg_panel
    } else {
        theme.bg_panel_alt
    };
    let row_hover = theme.bg_row_hover;

    let chg_str = if q.change > 1e-9 {
        format!("+{}", format_price(q.change, q.price_tick))
    } else if q.change < -1e-9 {
        format!("-{}", format_price(q.change.abs(), q.price_tick))
    } else {
        "0".to_owned()
    };
    let chg_pct_str = if q.change_pct > 1e-6 {
        format!("+{:.2}%", q.change_pct)
    } else {
        format!("{:.2}%", q.change_pct)
    };
    let limits_str = format!(
        "{} / {}",
        format_price(q.tick.upper_limit_price, q.price_tick),
        format_price(q.tick.lower_limit_price, q.price_tick)
    );

    div()
        .id(SharedString::from(format!("qrow-{}", q.instrument_id)))
        .flex()
        .items_center()
        .h(px(26.0))
        .px(px(8.0))
        .bg(bg)
        .border_b_1()
        .border_color(if is_selected {
            theme.accent_cyan
        } else {
            theme.border
        })
        .hover(move |s| s.bg(row_hover))
        .cursor_pointer()
        .text_xs()
        .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
            if event.click_count() >= 2 {
                this.open_chart_for(&inst_id);
            } else {
                this.select_instrument(&inst_id);
            }
            cx.notify();
        }))
        .child(
            div()
                .w(px(74.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if is_selected {
                    theme.accent_cyan
                } else {
                    theme.text_primary
                })
                .child(q.instrument_id.clone()),
        )
        .child(
            div()
                .w(px(126.0))
                .text_color(theme.text_secondary)
                .whitespace_nowrap()
                .overflow_hidden()
                .child(q.name.clone()),
        )
        .child(
            div()
                .w(px(50.0))
                .text_color(if q.exchange.requires_today_yesterday_offset() {
                    theme.accent_amber
                } else {
                    theme.text_muted
                })
                .child(q.exchange.as_code().to_owned()),
        )
        .child(
            div()
                .w(px(74.0))
                .flex()
                .justify_end()
                .font_weight(FontWeight::BOLD)
                .text_color(price_color)
                .child(format_price(q.last_price(), q.price_tick)),
        )
        .child(
            div()
                .w(px(62.0))
                .flex()
                .justify_end()
                .text_color(price_color)
                .child(chg_str),
        )
        .child(
            div()
                .w(px(64.0))
                .flex()
                .justify_end()
                .text_color(price_color)
                .child(chg_pct_str),
        )
        .child(
            div()
                .w(px(72.0))
                .flex()
                .justify_end()
                .text_color(theme.up_red)
                .child(format_price(q.bid_price(0), q.price_tick)),
        )
        .child(
            div()
                .w(px(46.0))
                .flex()
                .justify_end()
                .text_color(theme.text_secondary)
                .child(q.bid_vol(0).to_string()),
        )
        .child(
            div()
                .w(px(72.0))
                .flex()
                .justify_end()
                .text_color(theme.down_green)
                .child(format_price(q.ask_price(0), q.price_tick)),
        )
        .child(
            div()
                .w(px(46.0))
                .flex()
                .justify_end()
                .text_color(theme.text_secondary)
                .child(q.ask_vol(0).to_string()),
        )
        .child(
            div()
                .w(px(72.0))
                .flex()
                .justify_end()
                .text_color(theme.text_secondary)
                .child(q.tick.volume.to_string()),
        )
        .child(
            div()
                .w(px(72.0))
                .flex()
                .justify_end()
                .text_color(theme.text_muted)
                .child((q.tick.open_interest.round() as i64).to_string()),
        )
        .child(
            div()
                .w(px(128.0))
                .flex()
                .justify_end()
                .text_color(theme.text_muted)
                .child(limits_str),
        )
        .into_any_element()
}
