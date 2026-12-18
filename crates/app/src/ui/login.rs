use std::path::PathBuf;

use gpui::{AnyElement, App, Context, FontWeight, SharedString, Window, div, prelude::*, px};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::select::{Select, SelectItem};
use gpui_kit::component::Sizable as _;

use crate::engine::brokers::{server_md_front, server_trading_front};
use crate::engine::types::{EngineCommand, SessionPhase};
use crate::ui::RapierDeskApp;
use crate::ui::theme::Theme;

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
        let first_srv = broker
            .servers
            .first()
            .map(|s| s.name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("默认前置");
        let server_summary = if broker.servers.len() > 1 {
            format!("{first_srv} 等{}席位", broker.servers.len())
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
            .child(
                div()
                    .text_xs()
                    .text_color(Theme::text_muted())
                    .child(meta),
            )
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

fn field_group(label: &str, control: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(5.0))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(Theme::text_secondary())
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
    let selected_broker = app.selected_broker();
    let total_brokers = app.snapshot.brokers.len();
    let is_busy = matches!(
        app.snapshot.phase,
        SessionPhase::Connecting | SessionPhase::Authenticating | SessionPhase::LoggingIn
    );

    let card = div()
        .flex()
        .flex_col()
        .w(px(560.0))
        .p(px(24.0))
        .gap(px(14.0))
        .bg(Theme::bg_panel())
        .border_1()
        .border_color(Theme::border_strong())
        .rounded(px(8.0))
        .shadow_lg()
        // Header
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .child(
                            div()
                                .text_lg()
                                .font_weight(FontWeight::BOLD)
                                .text_color(Theme::text_primary())
                                .child("RAPIER DESK"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(Theme::text_muted())
                                .child("Native Rust + GPUI Kit Futures Terminal · Direct SFIT CTP"),
                        ),
                )
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(4.0))
                        .bg(Theme::accent_cyan_bg())
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::accent_cyan())
                        .child("BSL 1.1 · MVP"),
                ),
        )
        .child(div().h(px(1.0)).w_full().bg(Theme::border()))
        // Top: Username & Password (gpui-kit Input)
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .child(div().flex_1().child(field_group(
                    "用户名 / 资金账号 (User ID) *",
                    Input::new(&app.user_id_input).cleanable(true),
                )))
                .child(div().flex_1().child(field_group(
                    "密码 (Password) *",
                    Input::new(&app.password_input).mask_toggle(),
                ))),
        )
        // Second row: AuthCode & AppID (gpui-kit Input)
        .child(
            div()
                .flex()
                .gap(px(12.0))
                .child(div().flex_1().child(field_group(
                    "授权码 (AuthCode) *",
                    Input::new(&app.auth_code_input).cleanable(true),
                )))
                .child(div().flex_1().child(field_group(
                    "AppID (穿透式监管)",
                    Input::new(&app.app_id_input).cleanable(true),
                ))),
        )
        .child(div().h(px(1.0)).w_full().bg(Theme::border()))
        // Bottom section: Broker & Server dropdowns (gpui-kit Select)
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .flex()
                        .gap(px(10.0))
                        .child(div().flex_1().child(field_group(
                            &format!("期货公司 (共 {total_brokers} 项)"),
                            Select::new(&app.broker_select)
                                .placeholder("请选择期货公司")
                                .search_placeholder("搜索期货公司 / 拼音 / BrokerID...")
                                .menu_max_h(px(260.0)),
                        )))
                        .child(div().w(px(140.0)).child(field_group(
                            "席位 / 前置",
                            Select::new(&app.server_select).placeholder("默认前置"),
                        ))),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(Theme::text_muted())
                        .child(format!(
                            "TD: {}  |  MD: {}",
                            server_trading_front(&selected_broker, app.login_server_idx),
                            server_md_front(&selected_broker, app.login_server_idx)
                        )),
                ),
        )
        // Compact broker.xml path loader
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(8.0))
                .child(div().flex_1().child(field_group(
                    "broker.xml 路径 (TODO: 后续切换至云端自动更新)",
                    Input::new(&app.brokers_xml_input).small(),
                )))
                .child(
                    Button::new("btn-load-brokers-xml")
                        .outline()
                        .small()
                        .label("重新加载")
                        .on_click(cx.listener(|this, _, _, cx| {
                            let path = this.brokers_xml_input.read(cx).value().trim().to_owned();
                            if !path.is_empty() {
                                this.config.brokers_xml_path = Some(PathBuf::from(&path));
                                this.persist_config_async();
                                this.send_cmd(EngineCommand::LoadBrokersXml { path });
                                cx.notify();
                            }
                        })),
                ),
        )
        .children(app.snapshot.last_notice.as_ref().map(|n| {
            div()
                .p(px(8.0))
                .rounded(px(4.0))
                .bg(Theme::bg_input())
                .border_1()
                .border_color(Theme::border_strong())
                .text_xs()
                .text_color(Theme::accent_amber())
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
                            .label("登录并认证 (Connect & Authenticate)")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.submit_login(cx);
                                cx.notify();
                            })),
                    ),
                )
                .child(
                    Button::new("btn-login-sim")
                        .outline()
                        .label("离线仿真体验")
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
        .bg(Theme::bg_canvas())
        .child(card)
        .into_any_element()
}

