use gpui::{Hsla, Rgba, rgb, rgba};

/// Q7-inspired high-density dark trading terminal palette.
/// Consistent across macOS, Linux, and Windows.
pub struct Theme;

#[allow(dead_code)]
impl Theme {
    // Surfaces
    pub fn bg_canvas() -> Rgba {
        rgb(0x0B0E14)
    }
    pub fn bg_panel() -> Rgba {
        rgb(0x111620)
    }
    pub fn bg_panel_alt() -> Rgba {
        rgb(0x151B27)
    }
    pub fn bg_header() -> Rgba {
        rgb(0x181F2D)
    }
    pub fn bg_input() -> Rgba {
        rgb(0x0E131C)
    }
    pub fn bg_row_hover() -> Rgba {
        rgb(0x1B2434)
    }
    pub fn bg_row_selected() -> Rgba {
        rgb(0x1D2D44)
    }
    pub fn bg_modal_backdrop() -> Rgba {
        rgba(0x06090FD8)
    }

    // Borders
    pub fn border() -> Rgba {
        rgb(0x232C3D)
    }
    pub fn border_strong() -> Rgba {
        rgb(0x334155)
    }
    pub fn border_focus() -> Rgba {
        rgb(0x38BDF8)
    }

    // Typography
    pub fn text_primary() -> Rgba {
        rgb(0xE6EDF3)
    }
    pub fn text_secondary() -> Rgba {
        rgb(0x94A3B8)
    }
    pub fn text_muted() -> Rgba {
        rgb(0x64748B)
    }

    // Semantic trading colors (Chinese futures convention: Red = Up/Buy/Profit, Green = Down/Sell/Loss)
    pub fn up_red() -> Rgba {
        rgb(0xF05252)
    }
    pub fn up_red_bg() -> Rgba {
        rgba(0xF0525228)
    }
    pub fn up_red_solid() -> Rgba {
        rgb(0xC81E1E)
    }
    pub fn up_red_hover() -> Rgba {
        rgb(0xDC2626)
    }

    pub fn down_green() -> Rgba {
        rgb(0x2ECC71)
    }
    pub fn down_green_bg() -> Rgba {
        rgba(0x2ECC7126)
    }
    pub fn down_green_solid() -> Rgba {
        rgb(0x15803D)
    }
    pub fn down_green_hover() -> Rgba {
        rgb(0x16A34A)
    }

    pub fn accent_cyan() -> Rgba {
        rgb(0x38BDF8)
    }
    pub fn accent_cyan_bg() -> Rgba {
        rgba(0x38BDF824)
    }
    pub fn accent_amber() -> Rgba {
        rgb(0xF59E0B)
    }
    pub fn accent_amber_bg() -> Rgba {
        rgba(0xF59E0B26)
    }
    pub fn accent_blue_btn() -> Rgba {
        rgb(0x2563EB)
    }
    pub fn accent_blue_btn_hover() -> Rgba {
        rgb(0x3B82F6)
    }

    pub fn price_color(delta: f64) -> Rgba {
        if delta > 1e-9 {
            Self::up_red()
        } else if delta < -1e-9 {
            Self::down_green()
        } else {
            Self::text_primary()
        }
    }

    pub fn pnl_color(pnl: f64) -> Rgba {
        if pnl > 0.005 {
            Self::up_red()
        } else if pnl < -0.005 {
            Self::down_green()
        } else {
            Self::text_secondary()
        }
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
