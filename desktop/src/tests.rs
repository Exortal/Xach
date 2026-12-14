use super::*;
use aba_engine::{Kind, Reader, Slot};

#[test]
fn updates_wait_for_idle_dashboard_or_working_tray() {
    let mut app = fixture();
    assert!(app.ready_to_update());
    app.preview = true;
    assert!(!app.ready_to_update());
    app.preview = false;
    app.confirm_exit = true;
    assert!(!app.ready_to_update());
    app.confirm_exit = false;
    app.inspect = Some(1);
    assert!(!app.ready_to_update());
    app.inspect = None;
    app.data.frozen = Some(1);
    assert!(!app.ready_to_update());
    app.data.frozen = None;
    app.hidden = true;
    assert!(!app.ready_to_update());
    app.tray_ready = true;
    assert!(app.ready_to_update());
    app.testing = true;
    assert!(!app.ready_to_update());
    app.testing = false;
    app.data.older_pending = 1;
    assert!(!app.ready_to_update());
    let mut alert = incident();
    alert.tray_ready = true;
    alert.hidden = true;
    assert!(!alert.ready_to_update());
}

fn render(app: &mut App) -> String {
    let ctx = Context::default();
    configure(&ctx);
    let mut labels = Vec::new();
    let size = vec2(830., 575.);
    for i in 0..3 {
        let frame = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                time: Some(i as f64),
                ..Default::default()
            },
            |ctx| app.draw(ctx),
        );
        labels.clear();
        for shape in &frame.shapes {
            if let Shape::Text(s) = &shape.shape {
                let label = s.galley.text();
                let rect = s.visual_bounding_rect();
                if i == 2 && !label.is_empty() {
                    assert!(
                        rect.left() >= -1. && rect.right() <= size.x + 1.,
                        "{label:?} outside viewport {rect:?}"
                    );
                }
                labels.push(label.to_owned());
            }
        }
        assert!(
            !ctx.tessellate(frame.shapes, frame.pixels_per_point)
                .is_empty()
        );
    }
    labels.join("\n")
}
fn fixture() -> App {
    let mut app = App::default();
    app.data.enabled = true;
    app.data.path = r"C:\Test\ABA Watch".into();
    app.data.slots.push(Slot {
        kind: Kind::Accounts,
        folder: Some(app.data.path.clone()),
        file: Some("accounts.csv".into()),
        observation: None,
        status: Status::Armed,
    });
    app
}
#[test]
fn personal_decoys_show_grouped_locations() {
    let mut app = fixture();
    app.page = Page::Decoys;
    let slot = app.data.slots[0].clone();
    app.data.slots = [
        Kind::HomeNotes,
        Kind::DesktopNotes,
        Kind::Notes,
        Kind::BackupCodes,
    ]
    .map(|kind| Slot {
        kind,
        ..slot.clone()
    })
    .into();
    let visible = render(&mut app);
    for label in [
        "Home folder",
        "Password list",
        "Desktop",
        "Sign-in notes",
        "Documents",
        "Backup codes",
    ] {
        assert_eq!(visible.matches(label).count(), 1, "{label}");
    }
}

