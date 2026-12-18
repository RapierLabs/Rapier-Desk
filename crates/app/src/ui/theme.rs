use std::cell::Cell;

use gpui::{Hsla, Rgba, rgb, rgba};
use gpui_kit::component::theme::ThemeMode;
use rapier_core::ThemePreference;

thread_local! {
    static DARK_MODE: Cell<bool> = const { Cell::new(true) };
}

/// Complete high-contrast financial terminal color palette for Dark and Light themes.
/// Consistent across macOS, Linux, and Windows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemePalette {
    // Surfaces
    pub bg_canvas: Rgba,
    pub bg_panel: Rgba,
    pub bg_panel_alt: Rgba,
    pub bg_header: Rgba,
    pub bg_input: Rgba,
    pub bg_row_hover: Rgba,
    pub bg_row_selected: Rgba,
    pub bg_modal_backdrop: Rgba,

    // Borders
    pub border: Rgba,
    pub border_strong: Rgba,
    pub border_focus: Rgba,

    // Typography
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub text_on_solid: Rgba,

    // Semantic trading colors (Chinese futures convention: Red = Up/Buy/Profit, Green = Down/Sell/Loss)
    pub up_red: Rgba,
    pub up_red_bg: Rgba,
    pub up_red_solid: Rgba,
    pub up_red_hover: Rgba,

    pub down_green: Rgba,
    pub down_green_bg: Rgba,
    pub down_green_solid: Rgba,
    pub down_green_hover: Rgba,

    // Depth book volume bar fills
    pub depth_bid_bar: Rgba,
    pub depth_ask_bar: Rgba,

    // Accents
    pub accent_cyan: Rgba,
    pub accent_cyan_bg: Rgba,
    pub accent_amber: Rgba,
    pub accent_amber_bg: Rgba,
    pub accent_blue_btn: Rgba,
    pub accent_blue_btn_hover: Rgba,
}

impl ThemePalette {
    /// Deep obsidian dark palette tailored for prolonged high-density futures trading.
    pub fn dark() -> Self {
        Self {
            // Surfaces
            bg_canvas: rgb(0x0B0E14),
            bg_panel: rgb(0x131722),
            bg_panel_alt: rgb(0x171C28),
            bg_header: rgb(0x1A202E),
            bg_input: rgb(0x0E121B),
            bg_row_hover: rgb(0x1E2738),
            bg_row_selected: rgb(0x1B314A),
            bg_modal_backdrop: rgba(0x06090FD8),

            // Borders
            border: rgb(0x252D3F),
            border_strong: rgb(0x364359),
            border_focus: rgb(0x38BDF8),

            // Typography
            text_primary: rgb(0xE6EDF3),
            text_secondary: rgb(0x9AA6B8),
            text_muted: rgb(0x6B788E),
            text_on_solid: rgb(0xFFFFFF),

            // Semantic trading colors (Red = Up/Buy/Profit, Green = Down/Sell/Loss)
            up_red: rgb(0xF23645),
            up_red_bg: rgba(0xF2364526),
            up_red_solid: rgb(0xD12432),
            up_red_hover: rgb(0xE03140),

            down_green: rgb(0x089981),
            down_green_bg: rgba(0x08998128),
            down_green_solid: rgb(0x067D6A),
            down_green_hover: rgb(0x089981),

            // Depth book volume bar fills
            depth_bid_bar: rgba(0xF2364538),
            depth_ask_bar: rgba(0x08998138),

            // Accents
            accent_cyan: rgb(0x38BDF8),
            accent_cyan_bg: rgba(0x38BDF824),
            accent_amber: rgb(0xF59E0B),
            accent_amber_bg: rgba(0xF59E0B26),
            accent_blue_btn: rgb(0x2563EB),
            accent_blue_btn_hover: rgb(0x3B82F6),
        }
    }

    /// Clean institutional light paper palette with high-contrast slate ink and deep trading hues.
    pub fn light() -> Self {
        Self {
            // Surfaces
            bg_canvas: rgb(0xF4F6F9),
            bg_panel: rgb(0xFFFFFF),
            bg_panel_alt: rgb(0xF8FAFC),
            bg_header: rgb(0xEDF1F7),
            bg_input: rgb(0xF3F6FA),
            bg_row_hover: rgb(0xEAF0F8),
            bg_row_selected: rgb(0xE0F2FE),
            bg_modal_backdrop: rgba(0x0F172A66),

            // Borders
            border: rgb(0xD8DEE9),
            border_strong: rgb(0xBCC6D6),
            border_focus: rgb(0x0284C7),

            // Typography
            text_primary: rgb(0x111827),
            text_secondary: rgb(0x4B5563),
            text_muted: rgb(0x6B7280),
            text_on_solid: rgb(0xFFFFFF),

            // Semantic trading colors (Red = Up/Buy/Profit, Green = Down/Sell/Loss)
            up_red: rgb(0xD92D20),
            up_red_bg: rgba(0xD92D201A),
            up_red_solid: rgb(0xD92D20),
            up_red_hover: rgb(0xB42318),

            down_green: rgb(0x067647),
            down_green_bg: rgba(0x0676471A),
            down_green_solid: rgb(0x067647),
            down_green_hover: rgb(0x05603A),

            // Depth book volume bar fills
            depth_bid_bar: rgba(0xD92D2024),
            depth_ask_bar: rgba(0x06764724),

            // Accents
            accent_cyan: rgb(0x0284C7),
            accent_cyan_bg: rgba(0x0284C71A),
            accent_amber: rgb(0xB45309),
            accent_amber_bg: rgba(0xD977061C),
            accent_blue_btn: rgb(0x1D4ED8),
            accent_blue_btn_hover: rgb(0x1E40AF),
        }
    }