pub fn render_password_change_modal(
    app: &RapierDeskApp,
    reason: &str,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let modal = div()
        .flex()
        .flex_col()
        .w(px(440.0))
        .p(px(22.0))
        .gap(px(12.0))
        .bg(Theme::bg_panel())
        .border_1()
        .border_color(Theme::accent_amber())
        .rounded(px(8.0))
        .shadow_lg()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(Theme::accent_amber())
                .child("Password Change Required (修改交易密码)"),
        )
        .child(
            div()
                .text_xs()
                .text_color(Theme::text_secondary())
                .child(reason.to_owned()),
        )
        .child(field_group(
            "新密码 (至少 6 位)",
            Input::new(&app.new_password_input).mask_toggle(),
        ))
        .children(app.snapshot.last_notice.as_ref().map(|n| {
            div()
                .text_xs()
                .text_color(Theme::up_red())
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
                        .label("取消")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.send_cmd(EngineCommand::Disconnect);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("btn-pwd-submit")
                        .primary()
                        .small()
                        .label("确认修改密码")
                        .on_click(cx.listener(|this, _, _, cx| {
                            let old_password = this.password_input.read(cx).value().to_string();
                            let new_password =
                                this.new_password_input.read(cx).value().to_string();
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
        .bg(Theme::bg_modal_backdrop())
        .child(modal)
        .into_any_element()
}

pub fn render_settlement_modal(
    app: &RapierDeskApp,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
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
        .bg(Theme::bg_panel())
        .border_1()
        .border_color(Theme::accent_cyan())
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
                        .text_color(Theme::text_primary())
                        .child("Settlement Statement Confirmation (结算单确认)"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(Theme::accent_cyan())
                        .child(format!("TradingDay: {trading_day}")),
                ),
        )
        .child(
            div()
                .id("settlement-scroll-box")
                .h(px(300.0))
                .p(px(12.0))
                .rounded(px(4.0))
                .bg(Theme::bg_canvas())
                .border_1()
                .border_color(Theme::border())
                .overflow_y_scroll()
                .text_xs()
                .text_color(Theme::text_secondary())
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
                        .text_color(Theme::text_muted())
                        .child("Order entry remains locked until settlement is confirmed."),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            Button::new("btn-settlement-disconnect")
                                .outline()
                                .small()
                                .label("断开连接")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send_cmd(EngineCommand::Disconnect);
                                    cx.notify();
                                })),
                        )
                        .child(
                            Button::new("btn-settlement-confirm")
                                .primary()
                                .small()
                                .label("确认结算单并进入交易")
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
        .bg(Theme::bg_modal_backdrop())
        .child(modal)
        .into_any_element()
}
