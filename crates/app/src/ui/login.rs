use std::path::PathBuf;

use gpui::{AnyElement, App, Context, FontWeight, SharedString, Window, div, prelude::*, px};
use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputContentType};
use gpui_kit::component::select::{Select, SelectItem};
use rapier_core::{LocalePreference, ThemePreference};
use rust_i18n::t;

use crate::engine::brokers::{server_md_front, server_trading_front};
use crate::engine::types::{EngineCommand, SessionPhase};
use crate::ui::RapierDeskApp;
use crate::ui::theme::{Theme, ThemePalette};

/// Item for the `gpui-kit` searchable Broker `Select` dropdown.
#[derive(Debug, Clone)]
pub struct BrokerOption {
    pub index: usize,
    pub broker_id: String,
    pub broker_name: String,
    pub broker_ename: String,
    pub server_summary: String,
    pub display_label: SharedString,
}

impl BrokerOption {
    pub fn from_config(index: usize, broker: &rapier_core::BrokerConfig) -> Self {
        let ename = broker.broker_ename.clone().unwrap_or_default();
        let default_srv = t!("login.server_default").into_owned();
        let first_srv = broker
            .servers
            .first()
            .map(|s| s.name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&default_srv);
        let server_summary = if broker.servers.len() > 1 {
            t!(
                "login.server_summary_multi",
                first = first_srv,
                count = broker.servers.len()
            )
            .into_owned()
        } else {
            first_srv.to_owned()
        };
        let display_label = SharedString::from(format!(
            "{} [{}] · {}",
            broker.broker_name, broker.broker_id, server_summary
        ));
        Self {
            index,
            broker_id: broker.broker_id.clone(),
            broker_name: broker.broker_name.clone(),
            broker_ename: ename,
            server_summary,
            display_label,
        }
    }
}

impl SelectItem for BrokerOption {
    type Value = usize;

    fn title(&self) -> SharedString {
        self.display_label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.index
    }

    fn matches(&self, query: &str) -> bool {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return true;
        }
        self.broker_name.to_ascii_lowercase().contains(&q)
            || self.broker_id.to_ascii_lowercase().contains(&q)
            || self.broker_ename.to_ascii_lowercase().contains(&q)
            || self.server_summary.to_ascii_lowercase().contains(&q)
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let theme = Theme::current();
        let meta = if self.broker_ename.is_empty() {
            format!("{} · ID: {}", self.server_summary, self.broker_id)
        } else {
            format!(
                "{} · ID: {} · {}",
                self.server_summary, self.broker_id, self.broker_ename
            )
        };
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.broker_name.clone()),
            )
            .child(div().text_xs().text_color(theme.text_muted).child(meta))
    }
}

/// Item for the `gpui-kit` Server (席位) `Select` dropdown.
#[derive(Debug, Clone)]
pub struct ServerOption {
    pub index: usize,
    pub label: SharedString,
}

impl SelectItem for ServerOption {
    type Value = usize;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.index
    }
}

fn field_group(label: &str, control: impl IntoElement, theme: &ThemePalette) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .gap(px(5.0))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.text_secondary)
                .child(label.to_owned()),
        )
        .child(control)
        .into_any_element()
}

