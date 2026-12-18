use std::path::PathBuf;

use gpui::{AnyElement, Context, FontWeight, SharedString, Window, div, prelude::*, px};

use crate::engine::brokers::{primary_md_front, primary_trading_front};
use crate::engine::types::{EngineCommand, SessionPhase};
use crate::ui::theme::Theme;
use crate::ui::{ActiveInputField, RapierDeskApp};

pub fn render_login_screen(
    app: &RapierDeskApp,
    _window: &mut Window,
    cx: &mut Context<RapierDeskApp>,
) -> AnyElement {
    let selected_broker = app.selected_broker();

    let mut broker_list = div().flex().flex_wrap().gap(px(6.0));
    for (idx, broker) in app.snapshot.brokers.iter().enumerate() {
        let active = idx == app.login_broker_idx;
        let label = format!("{} [{}]", broker.broker_name, broker.broker_id);
        broker_list = broker_list.child(
            div()
                .id(SharedString::from(format!("broker-opt-{idx}")))
                .px(px(10.0))
                .py(px(5.0))
                .rounded(px(4.0))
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
                    this.login_broker_idx = idx;
                    cx.notify();
                }))
                .child(label),
        );
    }

    let card = div()
        .flex()
        .flex_col()
        .w(px(540.0))
        .p(px(24.0))
        .gap(px(14.0))
        .bg(Theme::bg_panel())
        .border_1()
        .border_color(Theme::border_strong())
        .rounded(px(8.0))
        .shadow_lg()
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
                                .child("Native Rust + GPUI Futures Terminal · Direct SFIT CTP"),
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
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_secondary())
                        .child("Broker / Trading Front"),
                )
                .child(broker_list)
                .child(
                    div()
                        .text_xs()
                        .text_color(Theme::text_muted())
                        .child(format!(
                            "TD: {}  |  MD: {}",
                            primary_trading_front(&selected_broker),
                            primary_md_front(&selected_broker)
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(8.0))
                .child(
                    div().flex_1().child(input_box(
                        "Q7 brokers.xml Path (optional)",
                        &app.brokers_xml_path,
                        "e.g. /path/to/brokers.xml",
                        false,
                        app.active_input == Some(ActiveInputField::BrokersXmlPath),
                        "input-brokers-xml",
                        cx.listener(|this, _, _, cx| {
                            this.active_input = Some(ActiveInputField::BrokersXmlPath);
                            cx.notify();
                        }),
                    )),
                )
                .child(
                    div()
                        .id("btn-load-brokers-xml")
                        .h(px(32.0))
                        .px(px(12.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(Theme::bg_header())
                        .border_1()
                        .border_color(Theme::border_strong())
                        .hover(|s| s.border_color(Theme::accent_cyan()))
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::text_primary())
                        .on_click(cx.listener(|this, _, _, cx| {
                            let path = this.brokers_xml_path.trim().to_owned();
                            if !path.is_empty() {
                                this.config.brokers_xml_path = Some(PathBuf::from(&path));
                                this.persist_config_async();
                                this.send_cmd(EngineCommand::LoadBrokersXml { path });
                                cx.notify();
                            }
                        }))
                        .child("Load XML"),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(div().flex_1().child(input_box(
                    "Investor / User ID",
                    &app.login_user_id,
                    "Account ID",
                    false,
                    app.active_input == Some(ActiveInputField::UserId),
                    "input-user-id",
                    cx.listener(|this, _, _, cx| {
                        this.active_input = Some(ActiveInputField::UserId);
                        cx.notify();
                    }),
                )))
                .child(div().flex_1().child(input_box(
                    "Password",
                    &app.login_password,
                    "Password",
                    true,
                    app.active_input == Some(ActiveInputField::Password),
                    "input-password",
                    cx.listener(|this, _, _, cx| {
                        this.active_input = Some(ActiveInputField::Password);
                        cx.notify();
                    }),
                ))),
        )
        .child(
            div()
                .flex()
                .gap(px(10.0))
                .child(div().flex_1().child(input_box(
                    "Look-Through AppID (穿透式监管)",
                    &app.login_app_id,
                    "client_app_id",
                    false,
                    app.active_input == Some(ActiveInputField::AppId),
                    "input-app-id",
                    cx.listener(|this, _, _, cx| {
                        this.active_input = Some(ActiveInputField::AppId);
                        cx.notify();
                    }),
                )))
                .child(div().flex_1().child(input_box(
                    "AuthCode",
                    &app.login_auth_code,
                    "0000000000000000",
                    false,
                    app.active_input == Some(ActiveInputField::AuthCode),
                    "input-auth-code",
                    cx.listener(|this, _, _, cx| {
                        this.active_input = Some(ActiveInputField::AuthCode);
                        cx.notify();
                    }),
                ))),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .id("toggle-sim-pwd-change")
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .cursor_pointer()
                        .text_xs()
                        .text_color(Theme::text_secondary())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.simulate_pwd_change = !this.simulate_pwd_change;
                            cx.notify();
                        }))
                        .child(
                            div()
                                .w(px(14.0))
                                .h(px(14.0))
                                .rounded(px(3.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(if app.simulate_pwd_change {
                                    Theme::accent_cyan()
                                } else {
                                    Theme::bg_input()
                                })
                                .border_1()
                                .border_color(Theme::border_strong())
                                .text_xs()
                                .text_color(Theme::bg_canvas())
                                .child(if app.simulate_pwd_change { "✓" } else { "" }),
                        )
                        .child("Simulate broker-enforced password change prompt"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(Theme::text_muted())
                        .child("Click any field to type"),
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
        .child(
            div()
                .id("btn-login-submit")
                .w_full()
                .h(px(38.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.0))
                .cursor_pointer()
                .bg(Theme::accent_blue_btn())
                .hover(|s| s.bg(Theme::accent_blue_btn_hover()))
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(Theme::text_primary())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.submit_login();
                    cx.notify();
                }))
                .child("Connect & Authenticate (登录并认证)"),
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
        .child(input_box(
            "New Password (min 6 chars)",
            &app.new_password_input,
            "Enter new password",
            true,
            app.active_input == Some(ActiveInputField::NewPassword),
            "input-new-password",
            cx.listener(|this, _, _, cx| {
                this.active_input = Some(ActiveInputField::NewPassword);
                cx.notify();
            }),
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
                    div()
                        .id("btn-pwd-cancel")
                        .px(px(14.0))
                        .h(px(32.0))
                        .flex()
                        .items_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(Theme::bg_input())
                        .border_1()
                        .border_color(Theme::border())
                        .text_xs()
                        .text_color(Theme::text_secondary())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.send_cmd(EngineCommand::Disconnect);
                            cx.notify();
                        }))
                        .child("Cancel"),
                )
                .child(
                    div()
                        .id("btn-pwd-submit")
                        .px(px(16.0))
                        .h(px(32.0))
                        .flex()
                        .items_center()
                        .rounded(px(4.0))
                        .cursor_pointer()
                        .bg(Theme::accent_blue_btn())
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(Theme::text_primary())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.send_cmd(EngineCommand::SubmitPasswordChange {
                                old_password: this.login_password.clone(),
                                new_password: this.new_password_input.clone(),
                            });
                            cx.notify();
                        }))
                        .child("Update Password"),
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
            content,
            trading_day,
        } => (trading_day.clone(), content.clone()),
        _ => (String::new(), String::new()),
    };

    let modal = div()
        .flex()
        .flex_col()
        .w(px(680.0))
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
                        .child("Daily Settlement Confirmation (交易结算单确认)"),
                )
                .child(
                    div()
                        .px(px(8.0))
                        .py(px(2.0))
                        .rounded(px(3.0))
                        .bg(Theme::accent_amber_bg())
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(Theme::accent_amber())
                        .child(format!("Trading Day {trading_day}")),
                ),
        )
        .child(
            div()
                .w_full()
                .p(px(12.0))
                .rounded(px(4.0))
                .bg(Theme::bg_input())
                .border_1()
                .border_color(Theme::border())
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
                        .child("Order entry is locked until settlement is confirmed."),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("btn-settlement-disconnect")
                                .px(px(14.0))
                                .h(px(34.0))
                                .flex()
                                .items_center()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(Theme::bg_input())
                                .border_1()
                                .border_color(Theme::border())
                                .text_xs()
                                .text_color(Theme::text_secondary())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send_cmd(EngineCommand::Disconnect);
                                    cx.notify();
                                }))
                                .child("Disconnect"),
                        )
                        .child(
                            div()
                                .id("btn-settlement-confirm")
                                .px(px(18.0))
                                .h(px(34.0))
                                .flex()
                                .items_center()
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .bg(Theme::accent_blue_btn())
                                .hover(|s| s.bg(Theme::accent_blue_btn_hover()))
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(Theme::text_primary())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.send_cmd(EngineCommand::ConfirmSettlement);
                                    cx.notify();
                                }))
                                .child("Confirm Settlement & Enable Trading (确认结算单)"),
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

#[allow(clippy::too_many_arguments)]
fn input_box(
    label: &str,
    value: &str,
    placeholder: &str,
    masked: bool,
    focused: bool,
    id: &'static str,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let display = if value.is_empty() {
        placeholder.to_owned()
    } else if masked {
        "•".repeat(value.chars().count())
    } else {
        value.to_owned()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(4.0))
        .child(
            div()
                .text_xs()
                .text_color(Theme::text_secondary())
                .child(label.to_owned()),
        )
        .child(
            div()
                .id(id)
                .h(px(32.0))
                .px(px(10.0))
                .flex()
                .items_center()
                .rounded(px(4.0))
                .cursor_pointer()
                .bg(Theme::bg_input())
                .border_1()
                .border_color(if focused {
                    Theme::border_focus()
                } else {
                    Theme::border_strong()
                })
                .text_xs()
                .text_color(if value.is_empty() {
                    Theme::text_muted()
                } else {
                    Theme::text_primary()
                })
                .on_click(on_click)
                .child(if focused {
                    format!("{display}│")
                } else {
                    display
                }),
        )
        .into_any_element()
}
