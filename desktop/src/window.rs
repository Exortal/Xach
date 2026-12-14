use eframe::{AppCreator, EframeWinitApplication, NativeOptions, UserEvent};
use std::cell::Cell;
use winit::{
    application::ApplicationHandler,
    event::{StartCause, WindowEvent},
    event_loop::{ActiveEventLoop, DeviceEvents, EventLoop},
    window::WindowId,
};

pub fn run(name: &str, mut options: NativeOptions, create: AppCreator<'_>) -> eframe::Result {
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    if let Some(configure) = options.event_loop_builder.take() {
        configure(&mut builder);
    }
    let event_loop = builder.build()?;
    // Xach uses window pointer events. Raw mouse deltas also trigger eframe
    // redraws when the pointer is outside the dashboard, including title-bar drags.
    event_loop.listen_device_events(DeviceEvents::Never);

    // create_native doesn't expose the renderer's startup result.
    let started = Cell::new(false);
    let app = eframe::create_native(
        name,
        options,
        Box::new(|cc| {
            let app = create(cc)?;
            started.set(true);
            Ok(app)
        }),
        &event_loop,
    );
    event_loop.run_app(&mut Dashboard(app))?;
    if !started.get() {
        return Err(eframe::Error::AppCreation(
            "Could not open the dashboard".into(),
        ));
    }
    Ok(())
}

struct Dashboard<'a>(EframeWinitApplication<'a>);

fn forward_to_dashboard(event: &WindowEvent) -> bool {
    // Windows can move the existing surface. eframe reads the current
    // position on its next frame. Resize and DPI changes still need a frame.
    !matches!(event, WindowEvent::Moved(_))
}

impl ApplicationHandler<UserEvent> for Dashboard<'_> {
    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if forward_to_dashboard(&event) {
            self.0.window_event(el, id, event);
        }
    }

    fn new_events(&mut self, el: &ActiveEventLoop, cause: StartCause) {
        self.0.new_events(el, cause);
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        self.0.resumed(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        self.0.user_event(el, event);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.0.about_to_wait(el);
    }

    fn suspended(&mut self, el: &ActiveEventLoop) {
        self.0.suspended(el);
    }

    fn exiting(&mut self, el: &ActiveEventLoop) {
        self.0.exiting(el);
    }

    fn memory_warning(&mut self, el: &ActiveEventLoop) {
        self.0.memory_warning(el);
    }
}

#[test]
fn moving_the_window_skips_redraws_but_keeps_dashboard_events() {
    use winit::event::DeviceId;

    assert!(!forward_to_dashboard(&WindowEvent::Moved((120, 80).into())));
    for event in [
        WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: (120., 80.).into(),
        },
        WindowEvent::Resized((990, 700).into()),
        WindowEvent::RedrawRequested,
        WindowEvent::CloseRequested,
    ] {
        assert!(forward_to_dashboard(&event), "{event:?}");
    }
}
