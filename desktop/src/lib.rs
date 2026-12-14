//! Windows shell integration for the Xach dashboard.
#![deny(unsafe_op_in_unsafe_fn)]

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::HWND,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        Shell::SetCurrentProcessExplicitAppUserModelID,
        WindowsAndMessaging::*,
    },
};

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
