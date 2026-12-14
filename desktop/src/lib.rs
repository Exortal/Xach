//! Windows shell integration for the Xach dashboard.
#![deny(unsafe_op_in_unsafe_fn)]

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND, WAIT_OBJECT_0},
    System::LibraryLoader::GetModuleHandleW,
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    UI::{
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        Shell::SetCurrentProcessExplicitAppUserModelID,
        WindowsAndMessaging::*,
    },
};

/// Reopening an installed shortcut should wake the existing monitor, even
/// when its window is hidden. The event belongs to this Windows session.
pub struct Reopen(OwnedHandle);

impl Reopen {
    pub fn connect() -> std::io::Result<Option<Self>> {
        Self::named(r"Local\Exortal.Xach.Open")
    }

    fn named(name: &str) -> std::io::Result<Option<Self>> {
        let name: Vec<_> = name.encode_utf16().chain([0]).collect();
        // SAFETY: The name is terminated. Use default security and an auto-reset
        // event. Each successful call returns a new handle we own.
        unsafe {
            let raw = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
            if raw.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let existing = GetLastError() == ERROR_ALREADY_EXISTS;
            let event = Self(OwnedHandle::from_raw_handle(raw));
            if !existing {
                return Ok(Some(event));
            }
            if SetEvent(raw) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(None)
        }
    }

    fn wait(&self, timeout: u32) -> bool {
        // SAFETY: The event handle remains owned for the entire wait.
        unsafe { WaitForSingleObject(self.0.as_raw_handle(), timeout) == WAIT_OBJECT_0 }
    }

    pub fn listen(self, wake: impl Fn() + Send + 'static) -> std::sync::mpsc::Receiver<()> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            while self.wait(INFINITE) && tx.send(()).is_ok() {
                wake();
            }
        });
        rx
    }
}

#[test]
fn shortcut_signals_first_launch_once() -> std::io::Result<()> {
    let name = format!(r"Local\Xach.Test.{}", std::process::id());
    let first = Reopen::named(&name)?.ok_or(std::io::ErrorKind::AlreadyExists)?;
    assert!(!first.wait(0));
    assert!(Reopen::named(&name)?.is_none());
    assert!(first.wait(1000));
    assert!(!first.wait(0));
    drop(first);
    assert!(Reopen::named(&name)?.is_some());
    Ok(())
}

pub fn set_app_identity() -> bool {
    // SAFETY: Static, null-terminated UTF-16 string matching the installer shortcuts.
    unsafe { SetCurrentProcessExplicitAppUserModelID(windows_sys::w!("Xach.Desktop")) >= 0 }
}

fn window(frame: &impl HasWindowHandle) -> Option<HWND> {
    let RawWindowHandle::Win32(handle) = frame.window_handle().ok()?.as_raw() else {
        return None;
    };
    Some(handle.hwnd.get() as HWND)
}

pub fn request_exit(frame: &impl HasWindowHandle) -> bool {
    let Some(hwnd) = window(frame) else {
        return false;
    };
    // SAFETY: The frame owns the live root window. WM_CLOSE carries no pointers
    // and lets the event loop drop the tray and join the monitor normally.
    unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0 }
}

/// Windows skips ordinary invalidations for hidden windows. Deliver a frame
/// through winit even when Explorer is the only visible part of Xach.
pub fn dashboard_wake(
    frame: &impl HasWindowHandle,
) -> impl Fn(bool) + Clone + Send + Sync + 'static {
    let root = window(frame).map(|h| h as usize);
    move |close| {
        let Some(root) = root else { return };
        let hwnd = root as HWND;
        // SAFETY: No pointers are posted. A stale or foreign HWND is ignored.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != std::process::id() {
                return;
            }
            if close {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                PostMessageW(hwnd, WM_PAINT, 0, 0);
            }
        }
    }
}

pub fn tray_size() -> u32 {
    // SAFETY: Queries a system metric without any output pointers.
    unsafe { GetSystemMetrics(SM_CXSMICON).max(16) as u32 }
}

/// Bind both icon sizes to the actual dashboard, even when it lacks focus.
pub fn set_window_icons(frame: &impl HasWindowHandle) -> bool {
    let Some(hwnd) = window(frame) else {
        return false;
    };
    // SAFETY: The borrowed frame lives through both synchronous messages.
    // Resource 1 is embedded by build.rs. Windows owns the shared HICONs.
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let dpi = GetDpiForWindow(hwnd);
        if module.is_null() || dpi == 0 {
            return false;
        }
        for (kind, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let size = GetSystemMetricsForDpi(metric, dpi);
            let icon = LoadImageW(module, 1usize as _, IMAGE_ICON, size, size, LR_SHARED);
            if icon.is_null() {
                return false;
            }
            SendMessageW(hwnd, WM_SETICON, kind as usize, icon as isize);
            if SendMessageW(hwnd, WM_GETICON, kind as usize, 0) != icon as isize {
                return false;
            }
        }
    }
    true
}

#[cfg(debug_assertions)]
pub fn is_visible(frame: &impl HasWindowHandle) -> bool {
    // SAFETY: The handle is borrowed from the live test frame.
    window(frame).is_some_and(|hwnd| unsafe { IsWindowVisible(hwnd) != 0 })
}

#[cfg(debug_assertions)]
pub fn invoke_tray_item(
    frame: &impl HasWindowHandle,
    tray: &tray_icon::TrayIcon,
    menu: &tray_icon::menu::Menu,
    index: i32,
) -> std::thread::JoinHandle<bool> {
    use tray_icon::menu::ContextMenu;
    let root = window(frame).map(|hwnd| hwnd as usize);
    let target = tray.window_handle() as usize;
    // SAFETY: The borrowed test tray owns the popup menu.
    let id = unsafe { GetMenuItemID(menu.hpopupmenu() as _, index) };
    std::thread::spawn(move || {
        // Wait for egui to apply Visible(false) and stop rendering.
        let Some(root) = root else { return false };
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            // SAFETY: Query only, no pointers.
            if unsafe { IsWindowVisible(root as HWND) == 0 } {
                break;
            }
        }
        // SAFETY: Only send a pointer-free command to our own test window.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(target as HWND, &mut pid);
            pid == std::process::id()
                && id != u32::MAX
                && IsWindowVisible(root as HWND) == 0
                && PostMessageW(target as HWND, WM_COMMAND, id as usize, 0) != 0
        }
    })
}
