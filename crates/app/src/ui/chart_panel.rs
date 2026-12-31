use gpui::{
    AnyElement, Bounds, Context, Font, FontWeight, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, Rgba, ScrollDelta, ScrollEvent,
    SharedString, TextAlign, TextRun, Window, canvas, div, fill, point, prelude::*, px, size,
};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::plot::scale::{Scale, ScaleLinear};
use gpui_kit::component::tab::{Tab, TabBar};
use rapier_core::{ChartPeriod, IntradaySeries, OhlcvBar, TimesharePoint, compute_sma};
use rust_i18n::t;

use crate::engine::types::format_price;
use crate::ui::RapierDeskApp;
use crate::ui::theme::{Theme, ThemePalette};

const PERIOD_TABS: &[(ChartPeriod, &str)] = &[
    (ChartPeriod::Timeshare, "chart.period.timeshare"),
    (ChartPeriod::Min1, "chart.period.1m"),
    (ChartPeriod::Min3, "chart.period.3m"),
    (ChartPeriod::Min5, "chart.period.5m"),
    (ChartPeriod::Min15, "chart.period.15m"),
    (ChartPeriod::Min30, "chart.period.30m"),
    (ChartPeriod::Min60, "chart.period.60m"),
];

#[derive(Debug, Clone)]
struct ChartRenderData {
    period: ChartPeriod,
    price_tick: f64,
    pre_settlement: f64,
    timeshare: Vec<TimesharePoint>,
    bars: Vec<OhlcvBar>,
    ma5: Vec<Option<f64>>,
    ma10: Vec<Option<f64>>,
    ma20: Vec<Option<f64>>,
    visible_bars: usize,
    pan_offset: usize,
    hover_pos: Option<Point<Pixels>>,
    theme: ThemePalette,
    is_dark: bool,
}

impl ChartRenderData {
    /// Compute the visible slice range `(start, end)` for K-line mode.
    fn visible_kline_range(&self) -> (usize, usize) {
        let total = self.bars.len();
        if total == 0 {
            return (0, 0);
        }
        let count = self.visible_bars.clamp(16, total.max(16)).min(total);
        let max_pan = total.saturating_sub(count);
        let pan = self.pan_offset.min(max_pan);
        let end = total.saturating_sub(pan);
        let start = end.saturating_sub(count);
        (start, end)
    }