#[test]
fn decoy_paths_and_badges_at_minimum_size() {
    let mut app = fixture();
    app.page = Page::Decoys;
    app.data.slots[0].status = Status::Retry("Private folder unavailable".into());
    app.data.browsers.push(aba_engine::BrowserStatus {
        browser: aba_engine::Browser::Brave,
        installed: Some(true),
        is_default: true,
    });
    for (kind, name) in [
        (Kind::BraveLogin, "Login Data"),
        (Kind::BraveCookies, "Cookies"),
        (Kind::BraveSession, "Current Session"),
    ] {
        app.data.slots.push(Slot {
        kind,
        folder: Some(r"C:\Users\Example\AppData\Local\BraveSoftware\Brave-Browser\User Data\Profile Xach 0123456789abcdef".into()),
        file: Some(name.into()),
        observation: None,
        status: Status::Armed,
    });
    }
    let visible = render(&mut app);
    assert!(!visible.contains("Profile Xach") && !visible.contains("accounts.csv"));
    let mut ui = Screen::new(app);
    ui.size = vec2(830., 575.);
    ui.click("Brave");
    ui.settle();
    assert!(
        ui.labels
            .iter()
            .any(|(s, _)| s.contains("Profile Xach 0123456789abcdef"))
    );
    ui.click("Account export");
    ui.settle();
    assert!(ui.labels.iter().any(|(s, _)| s.ends_with("accounts.csv")));
    ui.click("Brave");
    ui.settle();
    assert!(!ui.labels.iter().any(|(s, _)| s.contains("Profile Xach")));
    let mut app = ui.app;
    assert!(visible.contains("Default Browser • Installed • Decoy Profile Armed"));
    app.data.browsers[0].is_default = false;
    assert!(render(&mut app).contains("Installed • Decoy Profile Armed"));
    app.data.browsers[0].installed = Some(false);
    assert!(render(&mut app).contains("Not Installed • Full Decoy Armed"));
    app.data.slots[1].status = Status::Retry("Unavailable".into());
    assert!(render(&mut app).contains("Not Installed • Unavailable"));
}
#[test]
fn views_at_minimum_size() {
    let mut app = fixture();
    for (page, label) in [
        (Page::Overview, "Run self-test"),
        (Page::Decoys, "Armed"),
        (Page::History, "Access alerts only"),
        (
            Page::Settings,
            "Freeze & ask, then quarantine after 2 minutes",
        ),
    ] {
        app.page = page;
        let visible = render(&mut app);
        assert!(visible.contains(label), "{visible}");
    }
    app.page = Page::Overview;
    app.data.slots[0].status = Status::Retry("Locked".into());
    assert!(render(&mut app).contains("Coverage limited"));
    app.data.enabled = false;
    assert!(render(&mut app).contains("Monitoring paused"));
    app.data.error = Some("Storage inaccessible".into());
    let failed = render(&mut app);
    assert!(failed.contains("Try again") && !failed.contains("Monitoring active"));
}
#[test]
fn details_require_current_reader() {
    let mut app = fixture();
    app.data.events.push_front(Event {
        alert_id: None,
        report: None,
        seq: 1,
        time: 1000,
        change: Change::Alert,
        detail: "Access observed".into(),
        file: Some("accounts.csv".into()),
        reader: None,
    });
    app.inspect = Some(1);
    let unknown = render(&mut app);
    assert!(
        unknown.contains("Allow once") && !unknown.contains("Trust this session"),
        "{unknown}"
    );
    app.data.events[0].reader = Some(Reader {
        pid: 123,
        parent: Some(88),
        path: std::env::var("USERPROFILE").unwrap_or_default() + r"\fixture.exe",
        signature: "No embedded signature".into(),
        started: 1,
    });
    assert!(!render(&mut app).contains("Trust this session"));
    app.data.slots[0].status = Status::Retry("Waiting to rearm".into());
    app.data.slots[0].observation = Some(1);
    let alert = render(&mut app);
    assert!(alert.contains("Trust this session") && alert.contains("Freeze for 30 s"));
    assert!(!alert.contains("Confirm termination"));
    app.confirm = Some((1, Action::Terminate));
    assert!(render(&mut app).contains("Confirm termination"));
    app.confirm = None;
    app.data.verified_images.push(1);
    app.data.frozen = Some(1);
    let frozen = render(&mut app);
    assert!(frozen.contains("Resume now") && !frozen.contains("Freeze for 30 s"));
    assert!(
        frozen.contains("Quarantine…") && frozen.contains("Delete file…"),
        "{frozen}"
    );
    app.confirm = Some((1, Action::Quarantine));
    assert!(render(&mut app).contains("Confirm quarantine"));
    app.confirm = Some((1, Action::Delete));
    assert!(render(&mut app).contains("Confirm deletion"));
    app.data.start_sequence = 1;
    assert!(!render(&mut app).contains("Confirm deletion"));
}

#[test]
fn timeline_and_filter_in_both_themes() {
    use aba_engine::settings::ThemeMode;
    for theme in [ThemeMode::Light, ThemeMode::Dark] {
        let mut app = fixture();
        app.theme.appearance.theme = theme;
        app.page = Page::History;
        app.data.events.push_back(Event {
            alert_id: None,
            report: None,
            seq: 2,
            time: 1000,
            change: Change::Resolved(1),
            detail: "Allowed once".into(),
            file: Some("accounts.csv".into()),
            reader: Some(Reader {
                pid: 234,
                parent: None,
                path: format!("C:\\{}\\fixture.exe", "long".repeat(50)),
                signature: String::new(),
                started: 1,
            }),
        });
        let visible = render(&mut app);
        for label in ["Allowed once", "PID 234", "fixture.exe", "accounts.csv"] {
            assert!(visible.contains(label), "{visible}");
        }
        app.alerts_only = true;
        assert!(render(&mut app).contains("No matching events"));
    }
}

#[test]
fn layout_bounds_and_scrolling() {
    for size in [vec2(830., 575.), vec2(990., 700.), vec2(1440., 900.)] {
        for theme in [ThemeMode::Light, ThemeMode::Dark] {
            let mut ui = Screen::new(incident());
            ui.size = size;
            ui.app.theme.appearance.theme = theme;
            ui.app.data.trusted = 1;
            ui.app.data.events[0].detail = "Extended event description ".repeat(12);
            if let Some(r) = &mut ui.app.data.events[0].reader {
                r.path = format!(r"C:\{}\example.exe", "long".repeat(42));
            }
            ui.app.data.slots[0].folder = Some(format!(r"C:\{}", "folder".repeat(32)));
            for (page, _, _) in PAGES {
                ui.app.page = page;
                ui.settle();
                for (i, (label, a)) in ui.labels.iter().enumerate() {
                    for (other, b) in &ui.labels[i + 1..] {
                        assert!(
                            !a.shrink(1.).intersects(b.shrink(1.)),
                            "{page:?}: {label:?} {a:?} overlaps {other:?} {b:?}"
                        );
                    }
                }
            }
            ui.app.page = Page::Settings;
            ui.frame(vec![Input::PointerMoved(pos2(600., 350.))]);
            ui.frame(vec![Input::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0., -1300.),
                modifiers: Modifiers::NONE,
            }]);
            ui.settle();
            assert!(
                ui.labels
                    .iter()
                    .any(|(s, _)| s.contains("Scope and privacy"))
            );
            ui.app.inspect = Some(1);
            ui.settle();
            assert!(ui.labels.iter().any(|(s, _)| s.contains("Event #1")));
        }
    }
}