    pub fn for_mode(is_dark: bool) -> Self {
        if is_dark {
            Self::dark()
        } else {
            Self::light()
        }
    }

    pub fn price_color(&self, delta: f64) -> Rgba {
        if delta > 1e-9 {
            self.up_red
        } else if delta < -1e-9 {
            self.down_green
        } else {
            self.text_primary
        }
    }

    pub fn pnl_color(&self, pnl: f64) -> Rgba {
        if pnl > 0.005 {
            self.up_red
        } else if pnl < -0.005 {
            self.down_green
        } else {
            self.text_secondary
        }
    }
}

/// Active theme accessor for Rapier Desk UI views.
///
/// Backed by a thread-local dark/light flag synchronized with `gpui-kit`'s `ThemeMode` on the UI thread.
pub struct Theme;

#[allow(dead_code)]
impl Theme {
    pub fn palette(is_dark: bool) -> ThemePalette {
        ThemePalette::for_mode(is_dark)
    }

    pub fn current() -> ThemePalette {
        Self::palette(Self::is_dark())
    }

    pub fn is_dark() -> bool {
        DARK_MODE.with(Cell::get)
    }

    pub fn set_dark(is_dark: bool) {
        DARK_MODE.with(|mode| mode.set(is_dark));
    }

    pub fn set_preference(pref: ThemePreference) {
        Self::set_dark(matches!(pref, ThemePreference::Dark));
    }

    pub fn preference() -> ThemePreference {
        if Self::is_dark() {
            ThemePreference::Dark
        } else {
            ThemePreference::Light
        }
    }

    pub fn kit_mode(pref: ThemePreference) -> ThemeMode {
        match pref {
            ThemePreference::Dark => ThemeMode::Dark,
            ThemePreference::Light => ThemeMode::Light,
        }
    }

    // Surfaces
    pub fn bg_canvas() -> Rgba {
        Self::current().bg_canvas
    }
    pub fn bg_panel() -> Rgba {
        Self::current().bg_panel
    }
    pub fn bg_panel_alt() -> Rgba {
        Self::current().bg_panel_alt
    }
    pub fn bg_header() -> Rgba {
        Self::current().bg_header
    }
    pub fn bg_input() -> Rgba {
        Self::current().bg_input
    }
    pub fn bg_row_hover() -> Rgba {
        Self::current().bg_row_hover
    }
    pub fn bg_row_selected() -> Rgba {
        Self::current().bg_row_selected
    }
    pub fn bg_modal_backdrop() -> Rgba {
        Self::current().bg_modal_backdrop
    }

    // Borders
    pub fn border() -> Rgba {
        Self::current().border
    }
    pub fn border_strong() -> Rgba {
        Self::current().border_strong
    }
    pub fn border_focus() -> Rgba {
        Self::current().border_focus
    }

    // Typography
    pub fn text_primary() -> Rgba {
        Self::current().text_primary
    }
    pub fn text_secondary() -> Rgba {
        Self::current().text_secondary
    }
    pub fn text_muted() -> Rgba {
        Self::current().text_muted
    }
    pub fn text_on_solid() -> Rgba {
        Self::current().text_on_solid
    }

    // Semantic trading colors
    pub fn up_red() -> Rgba {
        Self::current().up_red
    }
    pub fn up_red_bg() -> Rgba {
        Self::current().up_red_bg
    }
    pub fn up_red_solid() -> Rgba {
        Self::current().up_red_solid
    }
    pub fn up_red_hover() -> Rgba {
        Self::current().up_red_hover
    }

    pub fn down_green() -> Rgba {
        Self::current().down_green
    }
    pub fn down_green_bg() -> Rgba {
        Self::current().down_green_bg
    }
    pub fn down_green_solid() -> Rgba {
        Self::current().down_green_solid
    }
    pub fn down_green_hover() -> Rgba {
        Self::current().down_green_hover
    }

    pub fn depth_bid_bar() -> Rgba {
        Self::current().depth_bid_bar
    }
    pub fn depth_ask_bar() -> Rgba {
        Self::current().depth_ask_bar
    }

    pub fn accent_cyan() -> Rgba {
        Self::current().accent_cyan
    }
    pub fn accent_cyan_bg() -> Rgba {
        Self::current().accent_cyan_bg
    }
    pub fn accent_amber() -> Rgba {
        Self::current().accent_amber
    }
    pub fn accent_amber_bg() -> Rgba {
        Self::current().accent_amber_bg
    }
    pub fn accent_blue_btn() -> Rgba {
        Self::current().accent_blue_btn
    }
    pub fn accent_blue_btn_hover() -> Rgba {
        Self::current().accent_blue_btn_hover
    }