    /// Resolve hovered index within the active series, falling back to the latest item.
    fn active_index_for_hud(&self, canvas_bounds: Option<Bounds<Pixels>>) -> Option<usize> {
        let len = if self.period == ChartPeriod::Timeshare {
            self.timeshare.len()
        } else {
            self.bars.len()
        };
        if len == 0 {
            return None;
        }
        let (Some(pos), Some(bounds)) = (self.hover_pos, canvas_bounds) else {
            return Some(len - 1);
        };
        let layout = PlotLayout::compute(bounds, self.period == ChartPeriod::Timeshare);
        if pos.x < layout.main.origin.x || pos.x > layout.main.origin.x + layout.main.size.width {
            return Some(len - 1);
        }
        let rel_x = (f32::from(pos.x - layout.main.origin.x)
            / f32::from(layout.main.size.width).max(1.0))
        .clamp(0.0, 0.9999);

        if self.period == ChartPeriod::Timeshare {
            let idx = (rel_x * (len as f32)).floor() as usize;
            Some(idx.min(len - 1))
        } else {
            let (start, end) = self.visible_kline_range();
            let span = end.saturating_sub(start).max(1);
            let local = (rel_x * (span as f32)).floor() as usize;
            Some((start + local).min(end.saturating_sub(1)))
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PlotLayout {
    main: Bounds<Pixels>,
    volume: Bounds<Pixels>,
    time_axis_y: Pixels,
    right_axis_x: Pixels,
    left_axis_width: Pixels,
}

impl PlotLayout {
    fn compute(bounds: Bounds<Pixels>, show_left_pct_axis: bool) -> Self {
        let pad_top = px(10.0);
        let pad_left = if show_left_pct_axis {
            px(58.0)
        } else {
            px(10.0)
        };
        let right_axis_w = px(68.0);
        let time_axis_h = px(20.0);
        let gap_main_vol = px(8.0);

        let plot_w = (bounds.size.width - pad_left - right_axis_w).max(px(40.0));
        let usable_h = (bounds.size.height - pad_top - time_axis_h - gap_main_vol).max(px(60.0));
        let main_h = usable_h * 0.74;
        let vol_h = (usable_h - main_h).max(px(24.0));

        let main = Bounds::new(
            point(bounds.origin.x + pad_left, bounds.origin.y + pad_top),
            size(plot_w, main_h),
        );
        let volume = Bounds::new(
            point(
                bounds.origin.x + pad_left,
                main.origin.y + main.size.height + gap_main_vol,
            ),
            size(plot_w, vol_h),
        );

        Self {
            main,
            volume,
            time_axis_y: volume.origin.y + volume.size.height + px(3.0),
            right_axis_x: main.origin.x + main.size.width + px(6.0),
            left_axis_width: pad_left,
        }
    }
}

pub fn render_chart_panel(
    app: &RapierDeskApp,
    _window: &mut Window,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let theme = Theme::current();
    let is_dark = app.config.theme_mode == rapier_core::ThemePreference::Dark;

    let series_opt: Option<&IntradaySeries> = app
        .snapshot
        .active_chart
        .as_ref()
        .filter(|s| s.instrument_id == app.selected_instrument)
        .or(app.snapshot.active_chart.as_ref());

    let quote = app.selected_quote();
    let inst_info = app.selected_instrument_info();
    let inst_id = series_opt
        .map(|s| s.instrument_id.as_str())
        .unwrap_or(app.selected_instrument.as_str());
    let inst_name = inst_info
        .map(|i| i.name.as_str())
        .or_else(|| quote.map(|q| q.name.as_str()))
        .unwrap_or(inst_id);
    let price_tick = series_opt
        .map(|s| s.price_tick)
        .or_else(|| inst_info.map(|i| i.price_tick))
        .unwrap_or(1.0);

    let (last_str, chg_str, chg_color) = if let Some(q) = quote {
        let lp = format_price(q.last_price(), price_tick);
        let chg_txt = format!("{:+.2} ({:+.2}%)", q.change, q.change_pct);
        let color = if q.change > 0.0 {
            theme.up_red
        } else if q.change < 0.0 {
            theme.down_green
        } else {
            theme.text_secondary
        };
        (lp, chg_txt, color)
    } else {
        (
            t!("common.none_placeholder").into_owned(),
            String::new(),
            theme.text_muted,
        )
    };

    let period_tabs = TabBar::new("chart-period-tabs")
        .segmented()
        .xsmall()
        .selected_index(app.chart_period.index())
        .on_click(cx.listener(|this, idx: &usize, _, cx| {
            this.chart_period = ChartPeriod::from_index(*idx);
            this.chart_pan_offset = 0;
            cx.notify();
        }))
        .children(
            PERIOD_TABS
                .iter()
                .map(|&(_, key)| Tab::new().label(t!(key).into_owned())),
        );

    let top_bar = div()
        .flex()
        .items_center()
        .justify_between()
        .h(px(34.0))
        .px(px(8.0))
        .gap(px(8.0))
        .bg(theme.bg_header)
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    Button::new("btn-chart-back")
                        .outline()
                        .xsmall()
                        .label(t!("chart.back_to_quotes").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_chart = false;
                            cx.notify();
                        })),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(inst_id.to_owned()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_secondary)
                        .child(inst_name.to_owned()),
                )
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(chg_color)
                        .child(format!("{last_str}  {chg_str}")),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(period_tabs)
                .children(
                    (app.chart_pan_offset > 0 || app.chart_visible_bars != 80).then(|| {
                        Button::new("btn-chart-reset")
                            .outline()
                            .xsmall()
                            .label(t!("chart.reset_view").into_owned())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.chart_pan_offset = 0;
                                this.chart_visible_bars = 80;
                                cx.notify();
                            }))
                    }),
                ),
        );

    let Some(series) = series_opt else {
        return div()
            .flex()
            .flex_col()
            .flex_1()
            .h_full()
            .bg(theme.bg_panel)
            .border_1()
            .border_color(theme.border)
            .rounded(px(4.0))
            .overflow_hidden()
            .child(top_bar)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(t!("chart.empty").into_owned()),
            )
            .into_any_element();
    };

    let bars = if app.chart_period == ChartPeriod::Timeshare {
        Vec::new()
    } else {
        series.bars_for_period(app.chart_period)
    };
    let ma5 = if bars.is_empty() {
        Vec::new()
    } else {
        compute_sma(&bars, 5)
    };
    let ma10 = if bars.is_empty() {
        Vec::new()
    } else {
        compute_sma(&bars, 10)
    };
    let ma20 = if bars.is_empty() {
        Vec::new()
    } else {
        compute_sma(&bars, 20)
    };

    let render_data = ChartRenderData {
        period: app.chart_period,
        price_tick,
        pre_settlement: series.pre_settlement_price,
        timeshare: series.timeshare.clone(),
        bars,
        ma5,
        ma10,
        ma20,
        visible_bars: app.chart_visible_bars,
        pan_offset: app.chart_pan_offset,
        hover_pos: app.chart_hover_pos,
        theme,
        is_dark,
    };

    let hud_bar = render_hud_strip(&render_data, app.chart_last_bounds);

    let entity_handle = cx.entity().downgrade();
    let chart_canvas = canvas(
        move |bounds, _window, cx| {
            if let Some(ent) = entity_handle.upgrade() {
                ent.update(cx, |this, _| {
                    this.chart_last_bounds = Some(bounds);
                });
            }
            bounds
        },
        move |bounds, _, window, cx| {
            paint_financial_chart(bounds, &render_data, window, cx);
        },
    )
    .size_full();

    let interactive_surface = div()
        .id("chart-interactive-surface")
        .flex_1()
        .size_full()
        .overflow_hidden()
        .cursor_crosshair()
        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
            this.chart_hover_pos = Some(event.position);
            if let Some(drag_start_x) = this.chart_drag_start_x {
                let dx = f32::from(event.position.x - drag_start_x);
                let width = this
                    .chart_last_bounds
                    .map(|b| f32::from(b.size.width).max(120.0))
                    .unwrap_or(600.0);
                let px_per_bar = (width / (this.chart_visible_bars.max(16) as f32)).max(4.0);
                let bar_delta = (dx / px_per_bar).round() as isize;
                let base_pan = this.chart_drag_start_pan as isize;
                this.chart_pan_offset = (base_pan + bar_delta).max(0) as usize;
            }
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if this.chart_period != ChartPeriod::Timeshare {
                    this.chart_drag_start_x = Some(event.position.x);
                    this.chart_drag_start_pan = this.chart_pan_offset;
                    cx.notify();
                }
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _event: &MouseUpEvent, _, cx| {
                this.chart_drag_start_x = None;
                cx.notify();
            }),
        )
        .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
            if this.chart_period == ChartPeriod::Timeshare {
                return;
            }
            let dy = match event.delta {
                ScrollDelta::Pixels(p) => f32::from(p.y),
                ScrollDelta::Lines(l) => l.y * 16.0,
            };
            if dy.abs() < 0.1 {
                return;
            }
            let step = ((this.chart_visible_bars as f32) * 0.12).max(3.0) as usize;
            if dy > 0.0 {
                // Zoom in (fewer visible bars)
                this.chart_visible_bars = this.chart_visible_bars.saturating_sub(step).max(20);
            } else {
                // Zoom out (more visible bars)
                this.chart_visible_bars = (this.chart_visible_bars + step).min(240);
            }
            cx.notify();
        }))
        .child(chart_canvas);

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
        .child(top_bar)
        .child(hud_bar)
        .child(interactive_surface)
        .into_any_element()
}