fn incident() -> App {
    let mut app = fixture();
    app.data.slots[0].status = Status::Retry("Waiting".into());
    app.data.slots[0].observation = Some(1);
    app.data.verified_images.push(1);
    app.data.events.push_front(Event {
        alert_id: None,
        report: None,
        seq: 1,
        time: 1000,
        change: Change::Alert,
        detail: "Access observed".into(),
        file: Some("accounts.csv".into()),
        reader: Some(Reader {
            pid: 123,
            parent: Some(88),
            path: std::env::var("USERPROFILE").unwrap_or_default() + r"\fixture.exe",
            signature: "No embedded signature".into(),
            started: 1,
        }),
    });
    app
}

#[test]
#[cfg(all(windows, debug_assertions))]
#[ignore = "requires an interactive Windows desktop with Explorer"]
fn native_tray_opens_and_exits_hidden_window() -> Result<(), Box<dyn std::error::Error>> {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use winit::platform::windows::EventLoopBuilderExtWindows;

    // Exercise the actual Windows message loop without starting a monitor.
    struct Probe(
        App,
        Arc<AtomicUsize>,
        std::time::Instant,
        Option<std::thread::JoinHandle<bool>>,
    );
    impl eframe::App for Probe {
        fn update(&mut self, ctx: &Context, frame: &mut eframe::Frame) {
            self.0.update(ctx, frame);
            assert!(
                self.2.elapsed() < Duration::from_secs(10),
                "tray stalled at stage {}",
                self.1.load(Ordering::SeqCst)
            );
            assert!(
                self.0.icon_scale.is_some(),
                "Windows did not accept both icon sizes"
            );
            let Some(tray) = self.0.tray.as_ref() else {
                panic!("native tray unavailable")
            };
            match self.1.load(Ordering::SeqCst) {
                0 if self.0.tray_ready && xach::is_visible(frame) => {
                    assert!(xach::request_exit(frame));
                    self.1.store(1, Ordering::SeqCst);
                }
                1 if self.0.hidden => {
                    self.3 = Some(tray.select(frame, 0));
                    self.1.store(2, Ordering::SeqCst);
                }
                2 if !self.0.hidden && xach::is_visible(frame) => {
                    assert!(
                        self.3
                            .take()
                            .is_some_and(|job| matches!(job.join(), Ok(true)))
                    );
                    assert!(xach::request_exit(frame));
                    self.1.store(3, Ordering::SeqCst);
                }
                3 if self.0.hidden => {
                    self.3 = Some(tray.select(frame, 3));
                    self.1.store(4, Ordering::SeqCst);
                }
                4 if self.0.exiting
                    && self.0.hidden
                    && ctx.input(|i| i.viewport().close_requested()) =>
                {
                    assert!(
                        self.3
                            .take()
                            .is_some_and(|job| matches!(job.join(), Ok(true)))
                    );
                    self.1.store(5, Ordering::SeqCst);
                }
                _ => {}
            }
            if self.1.load(Ordering::SeqCst) < 4 {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
    }
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_icon(brand::app_icon()?),
        event_loop_builder: Some(Box::new(|builder| {
            builder.with_any_thread(true);
        })),
        ..Default::default()
    };
    let stage = Arc::new(AtomicUsize::new(0));
    let progress = stage.clone();
    eframe::run_native(
        "Tray test",
        options,
        Box::new(move |cc| {
            configure(&cc.egui_ctx);
            let mut app = fixture();
            app.tray = tray::Tray::new(cc).ok();
            let done = progress.clone();
            let native_wake = xach::dashboard_wake(cc);
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(11));
                if done.load(Ordering::SeqCst) < 5 {
                    native_wake(true);
                }
            });
            Ok(Box::new(Probe(
                app,
                progress,
                std::time::Instant::now(),
                None,
            )))
        }),
    )?;
    assert_eq!(stage.load(Ordering::SeqCst), 5);
    Ok(())
}

#[test]
fn tray_close_open_toggle_and_exit_are_distinct() {
    let ctx = Context::default();
    let mut app = fixture();
    app.handle_close(&ctx);
    assert!(!app.hidden, "missing tray must allow a normal close");
    app.tray_ready = true;
    app.handle_close(&ctx);
    assert!(app.hidden && app.sent.is_empty());
    app.tray_action(&ctx, tray::Action::Open);
    assert!(!app.hidden);
    app.tray_action(&ctx, tray::Action::Toggle);
    app.data.enabled = false;
    app.tray_action(&ctx, tray::Action::Toggle);
    assert!(matches!(
        app.sent.as_slice(),
        [Command::Monitor(false), Command::Monitor(true)]
    ));
    app.tray_action(&ctx, tray::Action::Exit);
    app.handle_close(&ctx);
    assert!(app.exiting && !app.hidden);
}

