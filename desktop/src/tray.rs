use aba_engine::Snapshot;
use std::sync::mpsc::{self, Receiver};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

#[derive(Clone, Copy)]
pub enum Action {
    Open,
    Toggle,
    Exit,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Status {
    tooltip: &'static str,
    monitoring: Option<bool>,
}

impl From<&Snapshot> for Status {
    fn from(data: &Snapshot) -> Self {
        let (tooltip, monitoring) = if data.error.is_some() {
            ("Xach • Monitoring stopped", None)
        } else if data.slots.is_empty() {
            ("Xach • Starting", None)
        } else if !data.enabled {
            ("Xach • Monitoring paused", Some(false))
        } else if data.health().limited() {
            ("Xach • Coverage limited", Some(true))
        } else {
            ("Xach • Monitoring active", Some(true))
        };
        Self {
            tooltip,
            monitoring,
        }
    }
}

pub struct Tray {
    icon: TrayIcon,
    toggle: MenuItem,
    actions: Receiver<Action>,
    #[cfg(all(test, debug_assertions))]
    menu: Menu,
    status: Option<Status>,
}

impl Tray {
    // Construct once on the thread running the Windows message loop. The
    // event handlers are process-wide, so worker retries reuse this tray.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self, Box<dyn std::error::Error>> {
        let open = MenuItem::new("Open Xach", true, None);
        let toggle = MenuItem::new("Pause monitoring", false, None);
        let exit = MenuItem::new("Exit Xach", true, None);
        let menu = Menu::with_items(&[&open, &toggle, &PredefinedMenuItem::separator(), &exit])?;
        let size = xach::tray_size();
        let image = Icon::from_resource(1, Some((size, size))).or_else(|_| {
            let icon = super::brand::app_icon()?;
            Ok::<_, Box<dyn std::error::Error>>(Icon::from_rgba(
                icon.rgba,
                icon.width,
                icon.height,
            )?)
        })?;
        let icon = TrayIconBuilder::new()
            .with_icon(image)
            .with_tooltip("Xach")
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(false)
            .build()?;
        let (sender, actions) = mpsc::channel();
        let wake = cc.egui_ctx.clone();
        let native_wake = xach::dashboard_wake(cc);
        let send = move |action| {
            if sender.send(action).is_ok() {
                native_wake(matches!(action, Action::Exit));
                wake.request_repaint();
            }
        };
        let click = send.clone();
        TrayIconEvent::set_event_handler(Some(move |event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                click(Action::Open);
            }
        }));
        let open_id = open.id().clone();
        let toggle_id = toggle.id().clone();
        let exit_id = exit.id().clone();
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if event.id == open_id {
                send(Action::Open);
            } else if event.id == toggle_id {
                send(Action::Toggle);
            } else if event.id == exit_id {
                send(Action::Exit);
            }
        }));
        Ok(Self {
            icon,
            toggle,
            actions,
            #[cfg(all(test, debug_assertions))]
            menu,
            status: None,
        })
    }

    pub fn next(&self) -> Option<Action> {
        self.actions.try_recv().ok()
    }

    #[cfg(all(test, debug_assertions))]
    pub fn select(&self, frame: &eframe::Frame, index: i32) -> std::thread::JoinHandle<bool> {
        xach::invoke_tray_item(frame, &self.icon, &self.menu, index)
    }

    pub fn sync(&mut self, data: &Snapshot, verify: bool) -> bool {
        let status = Status::from(data);
        // Verify that Explorer still accepts updates before hiding the window.
        if (verify || self.status != Some(status))
            && self.icon.set_tooltip(Some(status.tooltip)).is_err()
        {
            self.status = None;
            return false;
        }
        if self.status != Some(status) {
            self.toggle.set_enabled(status.monitoring.is_some());
            self.toggle.set_text(if status.monitoring == Some(false) {
                "Resume monitoring"
            } else {
                "Pause monitoring"
            });
            self.status = Some(status);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_and_errors_never_offer_monitor_controls() {
        let mut data = Snapshot::default();
        assert_eq!(Status::from(&data).monitoring, None);
        data.error = Some("Unavailable".into());
        assert_eq!(Status::from(&data).monitoring, None);
        assert_eq!(Status::from(&data).tooltip, "Xach • Monitoring stopped");
    }
}