pub fn render_login_screen(
    app: &RapierDeskApp,
    _window: &mut Window,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let theme = Theme::current();
    let selected_broker = app.selected_broker();
    let total_brokers = app.snapshot.brokers.len();
    let is_busy = matches!(
        app.snapshot.phase,
        SessionPhase::Connecting | SessionPhase::Authenticating | SessionPhase::LoggingIn
    );

    let theme_btn_label = match app.config.theme_mode {
        ThemePreference::Dark => t!("common.theme_light").into_owned(),
        ThemePreference::Light => t!("common.theme_dark").into_owned(),
    };
    let locale_btn_label = match app.config.locale {
        LocalePreference::ZhCn => t!("common.locale_en").into_owned(),
        LocalePreference::En => t!("common.locale_zh").into_owned(),
    };

    let card = div()
        .flex()
        .flex_col()
        .w(px(580.0))
        .p(px(24.0))
        .gap(px(14.0))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.border_strong)
        .rounded(px(8.0))
        .shadow_lg()
        // Header
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.text_primary)
                                .child(t!("login.title").into_owned()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(t!("login.subtitle").into_owned()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .child(
                            Button::new("btn-login-toggle-theme")
                                .outline()
                                .xsmall()
                                .label(theme_btn_label)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_theme(window, cx);
                                })),
                        )
                        .child(
                            Button::new("btn-login-toggle-locale")
                                .outline()
                                .xsmall()
                                .label(locale_btn_label)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_locale(window, cx);
                                })),
                        )
                        .child(
                            div()
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(4.0))
                                .bg(theme.accent_cyan_bg)
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.accent_cyan)
                                .child(t!("login.badge").into_owned()),
                        ),
                ),
        )
        .child(div().h(px(1.0)).w_full().bg(theme.border))
        // Top: Username & Password (gpui-kit Input)
        .child(
            div()
                .flex()
                .w_full()
                .min_w_0()
                .gap(px(12.0))
                .child(
                    div().flex_1().min_w_0().child(field_group(
                        &t!("login.user_id"),
                        Input::new(&app.user_id_input)
                            .cleanable(true)
                            .content_type(InputContentType::Username),
                        &theme,
                    )),
                )
                .child(
                    div().flex_1().min_w_0().child(field_group(
                        &t!("login.password"),
                        Input::new(&app.password_input)
                            .mask_toggle()
                            .content_type(InputContentType::Password),
                        &theme,
                    )),
                ),
        )
        // Second row: AuthCode & AppID (gpui-kit Input)
        .child(
            div()
                .flex()
                .w_full()
                .min_w_0()
                .gap(px(12.0))
                .child(div().flex_1().min_w_0().child(field_group(
                    &t!("login.auth_code"),
                    Input::new(&app.auth_code_input).cleanable(true),
                    &theme,
                )))
                .child(div().flex_1().min_w_0().child(field_group(
                    &t!("login.app_id"),
                    Input::new(&app.app_id_input).cleanable(true),
                    &theme,
                ))),
        )
        // Keychain credential persistence row
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .w_full()
                .min_w_0()
                .gap(px(8.0))
                .child(
                    Checkbox::new("chk-remember-credentials")
                        .small()
                        .checked(app.config.remember_credentials)
                        .label(t!("login.remember_credentials").into_owned())
                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                            this.config.remember_credentials = *checked;
                            this.persist_config_async();
                            cx.notify();
                        })),
                )
                .children(app.has_saved_credentials.then(|| {
                    div().flex_shrink_0().child(
                        Button::new("btn-clear-saved-credentials")
                            .ghost()
                            .xsmall()
                            .label(t!("login.clear_saved_credentials").into_owned())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.clear_saved_credentials(window, cx);
                            })),
                    )
                })),
        )
        .child(div().h(px(1.0)).w_full().bg(theme.border))
        // Bottom section: Broker & Server dropdowns (gpui-kit Select)
        .child(
            div()
                .flex()
                .flex_col()
                .w_full()
                .min_w_0()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .w_full()
                        .min_w_0()
                        .gap(px(10.0))
                        .child(
                            div().flex_1().min_w_0().child(field_group(
                                &t!("login.broker_label", count = total_brokers),
                                Select::new(&app.broker_select)
                                    .placeholder(t!("login.broker_placeholder").into_owned())
                                    .search_placeholder(
                                        t!("login.broker_search_placeholder").into_owned(),
                                    )
                                    .menu_max_h(px(260.0)),
                                &theme,
                            )),
                        )
                        .child(
                            div().w(px(148.0)).flex_shrink_0().child(field_group(
                                &t!("login.server_label"),
                                Select::new(&app.server_select)
                                    .placeholder(t!("login.server_placeholder").into_owned()),
                                &theme,
                            )),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .overflow_hidden()
                        .truncate()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(
                            t!(
                                "login.fronts_preview",
                                td = server_trading_front(&selected_broker, app.login_server_idx),
                                md = server_md_front(&selected_broker, app.login_server_idx)
                            )
                            .into_owned(),
                        ),
                ),
        )
        // Compact broker.xml path loader
        .child(
            div()
                .flex()
                .items_end()
                .w_full()
                .min_w_0()
                .gap(px(8.0))
                .child(div().flex_1().min_w_0().child(field_group(
                    &t!("login.brokers_xml_label"),
                    Input::new(&app.brokers_xml_input).small(),
                    &theme,
                )))
                .child(
                    div().flex_shrink_0().child(
                        Button::new("btn-load-brokers-xml")
                            .outline()
                            .small()
                            .label(t!("login.reload_brokers").into_owned())
                            .on_click(cx.listener(|this, _, _, cx| {
                                let path =
                                    this.brokers_xml_input.read(cx).value().trim().to_owned();
                                if !path.is_empty() {
                                    this.config.brokers_xml_path = Some(PathBuf::from(&path));
                                    this.persist_config_async();
                                    this.send_cmd(EngineCommand::LoadBrokersXml { path });
                                    cx.notify();
                                }
                            })),
                    ),
                ),
        )
        .children(app.snapshot.last_notice.as_ref().map(|n| {
            div()
                .p(px(8.0))
                .rounded(px(4.0))
                .bg(theme.bg_input)
                .border_1()
                .border_color(theme.border_strong)
                .text_xs()
                .text_color(theme.accent_amber)
                .child(format!("[{}] {}", n.time, n.message))
        }))
        // Action buttons (gpui-kit Button)
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(
                    div().flex_1().child(
                        Button::new("btn-login-submit")
                            .primary()
                            .w_full()
                            .loading(is_busy)
                            .label(t!("login.connect_btn").into_owned())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.submit_login(cx);
                                cx.notify();
                            })),
                    ),
                )
                .child(
                    Button::new("btn-login-sim")
                        .outline()
                        .label(t!("login.sim_btn").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.submit_sim_login();
                            cx.notify();
                        })),
                ),
        );

    div()
        .flex()
        .items_center()
        .justify_center()
        .size_full()
        .bg(theme.bg_canvas)
        .child(card)
        .into_any_element()
}