#[test]
fn tray_reopens_for_fresh_alerts_and_monitor_failure() {
    let ctx = Context::default();
    let mut app = fixture();
    app.tray_ready = true;
    app.handle_close(&ctx);
    let mut next = incident().data;
    app.apply_snapshot(&ctx, next.clone());
    assert!(!app.hidden);
    app.handle_close(&ctx);
    app.apply_snapshot(&ctx, next.clone());
    assert!(app.hidden, "previous alert should stay dismissed");
    next.error = Some("Unavailable".into());
    app.apply_snapshot(&ctx, next);
    assert!(!app.hidden);
    app.handle_close(&ctx);
    assert!(!app.hidden);
}

#[test]
fn timed_freeze_survives_dismissal_and_shows_deadline_during_confirmation() {
    let ctx = Context::default();
    let mut app = fixture();
    app.hidden = true;
    let mut next = incident().data;
    let now = Instant::now();
    next.frozen = Some(1);
    next.quarantine_at = Some(now + Duration::from_secs(120));
    next.release_at = Some(now + Duration::from_secs(150));
    assert_eq!(freeze_status(&next, now), "Automatic quarantine in 2:00");
    assert_eq!(
        freeze_status(&next, now + Duration::from_millis(119999)),
        "Automatic quarantine in 0:01"
    );
    app.apply_snapshot(&ctx, next.clone());
    assert!(!app.hidden);
    assert_eq!(app.inspect, Some(1));
    let prompt = render(&mut app);
    assert!(prompt.contains("Closing this alert keeps the timer running"));
    app.inspect = None;
    app.apply_snapshot(&ctx, next.clone());
    assert!(app.inspect.is_none());
    assert!(render(&mut app).contains("Automatic quarantine in"));
    app.inspect = Some(1);
    app.confirm = Some((1, Action::Delete));
    let confirm = render(&mut app);
    assert!(confirm.contains("Confirm deletion"));
    assert!(confirm.contains("Back"));
    assert!(confirm.contains("Resume now cancels quarantine"));
    next.quarantine_at = None;
    assert_eq!(freeze_status(&next, now), "Freeze ends in 2:30");
    next.frozen = None;
    next.release_at = None;
    app.apply_snapshot(&ctx, next);
    assert!(app.confirm.is_none());
}

#[test]
fn freeze_prompts_only_once_and_respects_pending_confirmation() {
    let ctx = Context::default();
    for (mode, heading) in [
        (ResponseMode::Prompt, "Quarantine or delete its file?"),
        (ResponseMode::Manual, "What would you like to do?"),
    ] {
        let mut app = fixture();
        let mut next = incident().data;
        next.response_mode = mode;
        next.frozen = Some(1);
        app.apply_snapshot(&ctx, next.clone());
        assert_eq!(app.inspect, Some(1));
        assert!(render(&mut app).contains(heading));
        app.inspect = None;
        app.apply_snapshot(&ctx, next.clone());
        assert_eq!(app.inspect, None);
        let mut busy = fixture();
        busy.inspect = Some(2);
        busy.confirm = Some((2, Action::Delete));
        busy.apply_snapshot(&ctx, next);
        assert_eq!(busy.inspect, Some(2));
        assert_eq!(busy.confirm, Some((2, Action::Delete)));
    }
}

#[test]
fn setup_summary_keeps_alerts_and_links_to_full_history() {
    let mut app = incident();
    for seq in 2..=8 {
        app.data.events.push_front(Event {
            alert_id: None,
            report: None,
            seq,
            time: 1000,
            change: Change::Retired(Kind::Accounts),
            detail: format!("Retired fixture {seq}"),
            file: None,
            reader: None,
        });
    }
    let mut ui = Screen::new(app);
    ui.settle();
    assert!(ui.labels.iter().any(|(s, _)| s.contains("Access observed")));
    assert!(!ui.labels.iter().any(|(s, _)| s.contains("Retired fixture")));
    ui.click("Decoy protection updated · 7 changes");
    assert_eq!(ui.app.page, Page::History);
    ui.settle();
    assert!(
        ui.labels
            .iter()
            .any(|(s, _)| s.contains("Retired fixture 8"))
    );
}

