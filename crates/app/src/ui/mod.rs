mod bottom_tabs;
mod depth_panel;
mod login;
mod order_ticket;
mod quote_board;
mod theme;
mod workspace;

use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use gpui::{
    App, Bounds, Context, FocusHandle, KeyDownEvent, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, size,
};
use rapier_core::{AppConfig, BrokerConfig, Direction, Exchange, Instrument};

use crate::engine::brokers::builtin_simulation_broker;
use crate::engine::types::{
    EngineCommand, LoginCommand, OffsetMode, OrderSubmitCommand, QuoteRow, SessionPhase,
    TicketPricingMode, UiSnapshot,
};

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

/// Which text input field on Login / Password modal currently receives keystrokes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveInputField {
    BrokersXmlPath,
    UserId,
    Password,
    AppId,
    AuthCode,
    NewPassword,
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
            Self::CancelByContract(c) => format!("Cancel all {c} orders"),
            Self::CancelAll => "Cancel ALL working orders".to_owned(),
            Self::ReversePosition(c, dir) => format!("Reverse {c} {:?} position", dir),
            Self::CloseAll => "Close ALL open positions".to_owned(),
        }
    }
}

/// Root GPUI view for Rapier Desk.
///
/// Strictly separated from the background engine thread:
/// - Never blocks, performs sync disk I/O, or acquires engine locks inside `Render::render` or event handlers.
/// - Drains coalesced `UiSnapshot`s on a fixed 16-33ms async timer loop (`cx.background_executor().timer`).
pub struct RapierDeskApp {
    cmd_tx: Sender<EngineCommand>,
    focus_handle: FocusHandle,

    pub config: AppConfig,
    pub snapshot: UiSnapshot,

    // Login & modal fields
    pub login_broker_idx: usize,
    pub brokers_xml_path: String,
    pub login_user_id: String,
    pub login_password: String,
    pub login_app_id: String,
    pub login_auth_code: String,
    pub simulate_pwd_change: bool,
    pub new_password_input: String,
    pub active_input: Option<ActiveInputField>,
    auto_confirm_settlement: bool,

    // Trading workspace state
    pub exchange_filter: ExchangeFilter,
    pub selected_instrument: String,
    pub active_bottom_tab: BottomTab,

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

        let brokers_xml_path = config
            .brokers_xml_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let ticket_volume = config.default_order_volume.max(1);
        let ticket_slippage_ticks = config.default_slippage_ticks;

        let mut app = Self {
            cmd_tx,
            focus_handle,
            config,
            snapshot: UiSnapshot::default(),
            login_broker_idx: 0,
            brokers_xml_path,
            login_user_id: "88001234".to_owned(),
            login_password: "sim-password".to_owned(),
            login_app_id: "rapier_desk_mvp".to_owned(),
            login_auth_code: "0000000000000000".to_owned(),
            simulate_pwd_change: false,
            new_password_input: String::new(),
            active_input: None,
            auto_confirm_settlement: auto_login_sim,
            exchange_filter: ExchangeFilter::All,
            selected_instrument: "rb2510".to_owned(),
            active_bottom_tab: BottomTab::PositionSummary,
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
            app.submit_login();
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

        self.snapshot = snap;
    }

    pub fn send_cmd(&self, cmd: EngineCommand) {
        let _ = self.cmd_tx.try_send(cmd);
    }

    /// Offload config persistence to the background engine thread (zero sync disk I/O on UI thread).
    pub fn persist_config_async(&self) {
        self.send_cmd(EngineCommand::SaveConfig(self.config.clone()));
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

    pub fn submit_login(&mut self) {
        let broker = self.selected_broker();
        self.config.last_broker_id = Some(broker.broker_id.clone());
        self.persist_config_async();

        self.send_cmd(EngineCommand::Login(LoginCommand {
            broker,
            user_id: self.login_user_id.clone(),
            password: self.login_password.clone(),
            app_id: self.login_app_id.clone(),
            auth_code: self.login_auth_code.clone(),
            simulate_password_change: self.simulate_pwd_change,
        }));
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

    fn handle_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();

        if let Some(field) = self.active_input {
            let target = match field {
                ActiveInputField::BrokersXmlPath => &mut self.brokers_xml_path,
                ActiveInputField::UserId => &mut self.login_user_id,
                ActiveInputField::Password => &mut self.login_password,
                ActiveInputField::AppId => &mut self.login_app_id,
                ActiveInputField::AuthCode => &mut self.login_auth_code,
                ActiveInputField::NewPassword => &mut self.new_password_input,
            };
            match key {
                "backspace" => {
                    target.pop();
                    cx.notify();
                    return;
                }
                "escape" => {
                    self.active_input = None;
                    cx.notify();
                    return;
                }
                "enter" => {
                    self.active_input = None;
                    if matches!(self.snapshot.phase, SessionPhase::Disconnected) {
                        self.submit_login();
                    }
                    cx.notify();
                    return;
                }
                _ => {
                    if let Some(ch) = &event.keystroke.key_char
                        && !ch.chars().any(|c| c.is_control())
                    {
                        target.push_str(ch);
                        cx.notify();
                        return;
                    }
                }
            }
        }

        if self.snapshot.phase.is_ready() {
            match key {
                "f1" => {
                    self.ticket_direction = Direction::Buy;
                    cx.notify();
                }
                "f2" => {
                    self.ticket_direction = Direction::Sell;
                    cx.notify();
                }
                "escape" => {
                    self.pending_confirm = None;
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
}

impl Render for RapierDeskApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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

/// Launch the native cross-platform GPUI desktop application.
pub fn run(
    cmd_tx: Sender<EngineCommand>,
    snap_rx: Receiver<UiSnapshot>,
    config: AppConfig,
    auto_login_sim: bool,
) {
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1420.0), px(880.0)), cx);
        let cmd_tx_win = cmd_tx.clone();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |window, cx| {
                let view = cx.new(|cx| {
                    RapierDeskApp::new(cmd_tx_win, snap_rx, config, auto_login_sim, cx)
                });
                let focus_handle = view.read(cx).focus_handle.clone();
                window.focus(&focus_handle, cx);
                view
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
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
    out_path: &str,
) {
    use std::sync::Arc;

    use gpui::HeadlessAppContext;

    let text_system = gpui_platform::current_platform(true).text_system();
    let mut cx = HeadlessAppContext::with_platform(
        text_system,
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );

    let cmd_tx_win = cmd_tx.clone();
    let window = cx
        .open_window(size(px(1420.0), px(880.0)), move |_, cx| {
            cx.new(|cx| RapierDeskApp::new(cmd_tx_win, snap_rx, config, auto_login_sim, cx))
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
