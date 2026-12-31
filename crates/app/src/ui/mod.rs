mod bottom_tabs;
mod chart_panel;
mod depth_panel;
mod ime;
mod login;
mod order_ticket;
mod quote_board;
mod theme;
mod tray;
mod workspace;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable as _, Global, KeyBinding, KeyDownEvent,
    Menu, MenuItem, Pixels, Point, SharedString, Subscription, Window, WindowBounds, WindowOptions,
    div, prelude::*, px, size,
};

gpui_kit::actions!(rapier_desk, [ShowWindow, HideWindow, QuitApp]);

struct AllowQuit(Arc<AtomicBool>);
impl Global for AllowQuit {}

struct CloseToBackground(bool);
impl Global for CloseToBackground {}

struct TrayGlobal(tray::StatusBarTray);
impl Global for TrayGlobal {}

fn restore_main_window(cx: &mut App) {
    cx.activate(true);
    let windows = cx.windows();
    for handle in windows {
        let _ = handle.update(cx, |_, window, _| {
            window.activate_window();
        });
    }
}

fn hide_to_background(cx: &mut App) {
    #[cfg(target_os = "macos")]
    cx.hide();

    #[cfg(not(target_os = "macos"))]
    {
        let windows = cx.windows();
        for handle in windows {
            let _ = handle.update(cx, |_, window, _| {
                window.minimize_window();
            });
        }
    }
}

fn should_allow_close(cx: &App) -> bool {
    cx.try_global::<AllowQuit>()
        .is_some_and(|q| q.0.load(Ordering::SeqCst))
        || !cx.try_global::<CloseToBackground>().is_some_and(|c| c.0)
}

fn sync_app_menus(cx: &mut App) {
    cx.set_menus(vec![Menu::new("Rapier Desk").items(vec![
        MenuItem::action(t!("common.menu.show_window").into_owned(), ShowWindow),
        MenuItem::action(t!("common.menu.hide_window").into_owned(), HideWindow),
        MenuItem::separator(),
        MenuItem::action(t!("common.menu.quit").into_owned(), QuitApp),
    ])]);
    cx.set_dock_menu(vec![MenuItem::action(
        t!("common.menu.show_window").into_owned(),
        ShowWindow,
    )]);
    if let Some(tray) = cx.try_global::<TrayGlobal>() {
        tray.0.update_locale();
    }
}
use gpui_kit::component::IndexPath;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::select::{SearchableVec, SelectEvent, SelectState};
use gpui_kit::component::theme::Theme as KitTheme;
use rapier_core::{
    AppConfig, BrokerConfig, ChartPeriod, Direction, Exchange, Instrument, LocalePreference,
    SavedCredentials, ThemePreference,
};
use rust_i18n::t;

use crate::engine::brokers::{SIM_BROKER_ID, builtin_simulation_broker, default_brokers_xml_path};
use crate::engine::types::{
    EngineCommand, LoginCommand, OffsetMode, OrderSubmitCommand, QuoteRow, SessionPhase,
    TicketPricingMode, UiSnapshot,
};
use crate::i18n;
use crate::ui::login::{BrokerOption, ServerOption};
use crate::ui::theme::Theme;

/// Exchange filter pills on the Quote Board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExchangeFilter {
    All,
    Shfe,
    Ine,
    Dce,
    Czce,
    Cffex,
    Gfex,
}

impl ExchangeFilter {
    pub fn matches(self, ex: &Exchange) -> bool {
        match self {
            Self::All => true,
            Self::Shfe => *ex == Exchange::SHFE,
            Self::Ine => *ex == Exchange::INE,
            Self::Dce => *ex == Exchange::DCE,
            Self::Czce => *ex == Exchange::CZCE,
            Self::Cffex => *ex == Exchange::CFFEX,
            Self::Gfex => *ex == Exchange::GFEX,
        }
    }
}

/// Active bottom dock tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomTab {
    PositionSummary,
    PositionDetail,
    WorkingOrders,
    AllOrders,
    Trades,
}

impl BottomTab {
    pub const ALL: [Self; 5] = [
        Self::PositionSummary,
        Self::PositionDetail,
        Self::WorkingOrders,
        Self::AllOrders,
        Self::Trades,
    ];

    pub fn index(self) -> usize {
        match self {
            Self::PositionSummary => 0,
            Self::PositionDetail => 1,
            Self::WorkingOrders => 2,
            Self::AllOrders => 3,
            Self::Trades => 4,
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::PositionSummary)
    }
}

/// Destructive quick action awaiting inline double-confirmation.
#[derive(Debug, Clone)]
pub enum PendingConfirmAction {
    CancelByContract(String),
    CancelAll,
    ReversePosition(String, Direction),
    CloseAll,
}