#[test]
fn incident_links_and_private_summary() {
    let mut app = incident();
    let alert = app.data.events[0].clone();
    let mut add = |seq, change, alert_id| {
        app.data.events.push_front(Event {
            seq,
            change,
            alert_id,
            detail: format!("private error {seq}"),
            ..alert.clone()
        })
    };
    add(2, Change::Alert, None);
    add(3, Change::Issue, Some(1));
    add(4, Change::Resolved(2), None);
    add(5, Change::Action, Some(1));
    let report = app
        .data
        .incident(1)
        .unwrap_or_else(|| panic!("Missing incident"));
    assert_eq!(
        report.responses.iter().map(|e| e.seq).collect::<Vec<_>>(),
        [3, 5]
    );
    assert_eq!(app.data.pending().count(), 1);
    app.inspect = Some(3);
    let mut ui = Screen::new(app);
    ui.click("Open original alert");
    assert_eq!(ui.app.inspect, Some(1));
    ui.click("Copy summary");
    let summary = ui.copied.as_deref().unwrap_or_default();
    assert!(summary.contains("Awaiting review") && summary.contains("Response issues · 1"));
    for private in [
        "private",
        "fixture",
        "accounts.csv",
        "123",
        "Access observed",
        "signature",
    ] {
        assert!(!summary.contains(private));
    }
    ui.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    ui.click("History");
    ui.click("Access alerts only");
    ui.click("Still awaiting review");
    ui.settle();
    assert!(ui.labels.iter().any(|(s, _)| s == "Access observed"));
    assert!(
        !ui.labels
            .iter()
            .any(|(s, _)| s.starts_with("private error"))
    );
}

#[test]
fn report_opens_on_completion_and_can_be_reopened() {
    use aba_engine::{Check, TestReport};
    let mut ui = Screen::new(fixture());
    ui.size = vec2(830., 575.);
    ui.click("Run self-test");
    assert!(ui.app.testing);
    let mut view = ui.app.data.clone();
    view.last_report = Some((
        1,
        TestReport {
            create: Check::Passed,
            arm: Check::Passed,
            read: Check::Passed,
            detect: Check::Passed,
            cleanup: Check::Passed,
        },
    ));
    view.last_test = Some((1, true));
    ui.app.apply_snapshot(&ui.ctx, view);
    ui.settle();
    assert!(!ui.app.testing && ui.app.show_report);
    assert_eq!(ui.labels.iter().filter(|(s, _)| s == "Passed").count(), 5);
    ui.click("Hide report");
    assert!(!ui.app.show_report);
    ui.click("Show report");
    assert!(ui.app.show_report);
    let mut view = ui.app.data.clone();
    view.last_test = Some((2, false));
    view.last_report = Some((
        2,
        TestReport {
            create: Check::Passed,
            arm: Check::Failed("File unavailable".into()),
            cleanup: Check::Passed,
            ..TestReport::default()
        },
    ));
    ui.app.apply_snapshot(&ui.ctx, view);
    ui.settle();
    assert!(ui.labels.iter().any(|(s, _)| s == "File unavailable"));
    assert_eq!(ui.labels.iter().filter(|(s, _)| s == "Skipped").count(), 2);
}

#[test]
fn preview_is_isolated_and_yields_to_alerts() {
    let mut ui = Screen::new(fixture());
    ui.size = vec2(830., 575.);
    ui.click("Preview alert");
    ui.settle();
    assert!(ui.labels.iter().any(|(s, _)| s.contains("Example only")));
    assert!(
        !ui.labels
            .iter()
            .any(|(s, _)| matches!(s.as_str(), "Freeze" | "Terminate" | "Trust"))
    );
    ui.click("Close preview");
    assert!(!ui.app.preview && ui.app.sent.is_empty() && ui.app.data.events.is_empty());
    ui.click("Preview alert");
    let mut view = incident().data;
    view.frozen = Some(1);
    ui.app.apply_snapshot(&ui.ctx, view);
    assert!(!ui.app.preview && ui.app.sent.is_empty());
    assert_eq!(ui.app.inspect, Some(1));
}

#[test]
fn health_warns_and_rechecks() {
    let mut app = fixture();
    app.data.last_test = Some((1000, false));
    app.data.journal_bytes = 52 * 1024 * 1024;
    let mut ui = Screen::new(app);
    ui.settle();
    assert!(ui.labels.iter().any(|(s, _)| s.contains("81% full")));
    assert!(
        ui.labels
            .iter()
            .any(|(s, _)| s.contains("Last self-test failed"))
    );
    ui.click("Protection health");
    ui.click("Recheck protection");
    assert!(matches!(ui.app.sent.pop(), Some(Command::Retry)));
}

#[test]
fn review_clicks_and_confirmation_guards() {
    let mut ui = Screen::new(incident());
    ui.click("Review alerts  (1)");
    assert_eq!(ui.app.inspect, Some(1));
    ui.hints(&["A PID", "Skip alerts only", "Freeze pauses", "Both actions"]);
    for (button, confirmation, action) in [
        ("Terminate…", "Confirm termination", Action::Terminate),
        ("Quarantine…", "Confirm quarantine", Action::Quarantine),
        ("Delete file…", "Confirm deletion", Action::Delete),
    ] {
        ui.click(button);
        assert_eq!(ui.app.confirm, Some((1, action)));
        ui.click("Cancel");
        assert!(ui.app.confirm.is_none() && ui.app.sent.is_empty());
        ui.click(button);
        ui.click(confirmation);
        assert!(matches!(ui.app.sent.pop(), Some(Command::Respond(1,a)) if a==action));
        assert!(ui.app.inspect.is_none());
        ui.click("Access observed");
    }
    for (button, action) in [
        ("Trust this session", Action::Trust),
        ("Allow once", Action::AllowOnce),
        ("Freeze for 30 s", Action::Freeze),
    ] {
        ui.click(button);
        assert!(matches!(ui.app.sent.pop(), Some(Command::Respond(1,a)) if a==action));
        assert!(ui.app.inspect.is_none());
        ui.click(icon::CARET_RIGHT);
    }
    ui.app.inspect = None;
    ui.app.data.frozen = Some(1);
    ui.click("Resume now");
    assert!(matches!(ui.app.sent.pop(), Some(Command::Resume(1))));
    ui.click("Review");
    assert_eq!(ui.app.inspect, Some(1));
    ui.click("Resume now");
    assert!(matches!(ui.app.sent.pop(), Some(Command::Resume(1))));
    ui.app.inspect = None;
    ui.click("History");
    ui.hints(&["Windows saw"]);
}