    pub fn price_color(delta: f64) -> Rgba {
        Self::current().price_color(delta)
    }

    pub fn pnl_color(pnl: f64) -> Rgba {
        Self::current().pnl_color(pnl)
    }

    pub fn hsla_from(c: Rgba) -> Hsla {
        c.into()
    }
}

pub fn format_money(val: f64) -> String {
    let sign = if val < -0.005 { "-" } else { "" };
    let total_cents = (val.abs() * 100.0).round() as u64;
    let whole = total_cents / 100;
    let frac = total_cents % 100;
    let s = whole.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3 + 4);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    format!("{sign}{out}.{frac:02}")
}

pub fn format_signed_money(val: f64) -> String {
    if val > 0.005 {
        format!("+{}", format_money(val))
    } else {
        format_money(val)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn relative_luminance(c: Rgba) -> f64 {
        fn linearize(channel: f32) -> f64 {
            let v = f64::from(channel);
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linearize(c.r) + 0.7152 * linearize(c.g) + 0.0722 * linearize(c.b)
    }

    fn contrast_ratio(a: Rgba, b: Rgba) -> f64 {
        let l1 = relative_luminance(a);
        let l2 = relative_luminance(b);
        let (hi, lo) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn dark_and_light_palettes_match_design_tokens() {
        let dark = ThemePalette::dark();
        assert_eq!(dark.bg_canvas, rgb(0x0B0E14));
        assert_eq!(dark.bg_panel, rgb(0x131722));
        assert_eq!(dark.up_red, rgb(0xF23645));
        assert_eq!(dark.down_green, rgb(0x089981));

        let light = ThemePalette::light();
        assert_eq!(light.bg_canvas, rgb(0xF4F6F9));
        assert_eq!(light.bg_panel, rgb(0xFFFFFF));
        assert_eq!(light.bg_header, rgb(0xEDF1F7));
        assert_eq!(light.bg_panel_alt, rgb(0xF8FAFC));
        assert_eq!(light.text_primary, rgb(0x111827));
        assert_eq!(light.text_secondary, rgb(0x4B5563));
        assert_eq!(light.text_muted, rgb(0x6B7280));
        assert_eq!(light.up_red, rgb(0xD92D20));
        assert_eq!(light.down_green, rgb(0x067647));
        assert_eq!(light.border, rgb(0xD8DEE9));
    }

    #[test]
    fn thread_local_theme_switching_updates_all_accessors() {
        Theme::set_dark(true);
        assert!(Theme::is_dark());
        assert_eq!(Theme::current(), ThemePalette::dark());
        assert_eq!(Theme::bg_canvas(), ThemePalette::dark().bg_canvas);
        assert_eq!(Theme::up_red(), ThemePalette::dark().up_red);

        Theme::set_dark(false);
        assert!(!Theme::is_dark());
        assert_eq!(Theme::current(), ThemePalette::light());
        assert_eq!(Theme::bg_canvas(), ThemePalette::light().bg_canvas);
        assert_eq!(Theme::up_red(), ThemePalette::light().up_red);

        // Restore default
        Theme::set_dark(true);
    }

    #[test]
    fn dark_and_light_palettes_meet_high_contrast_thresholds() {
        for palette in [ThemePalette::dark(), ThemePalette::light()] {
            assert!(
                contrast_ratio(palette.text_primary, palette.bg_panel) >= 12.0,
                "primary text must have high contrast on panel"
            );
            assert!(
                contrast_ratio(palette.text_secondary, palette.bg_panel) >= 6.5,
                "secondary text must have strong contrast on panel"
            );
            assert!(
                contrast_ratio(palette.up_red, palette.bg_panel) >= 4.5,
                "up_red must meet WCAG AA contrast on panel"
            );
            assert!(
                contrast_ratio(palette.down_green, palette.bg_panel) >= 4.5,
                "down_green must meet WCAG AA contrast on panel"
            );
            assert!(
                contrast_ratio(palette.text_on_solid, palette.up_red_solid) >= 4.5,
                "solid buy button text must meet WCAG AA contrast"
            );
            assert!(
                contrast_ratio(palette.text_on_solid, palette.down_green_solid) >= 4.5,
                "solid sell button text must meet WCAG AA contrast"
            );
        }
    }

    #[test]
    fn price_and_pnl_colors_follow_cn_futures_convention() {
        for palette in [ThemePalette::dark(), ThemePalette::light()] {
            assert_eq!(palette.price_color(1.0), palette.up_red);
            assert_eq!(palette.price_color(-1.0), palette.down_green);
            assert_eq!(palette.price_color(0.0), palette.text_primary);

            assert_eq!(palette.pnl_color(100.0), palette.up_red);
            assert_eq!(palette.pnl_color(-100.0), palette.down_green);
            assert_eq!(palette.pnl_color(0.0), palette.text_secondary);
        }
    }
}