fn render_hud_strip(data: &ChartRenderData, bounds: Option<Bounds<Pixels>>) -> AnyElement {
    let theme = &data.theme;
    let ma20_color = ma20_rgba(data.is_dark);
    let mut strip = div()
        .flex()
        .items_center()
        .flex_wrap()
        .h(px(24.0))
        .px(px(10.0))
        .gap(px(10.0))
        .bg(theme.bg_panel_alt)
        .border_b_1()
        .border_color(theme.border)
        .text_xs();

    let Some(idx) = data.active_index_for_hud(bounds) else {
        return strip.into_any_element();
    };

    if data.period == ChartPeriod::Timeshare {
        if let Some(pt) = data.timeshare.get(idx) {
            let pct = if data.pre_settlement > 0.0 {
                (pt.price - data.pre_settlement) / data.pre_settlement * 100.0
            } else {
                0.0
            };
            let p_color = if pt.price > data.pre_settlement {
                theme.up_red
            } else if pt.price < data.pre_settlement {
                theme.down_green
            } else {
                theme.text_primary
            };
            strip = strip
                .child(hud_kv(
                    &t!("chart.hud.time"),
                    &pt.label,
                    theme.text_primary,
                    theme,
                ))
                .child(hud_kv(
                    &t!("chart.hud.price"),
                    &format_price(pt.price, data.price_tick),
                    p_color,
                    theme,
                ))
                .child(hud_kv(
                    &t!("chart.hud.avg"),
                    &format_price(pt.avg_price, data.price_tick),
                    theme.accent_amber,
                    theme,
                ))
                .child(hud_kv(
                    &t!("chart.hud.chg"),
                    &format!("{pct:+.2}%"),
                    p_color,
                    theme,
                ))
                .child(hud_kv(
                    &t!("chart.hud.vol"),
                    &pt.volume.to_string(),
                    theme.text_secondary,
                    theme,
                ))
                .child(hud_kv(
                    &t!("chart.hud.pre_settle"),
                    &format_price(data.pre_settlement, data.price_tick),
                    theme.text_muted,
                    theme,
                ));
        }
    } else if let Some(bar) = data.bars.get(idx) {
        let is_up = bar.close >= bar.open;
        let c_color = if is_up {
            theme.up_red
        } else {
            theme.down_green
        };
        let pct = if bar.open > 0.0 {
            (bar.close - bar.open) / bar.open * 100.0
        } else {
            0.0
        };
        strip = strip
            .child(hud_kv(
                &t!("chart.hud.time"),
                &bar.label,
                theme.text_primary,
                theme,
            ))
            .child(hud_kv(
                &t!("chart.hud.open"),
                &format_price(bar.open, data.price_tick),
                c_color,
                theme,
            ))
            .child(hud_kv(
                &t!("chart.hud.high"),
                &format_price(bar.high, data.price_tick),
                c_color,
                theme,
            ))
            .child(hud_kv(
                &t!("chart.hud.low"),
                &format_price(bar.low, data.price_tick),
                c_color,
                theme,
            ))
            .child(hud_kv(
                &t!("chart.hud.close"),
                &format_price(bar.close, data.price_tick),
                c_color,
                theme,
            ))
            .child(hud_kv(
                &t!("chart.hud.chg"),
                &format!("{pct:+.2}%"),
                c_color,
                theme,
            ))
            .child(hud_kv(
                &t!("chart.hud.vol"),
                &bar.volume.to_string(),
                theme.text_secondary,
                theme,
            ));

        if let Some(Some(v)) = data.ma5.get(idx) {
            strip = strip.child(hud_kv(
                "MA5",
                &format_price(*v, data.price_tick),
                theme.accent_amber,
                theme,
            ));
        }
        if let Some(Some(v)) = data.ma10.get(idx) {
            strip = strip.child(hud_kv(
                "MA10",
                &format_price(*v, data.price_tick),
                theme.accent_cyan,
                theme,
            ));
        }
        if let Some(Some(v)) = data.ma20.get(idx) {
            strip = strip.child(hud_kv(
                "MA20",
                &format_price(*v, data.price_tick),
                ma20_color,
                theme,
            ));
        }
    }

    strip.into_any_element()
}