impl PendingConfirmAction {
    pub fn label(&self) -> String {
        match self {
            Self::CancelByContract(c) => {
                t!("ticket.confirm_cancel_contract", contract = c).into_owned()
            }
            Self::CancelAll => t!("ticket.confirm_cancel_all").into_owned(),
            Self::ReversePosition(c, dir) => {
                let dir_label = if *dir == Direction::Buy {
                    t!("common.dir.long")
                } else {
                    t!("common.dir.short")
                };
                t!("ticket.confirm_reverse", contract = c, dir = dir_label).into_owned()
            }
            Self::CloseAll => t!("ticket.confirm_close_all").into_owned(),
        }
    }
}

/// Root GPUI view for Rapier Desk.
///
/// Strictly separated from the background engine thread:
/// - Never blocks, performs sync disk I/O, or acquires engine locks inside `Render::render` or event handlers.
/// - Drains coalesced `UiSnapshot`s on a fixed 16-33ms async timer loop (`cx.background_executor().timer`).
/// - Standard desktop controls (Input, Select, Button, TabBar) are powered by `gpui-kit`.
pub struct RapierDeskApp {
    cmd_tx: Sender<EngineCommand>,
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,

    pub config: AppConfig,
    pub snapshot: UiSnapshot,

    // gpui-kit standard login controls
    pub user_id_input: Entity<InputState>,
    pub password_input: Entity<InputState>,
    pub auth_code_input: Entity<InputState>,
    pub app_id_input: Entity<InputState>,
    pub brokers_xml_input: Entity<InputState>,
    pub new_password_input: Entity<InputState>,
    pub broker_select: Entity<SelectState<SearchableVec<BrokerOption>>>,
    pub server_select: Entity<SelectState<SearchableVec<ServerOption>>>,
    password_ime_guard: ime::PasswordImeGuard,

    pub login_broker_idx: usize,
    pub login_server_idx: usize,
    pub simulate_pwd_change: bool,
    broker_restored_from_config: bool,
    brokers_dirty: bool,
    servers_dirty: bool,
    last_broker_count: usize,
    last_applied_credentials_seq: u64,
    pending_credentials_fill: Option<(String, Option<SavedCredentials>)>,
    credentials_loaded_for_broker: Option<String>,
    pub has_saved_credentials: bool,
    auto_confirm_settlement: bool,

    // Trading workspace state
    pub exchange_filter: ExchangeFilter,
    pub selected_instrument: String,
    pub active_bottom_tab: BottomTab,

    // Intraday chart state (opened on contract double-click)
    pub show_chart: bool,
    pub chart_period: ChartPeriod,
    pub chart_visible_bars: usize,
    pub chart_pan_offset: usize,
    pub chart_hover_pos: Option<Point<Pixels>>,
    pub chart_drag_start_x: Option<Pixels>,
    pub chart_drag_start_pan: usize,
    pub chart_last_bounds: Option<Bounds<Pixels>>,

    // Order ticket state
    pub ticket_direction: Direction,
    pub ticket_offset: OffsetMode,
    pub ticket_pricing: TicketPricingMode,
    pub ticket_limit_price: Option<f64>,
    pub ticket_slippage_ticks: i64,
    pub ticket_volume: i32,
    pub next_client_token: u64,
    pub local_pending_token: Option<u64>,
    pub pending_confirm: Option<PendingConfirmAction>,
}

