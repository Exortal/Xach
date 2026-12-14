#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![forbid(unsafe_code)]
use aba_engine::{Action, Change, Command, Event, Monitor, ResponseMode, Snapshot, Status, clean};
use chrono::{DateTime, Local};
use eframe::egui::{self, *};
use egui_phosphor::regular as icon;
use std::{
    process::ExitCode,
    time::{Duration, Instant},
};

mod brand;
mod diagnostics;
mod theme;
mod tray;
mod updates;
mod window;
use theme::{ThemeState, help, palette};

fn main() -> ExitCode {
    let arg = std::env::args_os().nth(1);
    let after_update = arg.as_deref() == Some(std::ffi::OsStr::new("--after-update"));
    if !after_update && let Some(arg) = arg {
        return if arg == "--self-test" && aba_engine::self_test().is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    let shortcut = if updates::installed_root().is_some() {
        match xach::Reopen::connect() {
            Ok(None) => return ExitCode::SUCCESS,
            Ok(event) => event,
            Err(_) => None,
        }
    } else {
        None
    };
    if !xach::set_app_identity() {
        eprintln!("Could not set the Xach taskbar identity.");
    }
    let Ok(icon) = brand::app_icon() else {
        eprintln!("Could not load the embedded Xach icon.");
        return ExitCode::FAILURE;
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([990., 700.])
            .with_min_inner_size([830., 575.])
            .with_icon(icon),
        ..Default::default()
    };
    match window::run(
        "Xach",
        options,
        Box::new(|cc| {
            configure(&cc.egui_ctx);
            let mut app = App::new(&cc.egui_ctx, cc);
            if let Some(shortcut) = shortcut {
                let wake = xach::dashboard_wake(cc);
                let ctx = cc.egui_ctx.clone();
                app.shortcut = Some(shortcut.listen(move || {
                    wake(false);
                    ctx.request_repaint();
                }));
            }
            app.tray = tray::Tray::new(cc).ok();
            app.return_to_tray = after_update && app.tray.is_some();
            Ok(Box::new(app))
        }),
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{}", clean(&e.to_string()));
            ExitCode::FAILURE
        }
    }
}
fn configure(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    ctx.set_fonts(fonts);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = vec2(9., 8.);
        s.spacing.button_padding = vec2(12., 7.);
        s.spacing.interact_size.y = 25.;
        s.spacing.tooltip_width = 310.;
        s.text_styles
            .insert(TextStyle::Monospace, FontId::monospace(13.));
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(15.));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(15.));
    });
}
fn text(label: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(label).size(size).color(color)
}
fn title(ui: &mut Ui, s: &str) {
    let p = palette(ui);
    ui.label(text(s, 21., p.ink).strong());
}
fn body(ui: &mut Ui, s: &str) {
    let p = palette(ui);
    ui.label(text(s, 14.5, p.sub));
}
fn decoy_row(
    ui: &mut Ui,
    key: impl std::hash::Hash,
    name: RichText,
    badge: (&str, Color32, Color32),
    details: impl FnOnce(&mut Ui),
) {
    let id = ui.make_persistent_id(("decoy", key));
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, false);
    let (status, color, fill) = badge;
    ui.separator();
    ui.horizontal(|ui| {
        let arrow = if state.is_open() {
            icon::CARET_DOWN
        } else {
            icon::CARET_RIGHT
        };
        if ui
            .add(Button::new((RichText::new(arrow), name)).frame(false))
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            state.toggle(ui);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            Frame::new()
                .fill(fill)
                .corner_radius(9)
                .inner_margin(Margin::symmetric(9, 4))
                .show(ui, |ui| {
                    ui.label(text(status, 13., color).strong());
                });
        });
    });
    state.show_body_unindented(ui, details);
}
fn button(ui: &mut Ui, s: &str, primary: bool) -> bool {
    let p = palette(ui);
    let (fg, bg, border) = if primary {
        (p.on_accent, p.accent, p.accent)
    } else {
        (p.ink, p.surface, p.line)
    };
    ui.add(
        Button::new(text(s, 15., fg))
            .fill(bg)
            .stroke(Stroke::new(1_f32, border))
            .corner_radius(7)
            .min_size(vec2(0., 35.)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .clicked()
}
fn link(ui: &mut Ui, s: &str) -> bool {
    let p = palette(ui);
    ui.add(Button::new(text(s, 14.5, p.accent).strong()).frame(false))
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
}
fn date(e: &Event) -> String {
    local_time(e.time)
}
fn freeze_status(view: &Snapshot, now: Instant) -> String {
    let Some(deadline) = view.quarantine_at.or(view.release_at) else {
        return "App paused".into();
    };
    let remaining = deadline.saturating_duration_since(now).as_secs_f64().ceil() as u64;
    let time = format!("{}:{:02}", remaining / 60, remaining % 60);
    match (view.quarantine_at.is_some(), remaining) {
        (true, 0) => "Checking app for quarantine…".into(),
        (true, _) => format!("Automatic quarantine in {time}"),
        (false, 0) => "Releasing freeze…".into(),
        (false, _) => format!("Freeze ends in {time}"),
    }
}
fn local_time(time: i64) -> String {
    DateTime::from_timestamp_millis(time)
        .map(|v| {
            v.with_timezone(&Local)
                .format("%d %b %Y   %H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}

fn matches_search(event: &Event, query: &str) -> bool {
    let contains = |value: &str| value.to_lowercase().contains(query);
    query.is_empty()
        || contains(&event.detail)
        || event.file.as_deref().is_some_and(contains)
        || event
            .reader
            .as_ref()
            .is_some_and(|r| contains(&r.path) || format!("pid {}", r.pid).contains(query))
}

const HISTORY_BATCH: usize = 32;

#[derive(Default)]
struct HistoryView {
    pending_only: bool,
    search: String,
    focus: bool,
    extra_rows: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Hash, Debug)]
enum Page {
    #[default]
    Overview,
    Decoys,
    History,
    Settings,
}
const PAGES: [(Page, &str, &str); 4] = [
    (Page::Overview, icon::HOUSE, "Overview"),
    (Page::Decoys, icon::FILES, "Decoys"),
    (Page::History, icon::CLOCK_COUNTER_CLOCKWISE, "History"),
    (Page::Settings, icon::FADERS, "Settings"),
];

fn setup_change(change: &Change) -> bool {
    matches!(
        change,
        Change::Folder(..)
            | Change::FullDecoy(..)
            | Change::Detached(_)
            | Change::Created(_)
            | Change::Retired(_)
    )
}

#[derive(Default)]
struct App {
    updates: Option<updates::Updates>,
    shortcut: Option<std::sync::mpsc::Receiver<()>>,
    return_to_tray: bool,
    theme: ThemeState,
    worker: Option<Monitor>,
    data: Snapshot,
    page: Page,
    inspect: Option<u64>,
    copied: Option<(u64, f64)>,
    confirm: Option<(u64, Action)>,
    alerts_only: bool,
    history_view: HistoryView,
    message: Option<String>,
    testing: bool,
    show_report: bool,
    preview: bool,
    restart_requested: bool,
    tray: Option<tray::Tray>,
    tray_ready: bool,
    hidden: bool,
    confirm_exit: bool,
    exiting: bool,
    icon_scale: Option<f32>,
    #[cfg(test)]
    sent: Vec<Command>,
}
impl App {
    fn new(ctx: &Context, frame: &impl raw_window_handle::HasWindowHandle) -> Self {
        let mut app = Self {
            theme: ThemeState::load(),
            updates: updates::Updates::installed(ctx, frame),
            ..Self::default()
        };
        let ctx = ctx.clone();
        let native_wake = xach::dashboard_wake(frame);
        match Monitor::start_with_wake(move || {
            native_wake(false);
            ctx.request_repaint();
        }) {
            Ok(w) => app.worker = Some(w),
            Err(e) => app.data.error = Some(clean(&format!("{e:#}"))),
        }
        app
    }
    fn open_dashboard(&mut self, ctx: &Context) {
        self.hidden = false;
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }
    fn tray_action(&mut self, ctx: &Context, action: tray::Action) {
        match action {
            tray::Action::Open => {
                self.return_to_tray = false;
                if let Some(updates) = &mut self.updates {
                    updates.reopen();
                }
                self.open_dashboard(ctx);
            }
            tray::Action::Toggle => {
                if self.data.error.is_none()
                    && !self.data.slots.is_empty()
                    && !self.send(Command::Monitor(!self.data.enabled))
                {
                    self.open_dashboard(ctx);
                }
            }
            tray::Action::Exit => {
                self.exiting = true;
                ctx.request_repaint();
            }
        }
    }
    fn hide_dashboard(&mut self, ctx: &Context) {
        self.confirm_exit = false;
        self.hidden = true;
        if let Some(updates) = &mut self.updates {
            updates.hide();
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
    }
    fn handle_close(&mut self, ctx: &Context) {
        if !self.exiting && self.tray_ready && self.data.error.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.hide_dashboard(ctx);
        }
    }
    fn update_tray(&mut self, ctx: &Context) {
        let closing = ctx.input(|i| i.viewport().close_requested());
        self.tray_ready = self
            .tray
            .as_mut()
            .is_some_and(|tray| tray.sync(&self.data, closing));
        if !self.tray_ready && self.hidden {
            self.open_dashboard(ctx);
        }
        if self
            .shortcut
            .as_ref()
            .is_some_and(|rx| rx.try_recv().is_ok())
        {
            self.tray_action(ctx, tray::Action::Open);
        }
        while let Some(action) = self.tray.as_ref().and_then(tray::Tray::next) {
            self.tray_action(ctx, action);
            if self.exiting {
                return;
            }
        }
        if closing {
            self.handle_close(ctx);
        }
    }
    fn send(&mut self, cmd: Command) -> bool {
        if let Some(worker) = &self.worker {
            if let Err(e) = worker.send(cmd) {
                self.message = Some(clean(&e.to_string()));
                return false;
            }
        } else {
            #[cfg(test)]
            self.sent.push(cmd);
            #[cfg(not(test))]
            return false;
        }
        if matches!(cmd, Command::Test) {
            self.testing = true;
            self.show_report = false;
        }
        true
    }
    fn receive(&mut self, ctx: &Context) {
        if self.data.error.is_some() {
            return;
        }
        if let Some(view) = self.worker.as_ref().and_then(Monitor::poll) {
            self.apply_snapshot(ctx, view);
        }
    }
    fn apply_snapshot(&mut self, ctx: &Context, view: Snapshot) {
        let last = self
            .data
            .events
            .front()
            .map_or(view.start_sequence, |e| e.seq);
        if view
            .last_report
            .as_ref()
            .is_some_and(|(seq, _)| *seq > last)
        {
            self.testing = false;
            self.show_report = true;
        }
        for e in view.events.iter().rev().filter(|e| e.seq > last) {
            if e.report.is_none()
                && matches!(
                    e.change,
                    Change::Issue | Change::Action | Change::Resolved(_)
                )
            {
                self.message = Some(e.detail.clone());
            }
            if matches!(e.change, Change::Alert) {
                self.preview = false;
                if self.hidden {
                    self.open_dashboard(ctx);
                }
                ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                    egui::UserAttentionType::Informational,
                ));
            }
        }
        if self.data.frozen != view.frozen
            && self
                .confirm
                .is_some_and(|(id, _)| Some(id) == self.data.frozen)
        {
            self.confirm = None;
        }
        // Only interrupt for a new, still-paused incident. A refresh must
        // never reopen a dismissed window or replace a confirmation.
        if let Some(id) = view.frozen
            && id > last
            && self.confirm.is_none()
            && view.pending().any(|event| event.seq == id)
        {
            self.inspect = Some(id);
        }
        if view.error.is_some() {
            if self.hidden {
                self.open_dashboard(ctx);
            }
            self.inspect = None;
            self.confirm = None;
            self.testing = false;
            self.preview = false;
        }
        self.data = view;
    }
    fn nav(&mut self, ctx: &Context) {
        let p = theme::context_palette(ctx);
        SidePanel::left("navigation")
            .resizable(false)
            .exact_width(192.)
            .frame(
                Frame::new()
                    .fill(p.paper)
                    .inner_margin(Margin::symmetric(14, 24)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(brand::wordmark);
                ui.add_space(25.);
                for (page, symbol, name) in PAGES {
                    let active = self.page == page;
                    let label = format!(" {symbol}   {name}");
                    let response = ui.add_sized(
                        [ui.available_width(), 41.],
                        Button::new(text(label, 16., if active { p.accent } else { p.sub }))
                            .right_text("")
                            .fill(if active { p.tint } else { p.paper })
                            .stroke(Stroke::NONE)
                            .corner_radius(8),
                    );
                    if active {
                        let rect = response.rect;
                        ui.painter().rect_filled(
                            Rect::from_center_size(
                                pos2(rect.left() + 2., rect.center().y),
                                vec2(3., 20.),
                            ),
                            2.,
                            p.accent,
                        );
                    }
                    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.page = page;
                        self.inspect = None;
                        self.confirm = None;
                    }
                }
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.label(text(
                        format!("Xach  {}", env!("CARGO_PKG_VERSION")),
                        13.,
                        p.sub,
                    ));
                    if !self.tray_ready || self.data.error.is_some() {
                        let note = if self.tray_ready {
                            "Monitoring stopped"
                        } else {
                            "Tray unavailable"
                        };
                        ui.label(text(note, 14., p.ink))
                            .on_hover_text(self.tray_help());
                    } else if ui
                        .add_sized(
                            [ui.available_width(), 34.],
                            Button::new(text("Close to tray", 14.5, p.accent).strong())
                                .fill(p.tint)
                                .corner_radius(7),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(self.tray_help())
                        .clicked()
                    {
                        // Explorer may have restarted since the last tray status change.
                        if let Some(tray) = &mut self.tray {
                            self.tray_ready = tray.sync(&self.data, true);
                        }
                        if self.tray_ready {
                            self.hide_dashboard(ctx);
                        }
                    }
                    if link(ui, "Exit Xach") {
                        self.confirm_exit = true;
                    }
                });
            });
    }
    fn content(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        if self.page == Page::Settings && (self.data.error.is_some() || self.data.slots.is_empty())
        {
            title(ui, "Settings");
            self.theme.controls(ui);
            body(
                ui,
                "Monitoring settings are unavailable until monitoring starts.",
            );
            return;
        }
        if let Some(e) = &self.data.error {
            title(ui, "Monitoring stopped");
            body(ui, e);
            if button(ui, "Try again", true) {
                self.restart_requested = true;
            }
            return;
        }
        if self.data.slots.is_empty() {
            ui.spinner();
            body(ui, "Checking private storage and file permissions…");
            return;
        }
        let mut pending = self.data.pending();
        let first = pending.next().map(|e| e.seq);
        let count = usize::from(first.is_some()) + pending.count() + self.data.older_pending;
        ui.horizontal(|ui| {
            ui.label(text(format!("{:?}", self.page), 29., p.ink).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if count == 0 {
                    ui.label(text(
                        format!("{}  No pending alerts", icon::BELL),
                        14.,
                        p.sub,
                    ));
                } else if button(
                    ui,
                    &format!("{}   Review alerts  ({count})", icon::BELL),
                    false,
                ) {
                    self.inspect = self.data.frozen.or(first);
                    self.confirm = None;
                }
            });
        });
        ui.add_space(12.);
        if let Some(id) = self.data.frozen {
            ui.horizontal_wrapped(|ui| {
                ui.label(text(
                    format!(
                        "Event #{id}   ·   {}",
                        freeze_status(&self.data, Instant::now())
                    ),
                    15.,
                    p.amber,
                ));
                if button(ui, "Resume now", true) {
                    self.send(Command::Resume(id));
                }
                if link(ui, "Review") {
                    self.inspect = Some(id);
                    self.confirm = None;
                }
            });
        }
        if let Some(msg) = self.message.clone() {
            Frame::new()
                .fill(p.paper)
                .corner_radius(7)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        body(ui, &msg);
                        if link(ui, "Dismiss") {
                            self.message = None;
                        }
                    });
                });
        }
        match self.page {
            Page::Overview => self.overview(ui),
            Page::Decoys => self.decoys(ui),
            Page::History => {
                self.history_filters(ui);
                if self.data.older_pending > 0 {
                    body(
                        ui,
                        &format!(
                            "{} older alerts in the queue. Review visible alerts to bring more into view.",
                            self.data.older_pending
                        ),
                    );
                }
                ui.separator();
                self.history(
                    ui,
                    HISTORY_BATCH + self.history_view.extra_rows,
                    self.alerts_only,
                )
            }
            Page::Settings => self.settings(ui),
        }
    }
    fn history_filters(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let view = &mut self.history_view;
        ui.horizontal(|ui| {
            ui.label(text(icon::MAGNIFYING_GLASS, 19., p.sub));
            let field = ui.add(
                TextEdit::singleline(&mut view.search)
                    .id_salt("history_search")
                    .hint_text("Search events, files or PID   Ctrl+F")
                    .char_limit(256)
                    .margin(Margin::symmetric(9, 7))
                    .desired_width((ui.available_width() - 245.).max(160.)),
            );
            if std::mem::take(&mut view.focus) {
                field.request_focus();
                field.scroll_to_me(Some(Align::Center));
            }
            if field.changed() {
                view.extra_rows = 0;
            }
            if !view.search.is_empty() && link(ui, "Clear") {
                view.search.clear();
                view.extra_rows = 0;
                field.request_focus();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .checkbox(&mut self.alerts_only, "Access alerts only")
                    .changed()
                {
                    view.pending_only = false;
                    view.extra_rows = 0;
                }
            });
        });
        if self.alerts_only
            && ui
                .checkbox(&mut view.pending_only, "Still awaiting review")
                .changed()
        {
            view.extra_rows = 0;
        }
    }
    fn overview(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let health = self.data.health();
        let (armed, total) = (health.armed, health.eligible);
        let paused = !self.data.enabled;
        let (headline, glyph, fg, bg) = if paused {
            ("Monitoring paused", icon::SHIELD_SLASH, p.sub, p.paper)
        } else if health.limited() {
            ("Coverage limited", icon::SHIELD_WARNING, p.amber, p.warm)
        } else {
            ("Monitoring active", icon::SHIELD_CHECK, p.accent, p.tint)
        };
        Frame::new()
            .fill(bg)
            .corner_radius(12)
            .inner_margin(20)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(text(glyph, 48., fg));
                    ui.add_space(4.);
                    ui.vertical(|ui| {
                        ui.label(text(headline, 23., fg).strong());
                        body(
                            ui,
                            &format!(
                                "{armed} of {total} decoys armed   ·   {}",
                                match self.data.response_mode {
                                    ResponseMode::TimedQuarantine => "Freeze & ask · quarantine after 2 minutes",
                                    ResponseMode::Prompt => "Auto-freeze & ask before removal",
                                    ResponseMode::AutoQuarantine => "Auto-freeze & auto-quarantine",
                                    ResponseMode::Manual => "Auto-freeze & ask what to do",
                                }
                            ),
                        );
                    });
                });
                ui.add_space(6.);
                body(ui, if paused {
                    "Xach has stopped watching its decoys. Resume monitoring to get alerts when an app opens one."
                } else {
                    "Xach watches fake password and browser sign-in files. If an app opens one, Xach alerts you and tries to pause the app when safe."
                });
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    if button(
                        ui,
                        if paused {
                            "Resume monitoring"
                        } else {
                            "Pause monitoring"
                        },
                        paused,
                    ) {
                        self.send(Command::Monitor(paused));
                    }
                    if link(ui, &format!("View decoys  {}", icon::ARROW_RIGHT)) {
                        self.page = Page::Decoys;
                    }
                });
            });
        ui.add_space(6.);
        self.diagnostics(ui);
        if health.history_percent >= 80 {
            ui.label(text(format!("History is {}% full. Archive it before monitoring stops at 64 MiB. See the recovery steps in README.", health.history_percent), 14., p.amber));
        }
        if matches!(self.data.last_test, Some((_, false))) && self.data.last_report.is_none() {
            ui.label(text(
                "Last self-test failed. Run it again and check History for details.",
                14.,
                p.amber,
            ));
        }
        ui.collapsing(text("Protection health", 15., p.ink).strong(), |ui| {
            let test = self.data.last_test.map_or_else(
                || "No test recorded".to_owned(),
                |(time, passed)| {
                    format!(
                        "{}   ·   {}",
                        if passed { "Passed" } else { "Failed" },
                        local_time(time)
                    )
                },
            );
            body(ui, &format!("Last self-test   ·   {test}"));
            body(
                ui,
                &format!(
                    "Local history   ·   {}% of 64 MiB used",
                    health.history_percent
                ),
            );
            if health.unknown_browsers > 0 {
                body(
                    ui,
                    &format!(
                        "Couldn't verify installation for {} browsers. See Decoys for details.",
                        health.unknown_browsers
                    ),
                );
            }
            if paused {
                body(ui, "Resume monitoring to check coverage.");
            } else {
                if health.limited() {
                    body(
                        ui,
                        "Check unavailable files in Decoys. Xach retries them automatically.",
                    );
                }
                if link(ui, "Recheck protection") {
                    self.send(Command::Retry);
                }
            }
        });
        ui.add_space(10.);
        ui.horizontal(|ui| {
            title(ui, "Recent activity");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if link(ui, &format!("View history  {}", icon::ARROW_RIGHT)) {
                    self.page = Page::History;
                    self.history_view = HistoryView::default();
                    self.alerts_only = false;
                }
            });
        });
        ui.separator();
        self.history(ui, 5, false);
    }
    fn history(&mut self, ui: &mut Ui, limit: usize, alerts: bool) {
        let p = palette(ui);
        let mut shown = 0;
        let overview = self.page == Page::Overview;
        let query = if overview {
            String::new()
        } else {
            self.history_view.search.trim().to_lowercase()
        };
        let pending = (alerts && self.history_view.pending_only).then(|| {
            self.data
                .pending()
                .map(|e| e.seq)
                .collect::<std::collections::HashSet<_>>()
        });
        let mut events = self
            .data
            .events
            .iter()
            .filter(|e| !alerts || matches!(e.change, Change::Alert))
            .filter(|e| pending.as_ref().is_none_or(|ids| ids.contains(&e.seq)))
            .filter(|e| matches_search(e, &query))
            .peekable();
        let mut day = None;
        while shown < limit {
            let Some(e) = events.next() else { break };
            shown += 1;
            let local = DateTime::from_timestamp_millis(e.time).map(|v| v.with_timezone(&Local));
            if !overview
                && let Some(time) = local
                && day != Some(time.date_naive())
            {
                day = Some(time.date_naive());
                ui.add_space(4.);
                ui.label(text(time.format("%A, %d %B %Y").to_string(), 14., p.sub).strong());
            }
            let timestamp = local
                .map(|time| {
                    time.format(if overview {
                        "%d %b   %H:%M"
                    } else {
                        "%H:%M:%S"
                    })
                    .to_string()
                })
                .unwrap_or_default();
            let grouped = overview && setup_change(&e.change);
            let summary;
            let detail = if grouped {
                let mut count = 1;
                while events.next_if(|next| setup_change(&next.change)).is_some() {
                    count += 1;
                }
                summary = if count == 1 {
                    "Decoy protection updated".to_owned()
                } else {
                    format!("Decoy protection updated · {count} changes")
                };
                &summary
            } else {
                &e.detail
            };
            let (glyph, color) = match e.change {
                Change::Issue | Change::Alert => (icon::WARNING_CIRCLE, p.amber),
                Change::Test => (icon::FLASK, p.accent),
                Change::Created(_) | Change::Retired(_) => (icon::FILES, p.sub),
                _ => (icon::CHECK_CIRCLE, p.accent),
            };
            let selected = ui
                .horizontal(|ui| {
                    ui.label(text(glyph, 21., color));
                    let w = (ui.available_width() - if overview { 158. } else { 120. }).max(100.);
                    let clicked = ui
                        .add_sized(
                            [w, 28.],
                            Button::new(text(detail, 15., p.ink))
                                .right_text("")
                                .truncate()
                                .frame(false),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(if grouped {
                            "View individual changes in History"
                        } else {
                            detail
                        })
                        .clicked();
                    let arrow = ui
                        .with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let open = link(ui, icon::CARET_RIGHT);
                            ui.label(text(timestamp, 13.5, p.sub))
                                .on_hover_text("Local time");
                            open
                        })
                        .inner;
                    clicked || arrow
                })
                .inner;
            if selected {
                self.confirm = None;
                if grouped {
                    self.page = Page::History;
                    self.history_view = HistoryView::default();
                    self.alerts_only = false;
                } else {
                    self.inspect = Some(e.seq);
                }
            }
            if !overview
                && (e.reader.is_some()
                    || matches!(e.change, Change::Alert | Change::Resolved(_))
                    || e.file.is_some() && matches!(e.change, Change::Action | Change::Issue))
            {
                ui.indent(e.seq, |ui| {
                    if let Some(reader) = &e.reader {
                        ui.horizontal_wrapped(|ui| {
                            let name = reader.path.rsplit('\\').next().unwrap_or(&reader.path);
                            ui.label(text(name, 15., p.ink).strong());
                            body(ui, &format!("PID {}", reader.pid));
                            help(ui, "Windows saw this process holding the decoy. Another program may have triggered the alert.");
                        });
                    } else {
                        body(ui, "No single file holder identified");
                    }
                    if let Some(file) = &e.file {
                        body(ui, &format!("Decoy  ·  {file}"));
                    }
                });
            }
            if !overview && events.peek().is_some() {
                ui.separator();
            }
        }
        if shown == 0 {
            body(
                ui,
                if alerts || !query.is_empty() {
                    "No matching events. Try another search or filter."
                } else {
                    "No activity yet. Monitoring updates will appear here."
                },
            );
        } else if !overview && events.peek().is_some() && link(ui, "Show older events") {
            self.history_view.extra_rows += HISTORY_BATCH;
        }
    }
    fn decoys(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let armed = self
            .data
            .slots
            .iter()
            .filter(|s| s.status == Status::Armed)
            .count();
        body(
            ui,
            &format!("{armed} armed · Select a name to see the files and their location."),
        );
        ui.add_space(8.);
        if !self.data.browsers.is_empty() {
            ui.horizontal(|ui| {
                title(ui, "Browser protection");
                help(ui, aba_engine::Kind::BROWSER_EXPLANATION);
            });
            let mut browsers = self.data.browsers.clone();
            browsers.sort_by_key(|s| (!s.is_default, s.installed != Some(true)));
            if !browsers.iter().any(|s| s.is_default) {
                body(
                    ui,
                    "Windows default browser could not be matched to a supported browser.",
                );
            }
            for entry in browsers {
                let files: Vec<_> = self
                    .data
                    .slots
                    .iter()
                    .filter(|s| s.kind.browser() == Some(entry.browser))
                    .collect();
                let count = files.iter().filter(|s| s.status == Status::Armed).count();
                let category = match (entry.is_default, entry.installed) {
                    (true, Some(true)) => "Default Browser • Installed",
                    (true, Some(false)) => "Default Browser • Not Installed",
                    (true, None) => "Default Browser • Unverified",
                    (_, Some(true)) => "Installed",
                    (_, Some(false)) => "Not Installed",
                    (_, None) => "Installation Unverified",
                };
                let armed = count == 3 && entry.installed.is_some();
                let state = if !self.data.enabled {
                    "Paused"
                } else if !armed {
                    "Unavailable"
                } else if entry.installed == Some(true) {
                    "Decoy Profile Armed"
                } else {
                    "Full Decoy Armed"
                };
                let (color, fill) = if !self.data.enabled {
                    (p.sub, p.paper)
                } else if armed {
                    (p.accent, p.tint)
                } else {
                    (p.amber, p.warm)
                };
                decoy_row(
                    ui,
                    ("browser", entry.browser),
                    text(
                        entry.browser.name(),
                        16.,
                        if entry.is_default { p.accent } else { p.ink },
                    )
                    .strong(),
                    (&format!("{category} • {state}"), color, fill),
                    |ui| {
                        if let Some(folder) = files.iter().find_map(|s| s.folder.as_deref()) {
                            ui.add(Label::new(text(folder, 13., p.sub).monospace()).wrap());
                        }
                        let detail = files
                            .iter()
                            .filter_map(|s| {
                                s.file.as_ref().map(|name| {
                                    if !armed && self.data.enabled && s.status == Status::Armed {
                                        format!("{name} (armed)")
                                    } else {
                                        name.clone()
                                    }
                                })
                            })
                            .collect::<Vec<_>>()
                            .join("  ·  ");
                        if !detail.is_empty() {
                            body(ui, &detail);
                        }
                        if let Some(err) = files.iter().find_map(|s| match &s.status {
                            Status::Retry(msg) => Some(msg),
                            _ => None,
                        }) {
                            body(ui, err);
                        }
                    },
                );
            }
        }
        let mut previous = None;
        for s in self
            .data
            .slots
            .iter()
            .filter(|s| s.kind.browser().is_none())
        {
            let location = s.kind.location_label();
            if previous != Some(location) {
                ui.add_space(12.);
                title(ui, location);
                previous = Some(location);
            }
            let (status, color, fill) = match s.status {
                Status::Armed => ("Armed", p.accent, p.tint),
                Status::Registered => ("App registered", p.sub, p.paper),
                Status::Paused => ("Paused", p.sub, p.paper),
                Status::Retry(_) => ("Unavailable", p.amber, p.warm),
            };
            decoy_row(
                ui,
                ("file", s.kind),
                text(s.kind.label(), 16., p.ink).strong(),
                (status, color, fill),
                |ui| {
                    body(ui, s.kind.explanation());
                    if let Some(file) = &s.file {
                        let path = s
                            .folder
                            .as_ref()
                            .map_or_else(|| file.clone(), |folder| format!(r"{folder}\{file}"));
                        ui.add(Label::new(text(path, 13., p.sub).monospace()).wrap());
                    }
                    if let Status::Retry(why) = &s.status {
                        body(ui, why);
                    }
                },
            );
        }
        ui.separator();
        if button(ui, "Recheck applications and files", false) {
            self.send(Command::Retry);
        }
        body(
            ui,
            "Every 30 seconds Xach checks the default browser, app registrations and signed programs. If verification fails, Xach pauses that browser’s decoys.",
        );
    }
    fn tray_help(&self) -> &'static str {
        if !self.tray_ready {
            "The Windows tray is unavailable. Minimize Xach to keep it running. Closing the window exits Xach."
        } else if self.data.error.is_some() {
            "Monitoring stopped. Closing this window exits Xach."
        } else {
            "Closing the window keeps Xach running. Click the mint X near the clock or under the taskbar arrow to reopen it. Right-click and choose Exit Xach to stop monitoring and release temporary freezes."
        }
    }
    fn settings(&mut self, ui: &mut Ui) {
        self.theme.controls(ui);
        let safe = self.ready_to_update();
        if let Some(updates) = &mut self.updates {
            ui.separator();
            updates.controls(ui, safe);
        }
        ui.separator();
        title(ui, "When an app opens a decoy");
        let mode = self.data.response_mode;
        let mut selection = mode;
        for (choice, label, summary, hint) in [
            (
                ResponseMode::TimedQuarantine,
                "Freeze & ask, then quarantine after 2 minutes",
                "No reply? Xach tries to quarantine the verified app. Legitimate apps can trigger this.",
                "The countdown continues if you close the alert. Choose Resume now to cancel. Xach rechecks the frozen app and saves an encrypted copy before removing its file. There is no in-app restore.",
            ),
            (
                ResponseMode::Prompt,
                "Auto-freeze & prompt to delete",
                "Pause for up to 30 seconds. Always ask before removing the file.",
                "Xach pauses the app and asks whether to quarantine or permanently delete its file. Nothing is removed without your confirmation.",
            ),
            (
                ResponseMode::AutoQuarantine,
                "Auto-freeze & auto-quarantine",
                "Quarantine immediately without asking. Keep an encrypted copy.",
                "After a successful freeze, Xach rechecks the app and its file, stops the app, then saves an encrypted copy before removing the original. Even a harmless app could trigger this. See History for the result.",
            ),
            (
                ResponseMode::Manual,
                "Freeze & ask what to do (Manual decision)",
                "Pause for up to 30 seconds and show all available actions.",
                "Xach pauses the app and shows all available actions. Stopping the app leaves its file in place. Quarantine keeps an encrypted copy. Deletion is permanent.",
            ),
        ] {
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(&mut selection, choice, label);
                help(ui, hint);
            });
            body(ui, summary);
            ui.add_space(4.);
        }
        body(
            ui,
            "Xach can pause one eligible background app at a time on Windows 11. Manual freezes and freezes without a verified file last up to 30 seconds.",
        );
        if selection != mode {
            self.send(Command::SetResponseMode(selection));
        }
        ui.add_space(14.);
        ui.separator();
        ui.horizontal(|ui| {
            title(ui, "Session trust");
            help(
                ui,
                "Trust covers one running program and one decoy until you exit Xach. Other decoys can still trigger alerts.",
            );
        });
        body(
            ui,
            &format!(
                "Trust rules for individual decoys until exit · {}. Activity stays in History.",
                self.data.trusted
            ),
        );
        if self.data.trusted > 0 && button(ui, "Clear session trust", false) {
            self.send(Command::ClearTrust);
        }
        ui.add_space(14.);
        ui.separator();
        title(ui, "Scope and privacy");
        body(ui, self.tray_help());
        body(
            ui,
            "Only the listed decoys are watched. Short reads can leave no process details. A file access signal alone cannot establish intent.",
        );
        body(
            ui,
            "Appearance is saved in your Windows profile. Monitoring settings and activity stay in a local, integrity-checked journal. No command lines, passwords or browser data are collected.",
        );
    }
    fn respond(&mut self, id: u64, action: Action) {
        if self.send(Command::Respond(id, action)) {
            self.inspect = None;
        }
        self.confirm = None;
    }

    fn actions(&mut self, ui: &mut Ui, event: &Event) {
        let p = palette(ui);
        let id = event.seq;
        let current = self.data.can_review_holder(event);
        ui.separator();
        let controls = current && event.reader.as_ref().is_some_and(|r| r.control_candidate());
        let verified = self.data.verified_images.contains(&id);
        let frozen = self.data.frozen == Some(id);
        let timed = frozen && self.data.quarantine_at.is_some();
        let prompt = frozen
            && (timed || self.data.response_mode == ResponseMode::Prompt)
            && controls
            && verified;
        if frozen {
            let question = if prompt {
                "App paused. Quarantine or delete its file?"
            } else {
                "App paused. What would you like to do?"
            };
            ui.label(text(question, 17., p.ink).strong());
            ui.horizontal_wrapped(|ui| {
                ui.label(text(freeze_status(&self.data, Instant::now()), 16., p.amber).strong());
                if button(ui, "Resume now", false) {
                    self.send(Command::Resume(id));
                    self.confirm = None;
                }
            });
            if timed {
                body(
                    ui,
                    "Closing this alert keeps the timer running. Resume now cancels quarantine.",
                );
            }
        }
        if controls
            && let Some((target, action)) = self.confirm
            && target == id
            && (verified || action == Action::Terminate)
        {
            let (warning, label) = match action {
                Action::Terminate => (
                    "Terminate this process? Unsaved work may be lost.",
                    "Confirm termination",
                ),
                Action::Quarantine => (
                    "Terminate this process and remove its executable? Xach saves an encrypted copy in private storage first. Unsaved work may be lost.",
                    "Confirm quarantine",
                ),
                Action::Delete => (
                    "Terminate this process and permanently delete its executable? Unsaved work may be lost. This cannot be undone.",
                    "Confirm deletion",
                ),
                _ => return,
            };
            ui.label(text(warning, 15., p.amber).strong());
            if let Some(reader) = &event.reader {
                ui.add(Label::new(RichText::new(&reader.path).monospace()).wrap());
            }
            ui.horizontal_wrapped(|ui| {
                if button(ui, if timed { "Back" } else { "Cancel" }, true) {
                    self.confirm = None;
                }
                if button(ui, label, false) {
                    self.respond(id, action);
                }
            });
            return;
        }
        self.confirm = None;
        if prompt {
            body(
                ui,
                "Quarantine keeps an encrypted copy. Deleting the file is permanent.",
            );
            self.file_actions(ui, id, true);
        }
        ui.horizontal_wrapped(|ui| {
            if button(ui, "Allow once", !prompt) {
                self.respond(id, Action::AllowOnce);
            }
            if current {
                if button(ui, "Trust this session", false) {
                    self.respond(id, Action::Trust);
                }
                help(ui, "Skip alerts only for this running program on this decoy until you exit Xach. Other decoys stay protected.");
            }
        });
        if frozen {
            body(
                ui,
                "Allow or trust to release the freeze and close this alert.",
            );
        } else {
            body(ui, "Allow once marks this alert reviewed.");
        }
        if !current {
            if event.reader.is_some() {
                body(
                    ui,
                    "This observation has expired. Process controls are unavailable.",
                );
            }
            return;
        }
        body(ui, "Trust applies only to the same running process.");
        ui.separator();
        if !controls {
            body(ui, "This application is excluded from process controls.");
            return;
        }
        body(
            ui,
            "Windows will recheck the process and file before acting.",
        );
        ui.horizontal_wrapped(|ui| {
            if !frozen && button(ui, "Freeze for 30 s", false) {
                self.respond(id, Action::Freeze);
            }
            if button(ui, "Terminate…", false) {
                self.confirm = Some((id, Action::Terminate));
            }
            help(
                ui,
                "Freeze pauses the program on Windows 11. Terminate closes it without saving.",
            );
        });
        if !verified {
            body(
                ui,
                "File actions require a verified executable of up to 32 MiB.",
            );
        } else if !prompt {
            self.file_actions(ui, id, false);
        }
    }
    fn file_actions(&mut self, ui: &mut Ui, id: u64, primary: bool) {
        ui.horizontal_wrapped(|ui| {
            for (label, action) in [("Quarantine…", Action::Quarantine), ("Delete file…", Action::Delete)] {
                if button(ui, label, primary && action == Action::Quarantine) {
                    self.confirm = Some((id, action));
                }
            }
            help(ui, "Both actions stop the process and remove the verified executable. Quarantine keeps an encrypted local copy. Delete is permanent.");
        });
    }

    fn detail(&mut self, ctx: &Context, id: u64) {
        let p = theme::context_palette(ctx);
        let Some(e) = self.data.events.iter().find(|e| e.seq == id).cloned() else {
            self.inspect = None;
            self.confirm = None;
            return;
        };
        let pending = self.data.pending().any(|e| e.seq == id);
        let mut open = true;
        egui::Window::new(format!("Event #{id}"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_size([495., (ctx.content_rect().height() - 90.).clamp(180., 620.)])
            .max_width(530.)
            .max_height((ctx.content_rect().height() - 90.).max(180.))
            .vscroll(true)
            .show(ctx, |ui| {
                ui.set_max_width(495.);
                ui.horizontal(|ui| {
                    body(ui, &date(&e));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let now = ctx.input(|i| i.time);
                        if let Some(incident) = self.data.incident(id)
                            && link(ui, "Copy summary")
                        {
                            ctx.copy_text(incident.summary());
                            self.message = Some("Summary copied without names, paths or process IDs.".into());
                        }
                        let copied = self.copied.is_some_and(|(seq, until)| seq == id && now < until);
                        if link(ui, if copied { "Copied" } else { "Copy details" }) {
                            let mut details = format!("Xach · Event #{} · {}\n{}", e.seq, date(&e), e.detail);
                            if let Some(file) = &e.file {
                                details.push_str(&format!("\nDecoy · {file}"));
                            }
                            if let Some(reader) = &e.reader {
                                details.push_str(&format!("\nObserved file holder · {} (PID {})\n{}", reader.path, reader.pid, reader.signature));
                            }
                            ctx.copy_text(details);
                            self.copied = Some((id, now + 2.));
                            ctx.request_repaint_after(Duration::from_secs(2));
                        }
                    });
                });
                ui.label(text(&e.detail, 18., p.ink).strong());
                if let Some(report) = &e.report {
                    diagnostics::report_rows(ui, report);
                }
                if let Some(name) = &e.file {
                    ui.monospace(name);
                }
                if let Some(r) = &e.reader {
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(text("Observed file holder", 16., p.ink).strong());
                        help(ui, "A PID is the number Windows assigns to a running program. Xach also verifies the start time before acting.");
                    });
                    ui.add(Label::new(RichText::new(&r.path).monospace()).wrap());
                    let parent = r.parent.map_or_else(|| "unknown".into(), |n| n.to_string());
                    body(ui, &format!("PID {}   ·   Parent {parent}   ·   {}", r.pid, r.signature));
                    body(ui, "This process held the file when checked. Another process may have triggered the signal.");
                } else if matches!(e.change, Change::Alert) {
                    body(ui, "No single process could be identified. The reader may have already closed the file.");
                }
                if pending {
                    if self.data.frozen.is_none_or(|f| f == id) {
                        self.actions(ui, &e);
                    } else {
                        self.confirm = None;
                        body(ui, "Resume the frozen process before reviewing another alert.");
                    }
                }
                if let Some(incident) = self.data.incident(id) {
                    ui.separator();
                    ui.label(text(incident.status, 16., p.ink).strong());
                    body(ui, aba_engine::Incident::LIMIT);
                    body(ui, incident.guidance);
                    if !incident.responses.is_empty() {
                        ui.add_space(4.);
                        ui.label(text("Recent responses", 15., p.ink).strong());
                        for response in incident.responses {
                            let outcome = response.detail.split(" · event #").next().unwrap_or_default();
                            body(ui, &format!("{}   ·   {outcome}", date(response)));
                        }
                    }
                } else if let Some(origin) = e.original_alert()
                    && self.data.incident(origin).is_some()
                    && link(ui, "Open original alert")
                {
                    self.inspect = Some(origin);
                    self.confirm = None;
                }
            });
        if !open {
            self.inspect = None;
            self.confirm = None;
        }
    }
    fn draw(&mut self, ctx: &Context) {
        self.theme.refresh(ctx);
        if self.data.frozen.is_some() {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.confirm_exit {
                self.confirm_exit = false;
            } else if self.preview {
                self.preview = false;
            } else if self.confirm.is_some() {
                self.confirm = None;
            } else if self.inspect.is_some() {
                self.inspect = None;
            } else if self.page == Page::History {
                self.history_view = HistoryView::default();
            }
        }
        if self.inspect.is_none()
            && self.data.error.is_none()
            && !self.data.slots.is_empty()
            && ctx.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::F))
        {
            self.page = Page::History;
            self.history_view.focus = true;
        }
        let p = theme::context_palette(ctx);
        self.nav(ctx);
        CentralPanel::default()
            .frame(Frame::new().fill(p.surface).inner_margin(
                if ctx.content_rect().width() < 960. {
                    Margin::symmetric(20, 18)
                } else {
                    Margin::symmetric(32, 26)
                },
            ))
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .id_salt(self.page)
                    .auto_shrink([false, false])
                    .show(ui, |ui| self.content(ui));
            });
        if let Some(id) = self.inspect {
            self.confirm_exit = false;
            self.preview = false;
            self.detail(ctx, id);
        } else if self.preview {
            self.alert_preview(ctx);
        } else if self.confirm_exit {
            let modal = Modal::new(Id::new("confirm-exit")).show(ctx, |ui| {
                ui.set_width(400.);
                title(ui, "Exit Xach?");
                body(ui, "Monitoring will stop and any apps Xach has frozen will resume. If you're updating, reopen Xach when Setup finishes.");
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    if button(ui, "Keep running", true) {
                        self.confirm_exit = false;
                    }
                    if button(ui, "Exit now", false) {
                        self.confirm_exit = false;
                        self.tray_action(ctx, tray::Action::Exit);
                    }
                });
            });
            if modal.should_close() {
                self.confirm_exit = false;
            }
        }
        let safe = self.ready_to_update() && !self.hidden;
        if let Some(updates) = &mut self.updates {
            updates.prompt(ctx, safe);
        }
    }
}
impl App {
    fn ready_to_update(&self) -> bool {
        (!self.hidden || self.tray_ready)
            && !self.confirm_exit
            && !self.preview
            && !self.testing
            && !self.exiting
            && !self.restart_requested
            && self.confirm.is_none()
            && self.inspect.is_none()
            && !self.data.slots.is_empty()
            && self.data.error.is_none()
            && self.data.frozen.is_none()
            && self.data.older_pending == 0
            && self.data.pending().next().is_none()
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
        let scale = ctx.native_pixels_per_point().unwrap_or(1.);
        if self.icon_scale != Some(scale) && xach::set_window_icons(frame) {
            self.icon_scale = Some(scale);
        }
        // Engine updates wake us directly. Keep a slow worker health check.
        ctx.request_repaint_after(Duration::from_secs(
            if self.theme.appearance.follow_pc_accent {
                2
            } else {
                10
            },
        ));
        self.receive(ctx);
        self.update_tray(ctx);
        if let Some(updates) = &mut self.updates {
            updates.poll();
        }
        if self.hidden && !self.exiting && ctx.input(|i| i.viewport().close_requested()) {
            xach::dashboard_wake(frame)(false);
        }
        if std::mem::take(&mut self.return_to_tray)
            && self.tray_ready
            && self.data.error.is_none()
            && self.data.pending().next().is_none()
        {
            self.hide_dashboard(ctx);
        }
        if !self.hidden && !self.exiting {
            self.draw(ctx);
        }
        // Include sidebar clicks in the idle check, but let a native close finish first.
        let idle = self.ready_to_update() && !ctx.input(|i| i.viewport().close_requested());
        if self
            .updates
            .as_mut()
            .is_some_and(|u| u.install(idle, self.hidden))
        {
            self.exiting = true;
        }
        if self.exiting {
            if !ctx.input(|i| i.viewport().close_requested()) && !xach::request_exit(frame) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            return;
        }
        if self.restart_requested {
            self.worker.take();
            let tray = self.tray.take();
            let shortcut = self.shortcut.take();
            *self = Self::new(ctx, frame);
            self.tray = tray;
            self.shortcut = shortcut;
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests;