fn hud_kv(label: &str, value: &str, value_color: Rgba, theme: &ThemePalette) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(3.0))
        .child(div().text_color(theme.text_muted).child(label.to_owned()))
        .child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(value_color)
                .child(value.to_owned()),
        )
        .into_any_element()
}

fn ma20_rgba(is_dark: bool) -> Rgba {
    if is_dark {
        gpui::rgb(0xC084FC)
    } else {
        gpui::rgb(0x7E22CE)
    }
}

fn paint_financial_chart(
    bounds: Bounds<Pixels>,
    data: &ChartRenderData,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    if bounds.size.width <= px(80.0) || bounds.size.height <= px(80.0) {
        return;
    }

    let is_timeshare = data.period == ChartPeriod::Timeshare;
    let layout = PlotLayout::compute(bounds, is_timeshare);
    let theme = &data.theme;
    let font = window.text_style().font();

    // Subtle panel frame lines separating main plot and volume sub-plot.
    let grid_color: Hsla = theme.border.into();
    paint_hline(
        window,
        layout.main.origin.x,
        layout.main.origin.x + layout.main.size.width,
        layout.main.origin.y + layout.main.size.height,
        grid_color,
    );
    paint_hline(
        window,
        layout.volume.origin.x,
        layout.volume.origin.x + layout.volume.size.width,
        layout.volume.origin.y + layout.volume.size.height,
        grid_color,
    );
    paint_vline(
        window,
        layout.main.origin.x + layout.main.size.width,
        layout.main.origin.y,
        layout.volume.origin.y + layout.volume.size.height,
        grid_color,
    );

    if is_timeshare {
        paint_timeshare(&layout, data, &font, window, cx);
    } else {
        paint_candlesticks(&layout, data, &font, window, cx);
    }
}