impl RapierDeskApp {
    pub fn new(
        cmd_tx: Sender<EngineCommand>,
        snap_rx: Receiver<UiSnapshot>,
        config: AppConfig,
        auto_login_sim: bool,
        initial_chart: Option<ChartPeriod>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        let refresh_ms = config.effective_ui_refresh_ms();

        // Spawn fixed 16-33ms UI refresh poller (drains bounded crossbeam-channel non-blockingly).
        cx.spawn(async move |this, cx| {
            let mut ticks_since_clock = 0u32;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(refresh_ms))
                    .await;

                // Drain all pending snapshots and keep only the latest coalesced frame.
                let mut latest: Option<UiSnapshot> = None;
                while let Ok(snap) = snap_rx.try_recv() {
                    latest = Some(snap);
                }

                ticks_since_clock = ticks_since_clock.wrapping_add(1);
                let refresh_clock = ticks_since_clock.is_multiple_of(20);

                if latest.is_some() || refresh_clock {
                    let ok = this.update(cx, |app, cx| {
                        if let Some(snap) = latest {
                            app.apply_snapshot(snap);
                        }
                        cx.notify();
                    });
                    if ok.is_err() {
                        break;
                    }
                }
            }
        })
        .detach();

        let default_xml_path = config
            .brokers_xml_path
            .clone()
            .filter(|p| p.is_file())
            .or_else(default_brokers_xml_path)
            .map(|p| p.display().to_string())
            .unwrap_or_default();

        let user_id_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("login.user_id_placeholder").into_owned())
        });
        let password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("login.password_placeholder").into_owned())
                .masked(true)
                .validate(|text, _| ime::is_valid_password_input(text))
        });
        let auth_code_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("login.auth_code_placeholder").into_owned())
        });
        let app_id_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t!("login.app_id_placeholder").into_owned())
        });
        let brokers_xml_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("login.brokers_xml_placeholder").into_owned())
                .default_value(default_xml_path)
        });
        let new_password_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("login.pwd_modal.new_password_placeholder").into_owned())
                .masked(true)
                .validate(|text, _| ime::is_valid_password_input(text))
        });

        let initial_snap = UiSnapshot::default();
        let initial_brokers = build_broker_options(&initial_snap.brokers);
        let initial_servers = build_server_options(
            initial_snap
                .brokers
                .first()
                .cloned()
                .unwrap_or_else(builtin_simulation_broker)
                .servers
                .as_slice(),
        );

        let broker_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(initial_brokers),
                Some(IndexPath::default()),
                window,
                cx,
            )
            .searchable(true)
        });
        let server_select = cx.new(|cx| {
            SelectState::new(
                SearchableVec::new(initial_servers),
                Some(IndexPath::default()),
                window,
                cx,
            )
        });

        let sub_broker = cx.subscribe(
            &broker_select,
            |this, _select, event: &SelectEvent<SearchableVec<BrokerOption>>, cx| {
                if let SelectEvent::Confirm(Some(idx)) = event {
                    this.login_broker_idx = *idx;
                    this.login_server_idx = 0;
                    this.servers_dirty = true;
                    let broker_id = this.selected_broker().broker_id;
                    if broker_id != SIM_BROKER_ID && this.config.remember_credentials {
                        this.send_cmd(EngineCommand::LoadCredentials { broker_id });
                    } else {
                        this.has_saved_credentials = false;
                        if this.credentials_loaded_for_broker.is_some() {
                            this.pending_credentials_fill = Some((broker_id, None));
                        }
                    }
                    cx.notify();
                }
            },
        );
        let sub_server = cx.subscribe(
            &server_select,
            |this, _select, event: &SelectEvent<SearchableVec<ServerOption>>, cx| {
                if let SelectEvent::Confirm(Some(idx)) = event {
                    this.login_server_idx = *idx;
                    cx.notify();
                }
            },
        );
        let sub_pwd_ime = cx.subscribe_in(
            &password_input,
            window,
            |this, _input, event: &InputEvent, window, _cx| match event {
                InputEvent::Focus => this.password_ime_guard.activate(window),
                InputEvent::Blur => this.password_ime_guard.deactivate(Some(window)),
                _ => {}
            },
        );
        let sub_new_pwd_ime = cx.subscribe_in(
            &new_password_input,
            window,
            |this, _input, event: &InputEvent, window, _cx| match event {
                InputEvent::Focus => this.password_ime_guard.activate(window),
                InputEvent::Blur => this.password_ime_guard.deactivate(Some(window)),
                _ => {}
            },
        );

        let ticket_volume = config.default_order_volume.max(1);
        let ticket_slippage_ticks = config.default_slippage_ticks;

        let mut app = Self {
            cmd_tx,
            focus_handle,
            _subscriptions: vec![sub_broker, sub_server, sub_pwd_ime, sub_new_pwd_ime],
            config,
            snapshot: initial_snap,
            user_id_input,
            password_input,
            auth_code_input,
            app_id_input,
            brokers_xml_input,
            new_password_input,
            broker_select,
            server_select,
            password_ime_guard: ime::PasswordImeGuard::default(),
            login_broker_idx: 0,
            login_server_idx: 0,
            simulate_pwd_change: false,
            broker_restored_from_config: false,
            brokers_dirty: true,
            servers_dirty: true,
            last_broker_count: 0,
            last_applied_credentials_seq: 0,
            pending_credentials_fill: None,
            credentials_loaded_for_broker: None,
            has_saved_credentials: false,
            auto_confirm_settlement: auto_login_sim,
            exchange_filter: ExchangeFilter::All,
            selected_instrument: "rb2510".to_owned(),
            active_bottom_tab: BottomTab::PositionSummary,
            show_chart: initial_chart.is_some(),
            chart_period: initial_chart.unwrap_or(ChartPeriod::Timeshare),
            chart_visible_bars: 80,
            chart_pan_offset: 0,
            chart_hover_pos: None,
            chart_drag_start_x: None,
            chart_drag_start_pan: 0,
            chart_last_bounds: None,
            ticket_direction: Direction::Buy,
            ticket_offset: OffsetMode::Auto,
            ticket_pricing: TicketPricingMode::Counterparty,
            ticket_limit_price: None,
            ticket_slippage_ticks,
            ticket_volume,
            next_client_token: 1,
            local_pending_token: None,
            pending_confirm: None,
        };

        if auto_login_sim {
            app.submit_sim_login();
        }
        if initial_chart.is_some() {
            app.send_cmd(EngineCommand::SelectChartContract {
                instrument_id: app.selected_instrument.clone(),
            });
        }

        app
    }

    fn apply_snapshot(&mut self, snap: UiSnapshot) {
        // Auto-confirm settlement once engine reaches SettlementPending under --auto-login.
        if self.auto_confirm_settlement
            && matches!(snap.phase, SessionPhase::SettlementPending { .. })
        {
            self.auto_confirm_settlement = false;
            self.send_cmd(EngineCommand::ConfirmSettlement);
        }

        // Only clear local Pending double-click guard once the engine has actually processed
        // `token` (fixes race when an older in-flight snapshot is drained before SubmitOrder).
        if let Some(token) = self.local_pending_token
            && snap.last_processed_client_token >= token
            && !snap.pending_instruments.contains(&self.selected_instrument)
        {
            self.local_pending_token = None;
        }

        if !snap.quotes.is_empty()
            && !snap
                .quotes
                .iter()
                .any(|q| q.instrument_id == self.selected_instrument)
        {
            self.selected_instrument = snap.quotes[0].instrument_id.clone();
        }

        let brokers_changed = snap.brokers.len() != self.last_broker_count
            || snap.brokers.first().map(|b| b.broker_id.as_str())
                != self.snapshot.brokers.first().map(|b| b.broker_id.as_str());

        if !self.broker_restored_from_config && !snap.brokers.is_empty() {
            self.broker_restored_from_config = true;
            if let Some(last_id) = &self.config.last_broker_id
                && last_id != SIM_BROKER_ID
                && let Some(idx) = snap.brokers.iter().position(|b| &b.broker_id == last_id)
            {
                self.login_broker_idx = idx;
                self.login_server_idx = self
                    .config
                    .last_server_name
                    .as_deref()
                    .and_then(|name| {
                        snap.brokers[idx]
                            .servers
                            .iter()
                            .position(|s| s.name == name)
                    })
                    .unwrap_or(0);
            }
            if !self.auto_confirm_settlement
                && self.config.remember_credentials
                && let Some(broker) = snap.brokers.get(self.login_broker_idx)
                && broker.broker_id != SIM_BROKER_ID
            {
                self.send_cmd(EngineCommand::LoadCredentials {
                    broker_id: broker.broker_id.clone(),
                });
            }
        }
        if !snap.brokers.is_empty() && self.login_broker_idx >= snap.brokers.len() {
            self.login_broker_idx = 0;
            self.login_server_idx = 0;
        }

        if let Some(res) = &snap.loaded_credentials
            && res.seq > self.last_applied_credentials_seq
        {
            self.last_applied_credentials_seq = res.seq;
            self.pending_credentials_fill = Some((res.broker_id.clone(), res.credentials.clone()));
        }

        if brokers_changed {
            self.last_broker_count = snap.brokers.len();
            self.brokers_dirty = true;
            self.servers_dirty = true;
        }

        self.snapshot = snap;
    }

    fn sync_dropdown_models(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.brokers_dirty {
            self.brokers_dirty = false;
            let options = build_broker_options(&self.snapshot.brokers);
            let sel_idx = self.login_broker_idx;
            self.broker_select.update(cx, |state, cx| {
                state.set_items(SearchableVec::new(options), window, cx);
                state.set_selected_index(Some(IndexPath::new(sel_idx)), window, cx);
            });
        }

        if self.servers_dirty {
            self.servers_dirty = false;
            let broker = self.selected_broker();
            let options = build_server_options(&broker.servers);
            let sel_idx = self.login_server_idx.min(options.len().saturating_sub(1));
            self.login_server_idx = sel_idx;
            self.server_select.update(cx, |state, cx| {
                state.set_items(SearchableVec::new(options), window, cx);
                state.set_selected_index(Some(IndexPath::new(sel_idx)), window, cx);
            });
        }

        if let Some((broker_id, maybe_creds)) = self.pending_credentials_fill.take()
            && self.selected_broker().broker_id == broker_id
        {
            match maybe_creds {
                Some(creds) => {
                    self.user_id_input.update(cx, |s, cx| {
                        s.set_value(creds.user_id, window, cx);
                    });
                    self.password_input.update(cx, |s, cx| {
                        s.set_value(creds.password, window, cx);
                    });
                    self.app_id_input.update(cx, |s, cx| {
                        s.set_value(creds.app_id, window, cx);
                    });
                    self.auth_code_input.update(cx, |s, cx| {
                        s.set_value(creds.auth_code, window, cx);
                    });
                    self.has_saved_credentials = true;
                    self.credentials_loaded_for_broker = Some(broker_id);
                }
                None => {
                    self.has_saved_credentials = false;
                    if self.credentials_loaded_for_broker.is_some() {
                        self.user_id_input.update(cx, |s, cx| {
                            s.set_value("", window, cx);
                        });
                        self.password_input.update(cx, |s, cx| {
                            s.set_value("", window, cx);
                        });
                        self.app_id_input.update(cx, |s, cx| {
                            s.set_value("", window, cx);
                        });
                        self.auth_code_input.update(cx, |s, cx| {
                            s.set_value("", window, cx);
                        });
                        self.credentials_loaded_for_broker = None;
                    }
                }
            }
        }
    }

    pub fn send_cmd(&self, cmd: EngineCommand) {
        let _ = self.cmd_tx.try_send(cmd);
    }

    /// Offload config persistence to the background engine thread (zero sync disk I/O on UI thread).
    pub fn persist_config_async(&self) {
        self.send_cmd(EngineCommand::SaveConfig(self.config.clone()));
    }

    /// Toggle Dark / Light theme across both Rapier Desk palette and `gpui-kit` controls.
    pub fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.theme_mode = match self.config.theme_mode {
            ThemePreference::Dark => ThemePreference::Light,
            ThemePreference::Light => ThemePreference::Dark,
        };
        Theme::set_preference(self.config.theme_mode);
        KitTheme::change(Theme::kit_mode(self.config.theme_mode), Some(window), cx);
        self.persist_config_async();
        cx.notify();
    }

    /// Toggle Simplified Chinese (`zh-CN`) / English (`en`) UI locale dynamically.
    pub fn toggle_locale(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.config.locale = match self.config.locale {
            LocalePreference::ZhCn => LocalePreference::En,
            LocalePreference::En => LocalePreference::ZhCn,
        };
        i18n::set_locale(self.config.locale);
        sync_app_menus(cx);
        self.refresh_localized_inputs(window, cx);
        self.brokers_dirty = true;
        self.servers_dirty = true;
        self.persist_config_async();
        cx.notify();
    }

    fn refresh_localized_inputs(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.user_id_input.update(cx, |s, cx| {
            s.set_placeholder(t!("login.user_id_placeholder").into_owned(), window, cx);
        });
        self.password_input.update(cx, |s, cx| {
            s.set_placeholder(t!("login.password_placeholder").into_owned(), window, cx);
        });
        self.auth_code_input.update(cx, |s, cx| {
            s.set_placeholder(t!("login.auth_code_placeholder").into_owned(), window, cx);
        });
        self.app_id_input.update(cx, |s, cx| {
            s.set_placeholder(t!("login.app_id_placeholder").into_owned(), window, cx);
        });
        self.brokers_xml_input.update(cx, |s, cx| {
            s.set_placeholder(t!("login.brokers_xml_placeholder").into_owned(), window, cx);
        });
        self.new_password_input.update(cx, |s, cx| {
            s.set_placeholder(
                t!("login.pwd_modal.new_password_placeholder").into_owned(),
                window,
                cx,
            );
        });
    }

    pub fn selected_broker(&self) -> BrokerConfig {
        self.snapshot
            .brokers
            .get(self.login_broker_idx)
            .cloned()
            .unwrap_or_else(builtin_simulation_broker)
    }

    pub fn selected_quote(&self) -> Option<&QuoteRow> {
        self.snapshot
            .quotes
            .iter()
            .find(|q| q.instrument_id == self.selected_instrument)
            .or_else(|| self.snapshot.quotes.first())
    }

    pub fn selected_instrument_info(&self) -> Option<&Instrument> {
        self.snapshot
            .instruments
            .iter()
            .find(|i| i.instrument_id == self.selected_instrument)
    }

    pub fn filtered_quote_indices(&self) -> Vec<usize> {
        self.snapshot
            .quotes
            .iter()
            .enumerate()
            .filter(|(_, q)| self.exchange_filter.matches(&q.exchange))
            .map(|(i, _)| i)
            .collect()
    }

    pub fn select_instrument(&mut self, inst_id: &str) {
        self.selected_instrument = inst_id.to_owned();
        if let Some(q) = self.selected_quote() {
            self.ticket_limit_price = Some(q.last_price());
        }
    }

    pub fn open_chart_for(&mut self, inst_id: &str) {
        self.select_instrument(inst_id);
        self.show_chart = true;
        self.chart_pan_offset = 0;
        self.chart_hover_pos = None;
        self.chart_drag_start_x = None;
        self.send_cmd(EngineCommand::SelectChartContract {
            instrument_id: inst_id.to_owned(),
        });
    }

    pub fn submit_login(&mut self, cx: &App) {
        let broker = self.selected_broker();
        let user_id = self.user_id_input.read(cx).value().trim().to_owned();
        let password = self.password_input.read(cx).value().to_string();
        let app_id = self.app_id_input.read(cx).value().trim().to_owned();
        let auth_code = self.auth_code_input.read(cx).value().trim().to_owned();

        self.config.last_broker_id = Some(broker.broker_id.clone());
        self.config.last_server_name = broker
            .servers
            .get(self.login_server_idx)
            .map(|s| s.name.clone())
            .filter(|s| !s.is_empty());
        self.persist_config_async();

        self.send_cmd(EngineCommand::Login(LoginCommand {
            broker,
            server_idx: self.login_server_idx,
            user_id,
            password,
            app_id,
            auth_code,
            remember_credentials: self.config.remember_credentials,
            simulate_password_change: self.simulate_pwd_change,
        }));
    }

    pub fn submit_sim_login(&mut self) {
        self.send_cmd(EngineCommand::Login(LoginCommand {
            broker: builtin_simulation_broker(),
            server_idx: 0,
            user_id: "88001234".to_owned(),
            password: "sim-password".to_owned(),
            app_id: "rapier_desk_mvp".to_owned(),
            auth_code: "0000000000000000".to_owned(),
            remember_credentials: false,
            simulate_password_change: self.simulate_pwd_change,
        }));
    }

    pub fn clear_saved_credentials(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let broker_id = self.selected_broker().broker_id;
        self.user_id_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
        });
        self.password_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
        });
        self.app_id_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
        });
        self.auth_code_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
        });
        self.has_saved_credentials = false;
        self.credentials_loaded_for_broker = None;
        if broker_id != SIM_BROKER_ID {
            self.send_cmd(EngineCommand::DeleteCredentials { broker_id });
        }
        cx.notify();
    }

    pub fn submit_current_ticket(&mut self) {
        if self.local_pending_token.is_some() || !self.snapshot.phase.is_ready() {
            return;
        }
        let token = self.next_client_token;
        self.next_client_token += 1;
        self.local_pending_token = Some(token);

        self.send_cmd(EngineCommand::SubmitOrder(OrderSubmitCommand {
            client_token: token,
            instrument_id: self.selected_instrument.clone(),
            direction: self.ticket_direction,
            offset_mode: self.ticket_offset,
            auto_priority: self.config.auto_offset_priority,
            pricing_mode: self.ticket_pricing,
            limit_price: self.ticket_limit_price,
            slippage_ticks: self.ticket_slippage_ticks,
            volume: self.ticket_volume,
            max_order_volume: self.config.max_order_volume,
        }));
    }

    pub fn close_position_one_click(
        &mut self,
        instrument_id: &str,
        pos_direction: Direction,
        avail_volume: i32,
    ) {
        if avail_volume <= 0 {
            return;
        }
        let token = self.next_client_token;
        self.next_client_token += 1;
        self.send_cmd(EngineCommand::SubmitOrder(OrderSubmitCommand {
            client_token: token,
            instrument_id: instrument_id.to_owned(),
            direction: pos_direction.opposite(),
            offset_mode: OffsetMode::Auto,
            auto_priority: self.config.auto_offset_priority,
            pricing_mode: TicketPricingMode::Counterparty,
            limit_price: None,
            slippage_ticks: 1,
            volume: avail_volume,
            max_order_volume: self.config.max_order_volume,
        }));
    }

    pub fn trigger_reverse_selected(&mut self) {
        if let Some(pos) = self
            .snapshot
            .position_summaries
            .iter()
            .find(|p| p.instrument_id == self.selected_instrument)
        {
            self.trigger_quick_action(PendingConfirmAction::ReversePosition(
                pos.instrument_id.clone(),
                pos.direction,
            ));
        }
    }

    pub fn trigger_quick_action(&mut self, action: PendingConfirmAction) {
        if self.config.confirm_quick_actions {
            self.pending_confirm = Some(action);
        } else {
            self.execute_action(action);
        }
    }

    pub fn execute_pending_confirm(&mut self) {
        if let Some(action) = self.pending_confirm.take() {
            self.execute_action(action);
        }
    }

    fn execute_action(&mut self, action: PendingConfirmAction) {
        match action {
            PendingConfirmAction::CancelByContract(instrument_id) => {
                self.send_cmd(EngineCommand::CancelByContract { instrument_id });
            }
            PendingConfirmAction::CancelAll => {
                self.send_cmd(EngineCommand::CancelAll);
            }
            PendingConfirmAction::ReversePosition(instrument_id, direction) => {
                self.send_cmd(EngineCommand::ReversePosition {
                    instrument_id,
                    direction,
                    auto_priority: self.config.auto_offset_priority,
                });
            }
            PendingConfirmAction::CloseAll => {
                self.send_cmd(EngineCommand::CloseAllPositions {
                    auto_priority: self.config.auto_offset_priority,
                });
            }
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.snapshot.phase.is_ready() {
            return;
        }
        match event.keystroke.key.as_str() {
            "f1" => {
                self.ticket_direction = Direction::Buy;
                cx.notify();
            }
            "f2" => {
                self.ticket_direction = Direction::Sell;
                cx.notify();
            }
            "escape" => {
                if self.pending_confirm.is_some() {
                    self.pending_confirm = None;
                } else if self.show_chart {
                    self.show_chart = false;
                }
                cx.notify();
            }
            "1" => {
                self.active_bottom_tab = BottomTab::PositionSummary;
                cx.notify();
            }
            "2" => {
                self.active_bottom_tab = BottomTab::PositionDetail;
                cx.notify();
            }
            "3" => {
                self.active_bottom_tab = BottomTab::WorkingOrders;
                cx.notify();
            }
            "4" => {
                self.active_bottom_tab = BottomTab::AllOrders;
                cx.notify();
            }
            "5" => {
                self.active_bottom_tab = BottomTab::Trades;
                cx.notify();
            }
            _ => {}
        }
    }
}