#[test]
fn decoy_tooltips() {
    use aba_engine::{Artifact, Browser, BrowserStatus};
    let mut ui = Screen::new(fixture());
    ui.app.page = Page::Decoys;
    for kind in [
        Kind::Accounts,
        Kind::Session,
        Kind::Wallet,
        Kind::Firefox,
        Kind::Brave,
        Kind::Notes,
        Kind::Recovery,
        Kind::Discord,
        Kind::Facebook,
        Kind::Instagram,
        Kind::Logins,
        Kind::Cookies,
        Kind::Tokens,
        Kind::WalletExport,
        Kind::Exodus,
    ] {
        ui.app.data.slots[0].kind = kind;
        ui.hints(&[]);
    }
    for browser in [
        Browser::Chrome,
        Browser::Edge,
        Browser::Firefox,
        Browser::Opera,
        Browser::OperaGx,
        Browser::Vivaldi,
        Browser::Brave,
        Browser::Yandex,
        Browser::Waterfox,
    ] {
        ui.app.data.browsers = vec![BrowserStatus {
            browser,
            installed: Some(true),
            is_default: true,
        }];
        ui.app.data.slots[0].kind = Kind::Browser(browser, Artifact::Login);
        ui.hints(&["leaves active profiles"]);
    }
}

use aba_engine::settings::{Accent, ThemeMode};
use egui::Event as Input;

struct Screen {
    copied: Option<String>,
    visibility: Option<bool>,
    ctx: Context,
    app: App,
    size: Vec2,
    time: f64,
    labels: Vec<(String, Rect)>,
}

impl Screen {
    fn new(app: App) -> Self {
        let ctx = Context::default();
        configure(&ctx);
        Self {
            ctx,
            copied: None,
            visibility: None,
            app,
            size: vec2(830., 1100.),
            time: 0.,
            labels: Vec::new(),
        }
    }