fn paint_timeshare(
    layout: &PlotLayout,
    data: &ChartRenderData,
    font: &Font,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let pts = &data.timeshare;
    if pts.is_empty() {
        return;
    }
    let theme = &data.theme;
    let pre = if data.pre_settlement > 0.0 {
        data.pre_settlement
    } else {
        pts[0].price
    };

    // Symmetric Y domain centered on `pre_settlement` (classic CN futures timeshare).
    let mut max_dev = data.price_tick * 5.0;
    let mut max_vol: i64 = 1;
    for p in pts {
        max_dev = max_dev
            .max((p.price - pre).abs())
            .max((p.avg_price - pre).abs());
        max_vol = max_vol.max(p.volume);
    }
    max_dev *= 1.12;
    let y_min = pre - max_dev;
    let y_max = pre + max_dev;

    let main_top = f32::from(layout.main.origin.y);
    let main_bottom = f32::from(layout.main.origin.y + layout.main.size.height);
    let y_scale = ScaleLinear::new([y_min, y_max], [main_bottom, main_top]);

    let vol_top = f32::from(layout.volume.origin.y);
    let vol_bottom = f32::from(layout.volume.origin.y + layout.volume.size.height);
    let vol_scale = ScaleLinear::new([0.0_f64, (max_vol as f64) * 1.15], [vol_bottom, vol_top]);

    // Horizontal grid lines (5 levels: +max, +half, pre_settle, -half, -max)
    let grid_color = Hsla::from(theme.border).opacity(0.6);
    for step in 0..=4 {
        let ratio = (step as f64) / 4.0;
        let price_val = y_max - (y_max - y_min) * ratio;
        let y_px = px(y_scale.tick(&price_val).unwrap_or(main_top));
        if step == 2 {
            paint_dashed_hline(
                window,
                layout.main.origin.x,
                layout.main.origin.x + layout.main.size.width,
                y_px,
                Hsla::from(theme.text_muted).opacity(0.7),
            );
        } else {
            paint_hline(
                window,
                layout.main.origin.x,
                layout.main.origin.x + layout.main.size.width,
                y_px,
                grid_color,
            );
        }

        let label_color = if step < 2 {
            theme.up_red
        } else if step > 2 {
            theme.down_green
        } else {
            theme.text_secondary
        };
        let price_label = format_price(price_val, data.price_tick);
        paint_text(
            window,
            cx,
            font,
            &price_label,
            point(layout.right_axis_x, y_px - px(6.0)),
            px(10.0),
            label_color.into(),
        );

        let pct = if pre > 0.0 {
            (price_val - pre) / pre * 100.0
        } else {
            0.0
        };
        let pct_label = format!("{pct:+.2}%");
        paint_text(
            window,
            cx,
            font,
            &pct_label,
            point(
                layout.main.origin.x - layout.left_axis_width + px(6.0),
                y_px - px(6.0),
            ),
            px(10.0),
            label_color.into(),
        );
    }

    let n = pts.len();
    let x_start = f32::from(layout.main.origin.x);
    let plot_w = f32::from(layout.main.size.width);
    let denom = n.saturating_sub(1).max(1) as f32;
    let x_for = |i: usize| px(x_start + (i as f32 / denom) * plot_w);

    // Volume bars
    let bar_w = px((plot_w / (n.max(1) as f32) * 0.65).clamp(1.0, 6.0));
    for (i, p) in pts.iter().enumerate() {
        let prev_p = if i > 0 { pts[i - 1].price } else { pre };
        let color: Hsla = if p.price >= prev_p {
            Hsla::from(theme.up_red).opacity(0.65)
        } else {
            Hsla::from(theme.down_green).opacity(0.65)
        };
        let y_v = px(vol_scale.tick(&(p.volume as f64)).unwrap_or(vol_bottom));
        let h_v = (px(vol_bottom) - y_v).max(px(1.0));
        window.paint_quad(fill(
            Bounds::new(point(x_for(i) - bar_w * 0.5, y_v), size(bar_w, h_v)),
            color,
        ));
    }

    // Area fill under price curve
    if n >= 2 {
        let mut area = PathBuilder::fill();
        let first_y = px(y_scale.tick(&pts[0].price).unwrap_or(main_bottom));
        area.move_to(point(x_for(0), px(main_bottom)));
        area.line_to(point(x_for(0), first_y));
        for (i, p) in pts.iter().enumerate().skip(1) {
            let py = px(y_scale.tick(&p.price).unwrap_or(main_bottom));
            area.line_to(point(x_for(i), py));
        }
        area.line_to(point(x_for(n - 1), px(main_bottom)));
        area.close();
        if let Ok(path) = area.build() {
            window.paint_path(path, Hsla::from(theme.accent_cyan).opacity(0.14));
        }

        // Price line
        let price_points: Vec<Point<Pixels>> = pts
            .iter()
            .enumerate()
            .map(|(i, p)| point(x_for(i), px(y_scale.tick(&p.price).unwrap_or(main_bottom))))
            .collect();
        paint_polyline(window, &price_points, px(1.6), theme.accent_cyan.into());

        // Intraday VWAP / Average Price yellow line (分时均价黄线)
        let avg_points: Vec<Point<Pixels>> = pts
            .iter()
            .enumerate()
            .map(|(i, p)| {
                point(
                    x_for(i),
                    px(y_scale.tick(&p.avg_price).unwrap_or(main_bottom)),
                )
            })
            .collect();
        paint_polyline(window, &avg_points, px(1.4), theme.accent_amber.into());
    }

    // Sparse X-axis time labels
    paint_time_axis_labels(
        layout,
        n,
        |i| pts[i].label.as_str(),
        x_for,
        theme,
        font,
        window,
        cx,
    );

    // Crosshair on hover
    if let Some(hover) = data.hover_pos
        && hover.x >= layout.main.origin.x
        && hover.x <= layout.main.origin.x + layout.main.size.width
        && hover.y >= layout.main.origin.y
        && hover.y <= layout.volume.origin.y + layout.volume.size.height
    {
        let rel = (f32::from(hover.x - layout.main.origin.x) / plot_w.max(1.0)).clamp(0.0, 0.9999);
        let idx = ((rel * (n as f32)).floor() as usize).min(n - 1);
        let snap_x = x_for(idx);
        let snap_y = px(y_scale.tick(&pts[idx].price).unwrap_or(main_bottom));
        paint_crosshair(
            layout,
            snap_x,
            snap_y,
            &format_price(pts[idx].price, data.price_tick),
            &pts[idx].label,
            theme,
            font,
            window,
            cx,
        );
    }
}