fn build_broker_options(brokers: &[BrokerConfig]) -> Vec<BrokerOption> {
    brokers
        .iter()
        .enumerate()
        .map(|(i, b)| BrokerOption::from_config(i, b))
        .collect()
}

fn build_server_options(servers: &[rapier_core::BrokerServer]) -> Vec<ServerOption> {
    if servers.is_empty() {
        return vec![ServerOption {
            index: 0,
            label: SharedString::from(t!("login.server_default").into_owned()),
        }];
    }
    servers
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let label = if s.name.is_empty() {
                t!("login.server_numbered", index = i + 1).into_owned()
            } else {
                s.name.clone()
            };
            ServerOption {
                index: i,
                label: SharedString::from(label),
            }
        })
        .collect()
}

impl Render for RapierDeskApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_dropdown_models(window, cx);

        let any_password_focused = match &self.snapshot.phase {
            SessionPhase::Disconnected
            | SessionPhase::Connecting
            | SessionPhase::Authenticating
            | SessionPhase::LoggingIn => self
                .password_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window),
            SessionPhase::PasswordChangeRequired { .. } => self
                .new_password_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window),
            SessionPhase::SettlementPending { .. } | SessionPhase::Ready => false,
        };
        if self.password_ime_guard.is_active() && !any_password_focused {
            self.password_ime_guard.deactivate(Some(window));
        }

        let content = match &self.snapshot.phase {
            SessionPhase::Disconnected
            | SessionPhase::Connecting
            | SessionPhase::Authenticating
            | SessionPhase::LoggingIn => login::render_login_screen(self, window, cx),
            SessionPhase::PasswordChangeRequired { reason } => {
                let reason = reason.clone();
                login::render_password_change_modal(self, &reason, cx)
            }
            SessionPhase::SettlementPending { .. } => login::render_settlement_modal(self, cx),
            SessionPhase::Ready => workspace::render_workspace(self, window, cx),
        };

        div()
            .id("rapier-desk-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .on_key_down(cx.listener(Self::handle_key_down))
            .child(content)
    }
}