    fn frame(&mut self, events: Vec<Input>) {
        self.time += 0.25;
        let size = self.size;
        let frame = self.ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ctx| self.app.draw(ctx),
        );
        self.labels.clear();
        self.visibility = frame.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .rev()
            .find_map(|command| match command {
                ViewportCommand::Visible(visible) => Some(*visible),
                _ => None,
            });
        for command in frame.platform_output.commands {
            if let OutputCommand::CopyText(text) = command {
                self.copied = Some(text);
            }
        }
        for clipped in frame.shapes {
            if let Shape::Text(s) = clipped.shape {
                let label = s.galley.text();
                let rect = s.visual_bounding_rect();
                if !label.is_empty()
                    && rect.is_positive()
                    && clipped.clip_rect.contains(rect.center())
                {
                    assert!(
                        rect.left() >= clipped.clip_rect.left() - 1.
                            && rect.right() <= clipped.clip_rect.right() + 1.,
                        "{label:?} clipped horizontally {rect:?} by {:?}",
                        clipped.clip_rect
                    );
                    self.labels.push((label.to_owned(), rect));
                }
            }
        }
    }

    fn settle(&mut self) {
        self.frame(vec![Input::PointerGone]);
        for _ in 0..3 {
            self.frame(vec![]);
        }
    }

    fn click(&mut self, label: &str) {
        self.settle();
        let pos = self
            .labels
            .iter()
            .rev()
            .find(|(s, _)| s.trim() == label || s.trim().ends_with(&format!("  {label}")))
            .unwrap_or_else(|| panic!("missing control {label}"))
            .1
            .center();
        self.frame(vec![Input::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Input::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    fn hints(&mut self, expected: &[&str]) {
        self.settle();
        let icons: Vec<_> = self
            .labels
            .iter()
            .filter(|(s, _)| s == "?")
            .map(|(_, r)| r.center())
            .collect();
        assert_eq!(icons.len(), expected.len(), "{expected:?}");
        for (pos, hint) in icons.into_iter().zip(expected) {
            self.settle();
            self.frame(vec![Input::PointerMoved(pos)]);
            for _ in 0..6 {
                self.frame(vec![]);
            }
            assert!(
                self.labels.iter().any(|(s, _)| s.contains(hint)),
                "missing tooltip {hint} at {pos:?}"
            );
        }
    }
}

#[test]
fn later_defers_through_tray_until_reopen_then_counts_down() {
    let (updates, requests, deliver) = updates::Updates::simulated();
    let mut ui = Screen::new(fixture());
    ui.size = vec2(830., 575.);
    ui.app.tray_ready = true;
    ui.app.updates = Some(updates);
    ui.app.tray_action(&ui.ctx, tray::Action::Open);
    assert!(requests.try_recv().is_ok());
    deliver(false);
    if let Some(u) = &mut ui.app.updates {
        u.poll();
    }
    ui.click("Later");
    ui.settle();
    assert!(!ui.labels.iter().any(|(s, _)| s == "Update now"));
    ui.click("Close to tray");
    assert!(ui.app.hidden);
    deliver(false);
    if let Some(u) = &mut ui.app.updates {
        u.poll();
        assert!(!u.requested(true));
    }
    ui.app.tray_action(&ui.ctx, tray::Action::Open);
    assert!(requests.try_recv().is_ok());
    deliver(false);
    if let Some(u) = &mut ui.app.updates {
        u.poll();
    }
    ui.settle();
    assert!(
        ui.labels
            .iter()
            .any(|(s, _)| s.contains("Restarting Xach in"))
    );
    assert!(!ui.app.updates.as_mut().is_some_and(|u| u.requested(false)));
    ui.app.testing = true;
    ui.time += 10.;
    ui.settle();
    assert!(!ui.labels.iter().any(|(s, _)| s == "Update now"));
    ui.app.testing = false;
    ui.settle();
    assert!(!ui.app.updates.as_mut().is_some_and(|u| u.requested(false)));
    ui.time += 8.;
    ui.frame(vec![]);
    assert!(ui.app.updates.as_mut().is_some_and(|u| u.requested(false)));
}

#[test]
fn periodic_check_and_failed_setup_wait_for_update_now() {
    for attempted in [false, true] {
        let (mut updates, requests, deliver) = updates::Updates::simulated();
        let mut ui = Screen::new(fixture());
        if attempted {
            updates.reopen();
            assert!(requests.try_recv().is_ok());
        }
        deliver(attempted);
        updates.poll();
        if attempted {
            assert!(!updates.requested(true));
        }
        ui.app.updates = Some(updates);
        ui.settle();
        ui.time += 60.;
        ui.settle();
        assert!(!ui.app.updates.as_mut().is_some_and(|u| u.requested(false)));
        ui.click("Update now");
        assert!(ui.app.updates.as_mut().is_some_and(|u| u.requested(false)));
    }
}

#[test]
fn dashboard_close_to_tray_hides_without_changing_monitoring() {
    let mut ui = Screen::new(fixture());
    ui.size = vec2(830., 575.);
    ui.app.tray_ready = true;
    for enabled in [true, false] {
        ui.app.data.enabled = enabled;
        ui.click("Close to tray");
        assert_eq!(ui.visibility, Some(false));
        assert!(ui.app.hidden && !ui.app.exiting && !ui.app.confirm_exit);
        assert!(ui.app.sent.is_empty());
        ui.app.tray_action(&ui.ctx, tray::Action::Open);
        ui.frame(vec![]);
        assert_eq!(ui.visibility, Some(true));
        assert!(!ui.app.hidden);
        assert_eq!(ui.app.data.enabled, enabled);
    }
}

#[test]
fn dashboard_only_offers_close_to_tray_when_available() {
    let mut app = fixture();
    let unavailable = render(&mut app);
    assert!(unavailable.contains("Tray unavailable") && !unavailable.contains("Close to tray"));
    app.tray_ready = true;
    app.data.error = Some("Offline".into());
    let stopped = render(&mut app);
    assert!(stopped.contains("Monitoring stopped") && !stopped.contains("Close to tray"));
}

#[test]
fn dashboard_exit_requires_confirmation_and_preserves_monitor_preference() {
    let mut ui = Screen::new(fixture());
    ui.app.tray_ready = true;
    ui.click("Exit Xach");
    assert!(ui.app.confirm_exit && !ui.app.exiting);
    ui.click("Keep running");
    assert!(!ui.app.confirm_exit && !ui.app.exiting);
    ui.click("Exit Xach");
    ui.click("Exit now");
    assert!(ui.app.exiting && !ui.app.hidden);
    assert!(ui.app.sent.is_empty());
}

#[test]
fn navigation_and_monitoring_clicks() {
    let mut ui = Screen::new(fixture());
    ui.app.message = Some("Ready".into());
    ui.click("Dismiss");
    assert!(ui.app.message.is_none());
    ui.click("Pause monitoring");
    assert!(matches!(ui.app.sent.pop(), Some(Command::Monitor(false))));
    ui.app.data.enabled = false;
    ui.click("Resume monitoring");
    assert!(matches!(ui.app.sent.pop(), Some(Command::Monitor(true))));
    ui.app.data.enabled = true;
    ui.click("Run self-test");
    assert!(matches!(ui.app.sent.pop(), Some(Command::Test)) && ui.app.testing);
    ui.click(&format!("View decoys  {}", icon::ARROW_RIGHT));
    assert_eq!(ui.app.page, Page::Decoys);
    ui.hints(&[]);
    ui.click("Recheck applications and files");
    assert!(matches!(ui.app.sent.pop(), Some(Command::Retry)));
    ui.click("Overview");
    ui.click(&format!("View history  {}", icon::ARROW_RIGHT));
    assert_eq!(ui.app.page, Page::History);
    ui.click("Access alerts only");
    assert!(ui.app.alerts_only);
    for (page, _, name) in PAGES {
        ui.click(name);
        assert_eq!(ui.app.page, page);
    }
    ui.app.data.error = Some("Offline".into());
    ui.settle();
    assert!(
        ui.labels
            .iter()
            .any(|(s, _)| s.contains("Monitoring settings are unavailable"))
    );
    ui.click("Overview");
    ui.click("Try again");
    assert!(ui.app.restart_requested);
}

fn key(key: Key, modifiers: Modifiers) -> Input {
    Input::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn history_shortcuts_and_search_beyond_first_batch() {
    let mut app = incident();
    for seq in 2..=33 {
        app.data.events.push_front(Event {
            alert_id: None,
            report: None,
            seq,
            time: 1000,
            change: Change::Test,
            detail: format!("Test event {seq}"),
            file: None,
            reader: None,
        });
    }
    let mut ui = Screen::new(app);
    ui.size.y = 3200.;
    ui.settle();
    ui.frame(vec![key(Key::F, Modifiers::CTRL)]);
    ui.settle();
    assert_eq!(ui.app.page, Page::History);
    assert!(!ui.labels.iter().any(|(s, _)| s == "Access observed"));
    ui.frame(vec![Input::Text("FIXTURE".into())]);
    ui.settle();
    assert!(ui.labels.iter().any(|(s, _)| s == "Access observed"));
    assert!(!ui.labels.iter().any(|(s, _)| s.contains("Test event")));
    ui.click("Clear");
    ui.click("Show older events");
    ui.settle();
    assert!(ui.labels.iter().any(|(s, _)| s == "Access observed"));
    for query in ["ACCOUNTS.csv", "PID 123", "observed"] {
        ui.app.history_view.search = query.into();
        ui.settle();
        assert!(ui.labels.iter().any(|(s, _)| s == "Access observed"));
    }
    ui.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(ui.app.history_view.search.is_empty());
}

#[test]
fn escape_cancels_before_closing_and_copy_only_writes_to_clipboard() {
    let mut ui = Screen::new(incident());
    ui.click("Review alerts  (1)");
    ui.click("Copy details");
    let copied = ui.copied.as_deref().unwrap_or_default();
    assert!(
        copied.contains("Access observed")
            && copied.contains("accounts.csv")
            && copied.contains("fixture.exe")
            && copied.contains("PID 123")
    );
    ui.click("Delete file…");
    assert!(ui.app.confirm.is_some());
    ui.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(ui.app.confirm.is_none() && ui.app.inspect.is_some());
    ui.frame(vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(ui.app.inspect.is_none() && ui.app.sent.is_empty());
}

#[test]
fn appearance_and_policy_clicks() {
    let mut ui = Screen::new(fixture());
    ui.app.page = Page::Settings;
    ui.app.data.trusted = 1;
    ui.hints(&[
        "System switches",
        "Windows accent",
        "The countdown continues",
        "Nothing is removed",
        "After a successful freeze",
        "Stopping the app",
        "Trust covers",
    ]);
    for (name, mode) in [
        ("Light", ThemeMode::Light),
        ("Dark", ThemeMode::Dark),
        ("System", ThemeMode::System),
    ] {
        ui.click(name);
        assert_eq!(ui.app.theme.appearance.theme, mode);
        for preset in Accent::PRESETS {
            ui.click(&format!("● {preset:?}"));
            assert_eq!(ui.app.theme.appearance.accent, preset);
        }
    }
    ui.click("Follow PC accent");
    assert!(ui.app.theme.appearance.follow_pc_accent);
    ui.click("● Blue");
    assert_eq!(ui.app.theme.appearance.accent, Accent::Orange);
    ui.click("Follow PC accent");
    assert!(!ui.app.theme.appearance.follow_pc_accent);
    for (label, expected) in [
        (
            "Freeze & ask what to do (Manual decision)",
            ResponseMode::Manual,
        ),
        (
            "Auto-freeze & auto-quarantine",
            ResponseMode::AutoQuarantine,
        ),
        ("Auto-freeze & prompt to delete", ResponseMode::Prompt),
        (
            "Freeze & ask, then quarantine after 2 minutes",
            ResponseMode::TimedQuarantine,
        ),
    ] {
        ui.click(label);
        assert!(
            matches!(ui.app.sent.pop(), Some(Command::SetResponseMode(mode)) if mode == expected)
        );
        ui.app.data.response_mode = expected;
    }
    ui.click("Clear session trust");
    assert!(matches!(ui.app.sent.pop(), Some(Command::ClearTrust)));
}