fn paint_candlesticks(
    layout: &PlotLayout,
    data: &ChartRenderData,
    font: &Font,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let (start, end) = data.visible_kline_range();
    if end <= start {
        return;
    }
    let slice = &data.bars[start..end];
    let count = slice.len();
    let theme = &data.theme;

    let mut min_p = f64::INFINITY;
    let mut max_p = f64::NEG_INFINITY;
    let mut max_vol: i64 = 1;
    for (local_i, bar) in slice.iter().enumerate() {
        min_p = min_p.min(bar.low);
        max_p = max_p.max(bar.high);
        max_vol = max_vol.max(bar.volume);
        let abs_i = start + local_i;
        for ma in [&data.ma5, &data.ma10, &data.ma20] {
            if let Some(Some(v)) = ma.get(abs_i) {
                min_p = min_p.min(*v);
                max_p = max_p.max(*v);
            }
        }
    }
    if !min_p.is_finite() || !max_p.is_finite() {
        return;
    }
    let span = (max_p - min_p).max(data.price_tick * 4.0);
    let y_min = min_p - span * 0.08;
    let y_max = max_p + span * 0.08;

    let main_top = f32::from(layout.main.origin.y);
    let main_bottom = f32::from(layout.main.origin.y + layout.main.size.height);
    let y_scale = ScaleLinear::new([y_min, y_max], [main_bottom, main_top]);

    let vol_top = f32::from(layout.volume.origin.y);
    let vol_bottom = f32::from(layout.volume.origin.y + layout.volume.size.height);
    let vol_scale = ScaleLinear::new([0.0_f64, (max_vol as f64) * 1.15], [vol_bottom, vol_top]);

    // Horizontal grid lines + right price axis
    let grid_color = Hsla::from(theme.border).opacity(0.6);
    for step in 0..=4 {
        let ratio = (step as f64) / 4.0;
        let price_val = y_max - (y_max - y_min) * ratio;
        let y_px = px(y_scale.tick(&price_val).unwrap_or(main_top));
        paint_hline(
            window,
            layout.main.origin.x,
            layout.main.origin.x + layout.main.size.width,
            y_px,
            grid_color,
        );
        paint_text(
            window,
            cx,
            font,
            &format_price(price_val, data.price_tick),
            point(layout.right_axis_x, y_px - px(6.0)),
            px(10.0),
            theme.text_muted.into(),
        );
    }

    let x_start = f32::from(layout.main.origin.x);
    let plot_w = f32::from(layout.main.size.width);
    let step_w = plot_w / (count.max(1) as f32);
    let candle_w = px((step_w * 0.66).clamp(2.0, 18.0));
    let x_center = |local_i: usize| px(x_start + (local_i as f32 + 0.5) * step_w);

    // Draw candles + volume bars
    for (local_i, bar) in slice.iter().enumerate() {
        let cx_px = x_center(local_i);
        let is_up = bar.close >= bar.open;
        let color: Hsla = if is_up {
            theme.up_red.into()
        } else {
            theme.down_green.into()
        };

        let y_high = px(y_scale.tick(&bar.high).unwrap_or(main_top));
        let y_low = px(y_scale.tick(&bar.low).unwrap_or(main_bottom));
        let y_open = px(y_scale.tick(&bar.open).unwrap_or(main_bottom));
        let y_close = px(y_scale.tick(&bar.close).unwrap_or(main_bottom));

        // Wick
        let wick_h = (y_low - y_high).max(px(1.0));
        window.paint_quad(fill(
            Bounds::new(point(cx_px - px(0.5), y_high), size(px(1.2), wick_h)),
            color,
        ));

        // Body
        let body_top = y_open.min(y_close);
        let body_h = (y_open - y_close).abs().max(px(1.5));
        window.paint_quad(fill(
            Bounds::new(
                point(cx_px - candle_w * 0.5, body_top),
                size(candle_w, body_h),
            ),
            color,
        ));

        // Volume bar
        let y_vol = px(vol_scale.tick(&(bar.volume as f64)).unwrap_or(vol_bottom));
        let h_vol = (px(vol_bottom) - y_vol).max(px(1.0));
        window.paint_quad(fill(
            Bounds::new(point(cx_px - candle_w * 0.5, y_vol), size(candle_w, h_vol)),
            color.opacity(0.62),
        ));
    }

    // MA5 / MA10 / MA20 overlays
    paint_ma_line(
        window,
        &data.ma5,
        start,
        end,
        x_center,
        &y_scale,
        theme.accent_amber.into(),
    );
    paint_ma_line(
        window,
        &data.ma10,
        start,
        end,
        x_center,
        &y_scale,
        theme.accent_cyan.into(),
    );
    paint_ma_line(
        window,
        &data.ma20,
        start,
        end,
        x_center,
        &y_scale,
        ma20_rgba(data.is_dark).into(),
    );

    // Latest close dashed reference line + right badge
    if let Some(last) = slice.last() {
        let last_y = px(y_scale.tick(&last.close).unwrap_or(main_bottom));
        let badge_bg: Hsla = if last.close >= last.open {
            theme.up_red.into()
        } else {
            theme.down_green.into()
        };
        paint_dashed_hline(
            window,
            layout.main.origin.x,
            layout.main.origin.x + layout.main.size.width,
            last_y,
            badge_bg.opacity(0.75),
        );
        window.paint_quad(fill(
            Bounds::new(
                point(layout.right_axis_x - px(3.0), last_y - px(8.0)),
                size(px(62.0), px(16.0)),
            ),
            badge_bg,
        ));
        paint_text(
            window,
            cx,
            font,
            &format_price(last.close, data.price_tick),
            point(layout.right_axis_x, last_y - px(6.0)),
            px(10.0),
            theme.text_on_solid.into(),
        );
    }

    // Sparse X-axis time labels
    paint_time_axis_labels(
        layout,
        count,
        |local_i| slice[local_i].label.as_str(),
        x_center,
        theme,
        font,
        window,
        cx,
    );

    // Crosshair on hover
    if let Some(hover) = data.hover_pos
        && hover.x >= layout.main.origin.x
        && hover.x <= layout.main.origin.x + layout.main.size.width
        && hover.y >= layout.main.origin.y
        && hover.y <= layout.volume.origin.y + layout.volume.size.height
    {
        let rel = (f32::from(hover.x - layout.main.origin.x) / plot_w.max(1.0)).clamp(0.0, 0.9999);
        let local_i = ((rel * (count as f32)).floor() as usize).min(count - 1);
        let snap_x = x_center(local_i);
        let snap_y = hover.y.clamp(
            layout.main.origin.y,
            layout.main.origin.y + layout.main.size.height,
        );
        let y_ratio =
            f32::from(snap_y - layout.main.origin.y) / f32::from(layout.main.size.height).max(1.0);
        let cursor_price = y_max - (y_max - y_min) * f64::from(y_ratio);
        paint_crosshair(
            layout,
            snap_x,
            snap_y,
            &format_price(cursor_price, data.price_tick),
            &slice[local_i].label,
            theme,
            font,
            window,
            cx,
        );
    }
}