/// Launch the native cross-platform GPUI Kit desktop application.
pub fn run(
    cmd_tx: Sender<EngineCommand>,
    snap_rx: Receiver<UiSnapshot>,
    config: AppConfig,
    auto_login_sim: bool,
    initial_chart: Option<ChartPeriod>,
) {
    let app = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    app.on_reopen(|cx| {
        restore_main_window(cx);
    });
    app.run(move |cx: &mut App| {
        gpui_kit::init(cx);
        i18n::set_locale(config.locale);
        Theme::set_preference(config.theme_mode);
        KitTheme::change(Theme::kit_mode(config.theme_mode), None, cx);

        let allow_quit = Arc::new(AtomicBool::new(false));
        cx.set_global(AllowQuit(allow_quit.clone()));
        cx.set_global(CloseToBackground(config.close_to_background));
        cx.set_global(TrayGlobal(tray::StatusBarTray::new(
            cmd_tx.clone(),
            allow_quit.clone(),
        )));

        #[cfg(target_os = "macos")]
        cx.bind_keys([
            KeyBinding::new("cmd-q", QuitApp, None),
            KeyBinding::new("cmd-h", HideWindow, None),
        ]);
        #[cfg(not(target_os = "macos"))]
        cx.bind_keys([KeyBinding::new("ctrl-q", QuitApp, None)]);

        cx.on_action(|_: &ShowWindow, cx| {
            restore_main_window(cx);
        });
        cx.on_action(|_: &HideWindow, cx| {
            hide_to_background(cx);
        });
        let cmd_tx_action_quit = cmd_tx.clone();
        cx.on_action(move |_: &QuitApp, cx| {
            if let Some(q) = cx.try_global::<AllowQuit>() {
                q.0.store(true, Ordering::SeqCst);
            }
            let _ = cmd_tx_action_quit.try_send(EngineCommand::Shutdown);
            cx.quit();
        });

        sync_app_menus(cx);

        let cmd_tx_app_quit = cmd_tx.clone();
        cx.on_app_quit(move |cx| {
            if let Some(tray) = cx.try_global::<TrayGlobal>() {
                tray.0.remove();
            }
            let _ = cmd_tx_app_quit.try_send(EngineCommand::Shutdown);
            async {}
        })
        .detach();

        cx.on_window_closed(|cx, _window_id| {
            if cx.windows().is_empty() && should_allow_close(cx) {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1420.0), px(880.0)), cx);
        let cmd_tx_win = cmd_tx.clone();
        let open_task = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            move |window, cx| {
                window.on_window_should_close(cx, |window, cx| {
                    if should_allow_close(cx) {
                        return true;
                    }
                    #[cfg(target_os = "macos")]
                    {
                        let _ = window;
                        cx.hide();
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        window.minimize_window();
                    }
                    false
                });
                cx.new(|cx| {
                    RapierDeskApp::new(
                        cmd_tx_win,
                        snap_rx,
                        config,
                        auto_login_sim,
                        initial_chart,
                        window,
                        cx,
                    )
                })
            },
        );
        cx.spawn(async move |cx| {
            if let Err(err) = open_task.await {
                tracing::error!(error = %err, "Failed to open main GPUI window");
                return;
            }
            cx.update(|cx| cx.activate(true));
        })
        .detach();
    });
}

