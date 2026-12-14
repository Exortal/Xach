use super::*;
use aba_engine::{Check, TestReport};

impl App {
    pub(super) fn diagnostics(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        ui.horizontal_wrapped(|ui| {
            if self.testing {
                ui.spinner();
                body(ui, "Checking a temporary file…");
            } else if ui
                .add(Button::new(text("Run self-test", 14.5, p.accent).strong()).frame(false))
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(
                    "Open a harmless test file and check whether Windows reports it to Xach.",
                )
                .clicked()
            {
                self.send(Command::Test);
            }
            if self.inspect.is_none() && self.data.frozen.is_none() && link(ui, "Preview alert") {
                self.preview = true;
            }
        });
        if self.testing {
            return;
        }
        let (Some((_, report)), Some((time, passed))) =
            (&self.data.last_report, self.data.last_test)
        else {
            return;
        };
        ui.horizontal_wrapped(|ui| {
            let (label, color) = if passed {
                ("Self-test passed", p.accent)
            } else {
                ("Last self-test failed", p.amber)
            };
            ui.label(text(label, 14.5, color).strong());
            body(ui, &local_time(time));
            if link(
                ui,
                if self.show_report {
                    "Hide report"
                } else {
                    "Show report"
                },
            ) {
                self.show_report = !self.show_report;
            }
        });
        if self.show_report {
            Frame::new()
                .fill(p.paper)
                .corner_radius(9)
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    report_rows(ui, report);
                    if !self.data.enabled {
                        ui.label(text("Monitoring is still paused.", 14., p.amber));
                    }
                });
        }
    }

    pub(super) fn alert_preview(&mut self, ctx: &Context) {
        let modal = Modal::new(Id::new("alert-preview")).show(ctx, |ui| {
            let p = palette(ui);
            ui.set_width(440.);
            title(ui, "Alert preview");
            body(ui, "Example only. Nothing was opened, paused or added to History.");
            ui.add_space(10.);
            ui.label(text(format!("{}  File access signaled · Account export", icon::WARNING_CIRCLE), 18., p.amber).strong());
            ui.monospace("accounts.csv");
            ui.separator();
            ui.label(text("Observed file holder", 16., p.ink).strong());
            ui.monospace(r"C:\Example\SampleApp.exe");
            body(ui, "PID 1234   ·   Example process");
            body(ui, "This app had the decoy open. That alone doesn't prove it caused the alert or that it's harmful.");
            ui.separator();
            body(ui, "In a real alert, check the app name and location before acting. If Xach can verify the app, you'll see the available response options here.");
            ui.add_space(8.);
            button(ui, "Close preview", true)
        });
        if modal.inner || modal.should_close() {
            self.preview = false;
        }
    }
}

pub(super) fn report_rows(ui: &mut Ui, report: &TestReport) {
    let p = palette(ui);
    for (label, check) in report.checks() {
        let (result, color) = match check {
            Check::Passed => ("Passed", p.accent),
            Check::Failed(_) => ("Failed", p.amber),
            Check::Skipped => ("Skipped", p.sub),
        };
        ui.horizontal(|ui| {
            ui.label(text(label, 14.5, p.ink));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(text(result, 14., color).strong());
            });
        });
        if let Check::Failed(reason) = check {
            ui.add(Label::new(text(reason, 14., p.amber)).wrap());
        }
    }
    ui.separator();
    if report.passed() {
        body(
            ui,
            "Xach detected its own test file opening. No alert was needed.",
        );
    } else {
        body(
            ui,
            "Xach couldn't complete every check. Review the failed steps above and run the test again.",
        );
    }
    body(
        ui,
        "This checks local file detection only. It doesn't test malware blocking, freezing or quarantine.",
    );
}