fn paint_ma_line(
    window: &mut Window,
    ma: &[Option<f64>],
    start: usize,
    end: usize,
    x_center: impl Fn(usize) -> Pixels,
    y_scale: &ScaleLinear<f64>,
    color: Hsla,
) {
    let mut segment: Vec<Point<Pixels>> = Vec::new();
    for local_i in 0..(end - start) {
        if let Some(Some(val)) = ma.get(start + local_i)
            && let Some(y) = y_scale.tick(val)
        {
            segment.push(point(x_center(local_i), px(y)));
        } else if segment.len() >= 2 {
            paint_polyline(window, &segment, px(1.2), color);
            segment.clear();
        } else {
            segment.clear();
        }
    }
    if segment.len() >= 2 {
        paint_polyline(window, &segment, px(1.2), color);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_time_axis_labels<'a>(
    layout: &PlotLayout,
    count: usize,
    label_at: impl Fn(usize) -> &'a str,
    x_at: impl Fn(usize) -> Pixels,
    theme: &ThemePalette,
    font: &Font,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    if count == 0 {
        return;
    }
    let max_labels = (f32::from(layout.main.size.width) / 90.0).floor().max(2.0) as usize;
    let step = (count / max_labels).max(1);
    let mut i = 0;
    while i < count {
        let x = x_at(i);
        paint_vline(
            window,
            x,
            layout.main.origin.y,
            layout.volume.origin.y + layout.volume.size.height,
            Hsla::from(theme.border).opacity(0.35),
        );
        paint_text(
            window,
            cx,
            font,
            label_at(i),
            point(x - px(14.0), layout.time_axis_y),
            px(10.0),
            theme.text_muted.into(),
        );
        i += step;
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_crosshair(
    layout: &PlotLayout,
    x: Pixels,
    y: Pixels,
    price_label: &str,
    time_label: &str,
    theme: &ThemePalette,
    font: &Font,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let line_color = Hsla::from(theme.text_secondary).opacity(0.65);
    paint_vline(
        window,
        x,
        layout.main.origin.y,
        layout.volume.origin.y + layout.volume.size.height,
        line_color,
    );
    paint_dashed_hline(
        window,
        layout.main.origin.x,
        layout.main.origin.x + layout.main.size.width,
        y,
        line_color,
    );

    // Price badge on right axis
    let badge_bg: Hsla = theme.accent_blue_btn.into();
    window.paint_quad(fill(
        Bounds::new(
            point(layout.right_axis_x - px(3.0), y - px(8.0)),
            size(px(62.0), px(16.0)),
        ),
        badge_bg,
    ));
    paint_text(
        window,
        cx,
        font,
        price_label,
        point(layout.right_axis_x, y - px(6.0)),
        px(10.0),
        theme.text_on_solid.into(),
    );

    // Time badge on bottom axis
    window.paint_quad(fill(
        Bounds::new(
            point(x - px(20.0), layout.time_axis_y - px(2.0)),
            size(px(40.0), px(15.0)),
        ),
        badge_bg,
    ));
    paint_text(
        window,
        cx,
        font,
        time_label,
        point(x - px(14.0), layout.time_axis_y),
        px(10.0),
        theme.text_on_solid.into(),
    );
}

fn paint_polyline(window: &mut Window, points: &[Point<Pixels>], width: Pixels, color: Hsla) {
    if points.len() < 2 {
        return;
    }
    let mut builder = PathBuilder::stroke(width);
    builder.move_to(points[0]);
    for &p in &points[1..] {
        builder.line_to(p);
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn paint_hline(window: &mut Window, x0: Pixels, x1: Pixels, y: Pixels, color: Hsla) {
    let w = (x1 - x0).max(px(0.0));
    window.paint_quad(fill(Bounds::new(point(x0, y), size(w, px(1.0))), color));
}

fn paint_dashed_hline(window: &mut Window, x0: Pixels, x1: Pixels, y: Pixels, color: Hsla) {
    let mut cur = x0;
    let dash = px(5.0);
    let gap = px(4.0);
    while cur < x1 {
        let w = dash.min(x1 - cur);
        window.paint_quad(fill(Bounds::new(point(cur, y), size(w, px(1.0))), color));
        cur += dash + gap;
    }
}

fn paint_vline(window: &mut Window, x: Pixels, y0: Pixels, y1: Pixels, color: Hsla) {
    let h = (y1 - y0).max(px(0.0));
    window.paint_quad(fill(Bounds::new(point(x, y0), size(px(1.0), h)), color));
}

fn paint_text(
    window: &mut Window,
    cx: &mut gpui::App,
    font: &Font,
    text: &str,
    origin: Point<Pixels>,
    font_size: Pixels,
    color: Hsla,
) {
    if text.is_empty() {
        return;
    }
    let shared = SharedString::from(text.to_owned());
    let run = TextRun {
        len: shared.len(),
        font: font.clone(),
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window
        .text_system()
        .shape_line(shared, font_size, &[run], None);
    let _ = shaped.paint(origin, font_size * 1.2, TextAlign::Left, None, window, cx);
}