/// Render a full-window GPU screenshot via GPUI's headless renderer (macOS Metal / Linux wgpu).
/// Must be called on the main thread. Enabled via `--features screenshot`.
#[cfg(feature = "screenshot")]
pub fn capture_screenshot(
    cmd_tx: Sender<EngineCommand>,
    snap_rx: Receiver<UiSnapshot>,
    config: AppConfig,
    auto_login_sim: bool,
    initial_chart: Option<ChartPeriod>,
    out_path: &str,
) {
    use std::sync::Arc;

    use gpui::HeadlessAppContext;

    let text_system = gpui_kit::platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(
        text_system,
        Arc::new(gpui_kit::assets::Assets),
        gpui_kit::platform::current_headless_renderer,
    );

    let initial_theme = config.theme_mode;
    let initial_locale = config.locale;
    cx.update(|cx| {
        gpui_kit::init(cx);
        i18n::set_locale(initial_locale);
        Theme::set_preference(initial_theme);
        KitTheme::change(Theme::kit_mode(initial_theme), None, cx);
    });

    let cmd_tx_win = cmd_tx.clone();
    let window = cx
        .open_window(size(px(1420.0), px(880.0)), move |window, cx| {
            let view = cx.new(|cx| {
                RapierDeskApp::new(
                    cmd_tx_win,
                    snap_rx,
                    config,
                    auto_login_sim,
                    initial_chart,
                    window,
                    cx,
                )
            });
            cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
        })
        .expect("failed to open headless GPUI window");

    // Pump several frames so async login -> settlement confirm -> instrument sync -> ticks complete.
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(80));
        cx.advance_clock(Duration::from_millis(30));
        cx.run_until_parked();
    }
    cx.update(|cx| cx.refresh_windows());
    cx.run_until_parked();

    let image = cx
        .capture_screenshot(window.into())
        .expect("GPUI headless renderer should capture frame");

    if let Some(parent) = std::path::Path::new(out_path).parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    image
        .save(out_path)
        .expect("failed to save rendered GPUI screenshot PNG");
    tracing::info!(
        path = %out_path,
        width = image.width(),
        height = image.height(),
        "Saved GPUI rendered screenshot"
    );
}