pub fn render_password_change_modal(
    app: &RapierDeskApp,
    reason: &str,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let theme = Theme::current();
    let modal = div()
        .flex()
        .flex_col()
        .w(px(440.0))
        .p(px(22.0))
        .gap(px(12.0))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.accent_amber)
        .rounded(px(8.0))
        .shadow_lg()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(theme.accent_amber)
                .child(t!("login.pwd_modal.title").into_owned()),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.text_secondary)
                .child(reason.to_owned()),
        )
        .child(field_group(
            &t!("login.pwd_modal.new_password"),
            Input::new(&app.new_password_input)
                .mask_toggle()
                .content_type(InputContentType::NewPassword),
            &theme,
        ))
        .children(app.snapshot.last_notice.as_ref().map(|n| {
            div()
                .text_xs()
                .text_color(theme.up_red)
                .child(n.message.clone())
        }))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(8.0))
                .child(
                    Button::new("btn-pwd-cancel")
                        .outline()
                        .small()
                        .label(t!("login.pwd_modal.cancel").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.send_cmd(EngineCommand::Disconnect);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("btn-pwd-submit")
                        .primary()
                        .small()
                        .label(t!("login.pwd_modal.submit").into_owned())
                        .on_click(cx.listener(|this, _, _, cx| {
                            let old_password = this.password_input.read(cx).value().to_string();
                            let new_password = this.new_password_input.read(cx).value().to_string();
                            this.send_cmd(EngineCommand::SubmitPasswordChange {
                                old_password,
                                new_password,
                            });
                            cx.notify();
                        })),
                ),
        );

    div()
        .flex()
        .items_center()
        .justify_center()
        .size_full()
        .bg(theme.bg_modal_backdrop)
        .child(modal)
        .into_any_element()
}

pub fn render_settlement_modal(app: &RapierDeskApp, cx: &mut Context<RapierDeskApp>) -> AnyElement {
    let theme = Theme::current();
    let (trading_day, content) = match &app.snapshot.phase {
        SessionPhase::SettlementPending {
            trading_day,
            content,
        } => (trading_day.clone(), content.clone()),
        _ => (String::new(), String::new()),
    };

    let modal = div()
        .flex()
        .flex_col()
        .w(px(640.0))
        .p(px(22.0))
        .gap(px(12.0))
        .bg(theme.bg_panel)
        .border_1()
        .border_color(theme.accent_cyan)
        .rounded(px(8.0))
        .shadow_lg()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.text_primary)
                        .child(t!("login.settlement.title").into_owned()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.accent_cyan)
                        .child(t!("login.settlement.trading_day", day = trading_day).into_owned()),
                ),
        )
        .child(
            div()
                .id("settlement-scroll-box")
                .h(px(300.0))
                .p(px(12.0))
                .rounded(px(4.0))
                .bg(theme.bg_canvas)
                .border_1()
                .border_color(theme.border)
                .overflow_y_scroll()
                .text_xs()
                .text_color(theme.text_secondary)
                .child(content),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child(t!("login.settlement.locked_hint").into_owned()),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            Button::new("btn-settlement-disconnect")
                                .outline()
                                .small()
                                .label(t!("login.settlement.disconnect").into_owned())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send_cmd(EngineCommand::Disconnect);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("btn-settlement-confirm")
                                .primary()
                                .small()
                                .label(t!("login.settlement.confirm").into_owned())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send_cmd(EngineCommand::ConfirmSettlement);
                                    cx.notify();
                                })),
                        ),
                ),
        );

    div()
        .flex()
        .items_center()
        .justify_center()
        .size_full()
        .bg(theme.bg_modal_backdrop)
        .child(modal)
        .into_any_element()
}
