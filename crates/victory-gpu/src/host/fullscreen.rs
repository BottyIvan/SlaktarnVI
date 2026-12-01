//! The picture over the whole primary screen, without a frame
//! (`VICTORY_FULLSCREEN=1`; off by default): asked of the thread that owns the
//! window, and given up after some seconds. By BottyIvan (pull request 22 of
//! the public repository).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
#[cfg(test)]
use windows::Win32::Foundation::LRESULT;
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

pub(super) fn fullscreen_requested(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|value| value == "1")
}

/// The size of the picture that is shown (its shape counts).
static PICTURE: Mutex<(i32, i32)> = Mutex::new((16, 9));

/// The picture shown is of this size.
pub(super) fn picture_is(width: u32, height: u32) {
    *PICTURE.lock().unwrap_or_else(|e| e.into_inner()) = (width as i32, height as i32);
}

const FULLSCREEN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3);
type FullscreenResponse = std::sync::mpsc::Sender<()>;
type FullscreenPending = std::collections::HashMap<usize, (usize, FullscreenResponse)>;

fn fullscreen_pending() -> &'static Mutex<FullscreenPending> {
    static PENDING: OnceLock<Mutex<FullscreenPending>> = OnceLock::new();
    PENDING.get_or_init(|| Mutex::new(FullscreenPending::new()))
}

fn fullscreen_message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE
        .get_or_init(|| unsafe { RegisterWindowMessageW(w!("SlaktarnVI.BorderlessFullscreen.1")) })
}

pub(super) fn request_fullscreen(hwnd: HWND) -> windows::core::Result<()> {
    request_fullscreen_with_timeout(hwnd, FULLSCREEN_TIMEOUT)
}

fn request_fullscreen_with_timeout(hwnd: HWND, timeout: std::time::Duration) -> windows::core::Result<()> {
    let message = fullscreen_message();
    if message == 0 {
        return Err(windows::core::Error::new(
            windows::Win32::Foundation::E_FAIL,
            "could not register fullscreen window message",
        ));
    }
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    let token = NEXT.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "fullscreen request IDs exhausted"))?;
    let (sender, receiver) = std::sync::mpsc::channel();
    fullscreen_pending().lock().unwrap_or_else(|e| e.into_inner())
        .insert(token, (hwnd.0 as usize, sender));
    if let Err(error) = std::thread::Builder::new().name("fullscreen-watch".into()).spawn(move || {
        match receiver.recv_timeout(timeout) {
            Ok(()) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if fullscreen_pending().lock().unwrap_or_else(|e| e.into_inner()).remove(&token).is_some() {
                    tracing::warn!("borderless fullscreen request was not acknowledged; continuing windowed");
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {}
        }
    }) {
        fullscreen_pending().lock().unwrap_or_else(|e| e.into_inner()).remove(&token);
        return Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, error.to_string()));
    }
    // SAFETY: the message carries only a request ID, not a pointer.
    if let Err(error) = unsafe { PostMessageW(Some(hwnd), message, WPARAM(token), LPARAM(0)) } {
        fullscreen_pending().lock().unwrap_or_else(|e| e.into_inner()).remove(&token);
        return Err(error);
    }
    Ok(())
}

pub(crate) fn fullscreen_window_message(hwnd: HWND, message: u32, token: usize) -> bool {
    handle_fullscreen_window_message(
        hwnd, message, token,
        fullscreen_requested(std::env::var_os("VICTORY_FULLSCREEN").as_deref()),
    )
}

fn handle_fullscreen_window_message(hwnd: HWND, message: u32, token: usize, enabled: bool) -> bool {
    if !enabled || message < 0xc000 || message != fullscreen_message() {
        return false;
    }
    let sender = {
        let mut pending = fullscreen_pending().lock().unwrap_or_else(|e| e.into_inner());
        if !pending.get(&token).is_some_and(|(window, _)| *window == hwnd.0 as usize) {
            return false;
        }
        pending.remove(&token).map(|(_, sender)| sender)
    };
    if let Some(sender) = sender {
        let _ = sender.send(());
        if let Err(error) = borderless_fullscreen(hwnd) {
            tracing::warn!(%error, "borderless fullscreen failed; continuing windowed");
        }
        return true;
    }
    false
}

fn fullscreen_styles(style: u32, ex_style: u32) -> (u32, u32) {
    (
        (style & !(WS_OVERLAPPEDWINDOW.0 | WS_CHILD.0)) | WS_POPUP.0,
        ex_style
            & !(WS_EX_DLGMODALFRAME.0
                | WS_EX_WINDOWEDGE.0
                | WS_EX_CLIENTEDGE.0
                | WS_EX_STATICEDGE.0),
    )
}

/// The biggest rectangle of the shape of `picture` in the middle of `screen`
/// (a shape within a hundredth of the screen's: all of it).
fn fitted(screen: RECT, picture: (i32, i32)) -> Option<RECT> {
    let (sw, sh) = rect_size(screen)?;
    let (pw, ph) = (i64::from(picture.0.max(1)), i64::from(picture.1.max(1)));
    let (w, h) = (i64::from(sw), i64::from(sh));
    if (w * ph - h * pw).abs() * 100 <= h * pw {
        return Some(screen);
    }
    let (fw, fh) = if w * ph > h * pw { (h * pw / ph, h) } else { (w, w * ph / pw) };
    let (fw, fh) = (fw as i32, fh as i32);
    let (left, top) = (screen.left + (sw - fw) / 2, screen.top + (sh - fh) / 2);
    Some(RECT { left, top, right: left + fw, bottom: top + fh })
}

/// A black window over the screen right behind `hwnd`, owned by its thread.
fn black_behind(hwnd: HWND, screen: RECT) {
    const SS_BLACKRECT: u32 = 4;
    let Some((width, height)) = rect_size(screen) else { return };
    // SAFETY: a plain window of the system's own class; it goes with its thread.
    unsafe {
        let made = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"),
            w!(""),
            WS_POPUP | WS_VISIBLE | WINDOW_STYLE(SS_BLACKRECT),
            screen.left,
            screen.top,
            width,
            height,
            None,
            None,
            None,
            None,
        );
        if let Ok(black) = made {
            let _ = SetWindowPos(black, Some(hwnd), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

fn rect_size(rect: RECT) -> Option<(i32, i32)> {
    let width = rect.right.checked_sub(rect.left)?;
    let height = rect.bottom.checked_sub(rect.top)?;
    (width > 0 && height > 0).then_some((width, height))
}

fn window_long(
    hwnd: HWND,
    index: WINDOW_LONG_PTR_INDEX,
    value: Option<isize>,
) -> windows::core::Result<isize> {
    use windows::Win32::Foundation::{GetLastError, SetLastError, WIN32_ERROR};
    // SAFETY: hwnd is the selected window; zero is a valid style or previous style.
    unsafe {
        SetLastError(WIN32_ERROR(0));
        let result = match value {
            Some(value) => SetWindowLongPtrW(hwnd, index, value),
            None => GetWindowLongPtrW(hwnd, index),
        };
        if result == 0 && GetLastError().0 != 0 {
            Err(windows::core::Error::from_thread())
        } else {
            Ok(result)
        }
    }
}

fn borderless_fullscreen(hwnd: HWND) -> windows::core::Result<()> {
    let apply = || -> windows::core::Result<()> {
        // SAFETY: the monitor query and window queries write to initialized structures.
        unsafe {
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            if monitor.0.is_null() {
                return Err(windows::core::Error::new(
                    windows::Win32::Foundation::E_FAIL,
                    "primary monitor not found",
                ));
            }
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                return Err(windows::core::Error::from_thread());
            }
            let monitor = info.rcMonitor;
            // The picture keeps its shape: on a screen of another one it lies
            // in the middle, with black beside it.
            let picture = *PICTURE.lock().unwrap_or_else(|e| e.into_inner());
            let bounds = fitted(monitor, picture).ok_or_else(|| {
                windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "invalid primary monitor bounds")
            })?;
            let (width, height) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
            let mut original_rect = RECT::default();
            GetWindowRect(hwnd, &mut original_rect)?;
            let style = window_long(hwnd, GWL_STYLE, None)?;
            let ex_style = window_long(hwnd, GWL_EXSTYLE, None)?;
            let (new_style, new_ex_style) = fullscreen_styles(style as u32, ex_style as u32);
            window_long(hwnd, GWL_STYLE, Some(new_style as isize))?;
            let result = (|| {
                window_long(hwnd, GWL_EXSTYLE, Some(new_ex_style as isize))?;
                SetWindowPos(
                    hwnd, None, bounds.left, bounds.top, width, height,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                )?;
                let mut actual = RECT::default();
                GetWindowRect(hwnd, &mut actual)?;
                let actual_style = window_long(hwnd, GWL_STYLE, None)? as u32;
                let actual_ex_style = window_long(hwnd, GWL_EXSTYLE, None)? as u32;
                if actual != bounds || fullscreen_styles(actual_style, actual_ex_style) != (actual_style, actual_ex_style) {
                    return Err(windows::core::Error::new(
                        windows::Win32::Foundation::E_FAIL,
                        "window did not retain borderless monitor bounds and styles",
                    ));
                }
                Ok(())
            })();
            if let Err(error) = result {
                let restore_style = window_long(hwnd, GWL_STYLE, Some(style));
                let restore_ex_style = window_long(hwnd, GWL_EXSTYLE, Some(ex_style));
                let restore_position = rect_size(original_rect).map(|(w, h)| {
                    SetWindowPos(
                        hwnd, None, original_rect.left, original_rect.top, w, h,
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                    )
                });
                if restore_style.is_err() || restore_ex_style.is_err() || !matches!(restore_position, Some(Ok(()))) {
                    tracing::warn!(
                        ?restore_style, ?restore_ex_style, ?restore_position,
                        "could not fully restore window after fullscreen failure"
                    );
                }
                return Err(error);
            }
            if bounds != monitor {
                black_behind(hwnd, monitor);
            }
            tracing::info!(left = bounds.left, top = bounds.top, width, height, "presenting borderless on primary monitor");
            Ok(())
        }
    };
    apply()
}

#[cfg(test)]
mod fullscreen_tests {
    use super::*;
    use std::ffi::OsStr;

    static REQUEST_TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn fullscreen_request_does_not_block_the_window_thread() {
        let _test = REQUEST_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (window_tx, window_rx) = std::sync::mpsc::channel();
        let (start_tx, start_rx) = std::sync::mpsc::channel();
        let (applied_tx, applied_rx) = std::sync::mpsc::channel();
        extern "system" fn test_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
            if handle_fullscreen_window_message(hwnd, message, wparam.0, true) {
                return LRESULT(1);
            }
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
        let owner = std::thread::spawn(move || {
            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0), w!("STATIC"), w!("test"),
                    WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, None, None, None, None,
                )
            }.unwrap();
            unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, test_proc as *const () as isize) };
            window_tx.send(hwnd.0 as usize).unwrap();
            start_rx.recv().unwrap();
            let mut message = MSG::default();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while std::time::Instant::now() < deadline {
                if unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                    if message.message == fullscreen_message() {
                        assert!(!handle_fullscreen_window_message(hwnd, message.message, message.wParam.0, false));
                        assert!(!handle_fullscreen_window_message(HWND::default(), message.message, message.wParam.0, true));
                    }
                    unsafe { DispatchMessageW(&message) };
                }
                if window_long(hwnd, GWL_STYLE, None).unwrap() as u32 & WS_POPUP.0 != 0 {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let applied = window_long(hwnd, GWL_STYLE, None).unwrap() as u32 & WS_POPUP.0 != 0;
            applied_tx.send(applied).unwrap();
            unsafe { DestroyWindow(hwnd) }.unwrap();
        });
        let hwnd = window_rx.recv().unwrap();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let result = request_fullscreen(HWND(hwnd as *mut _));
            done_tx.send(result.map_err(|e| e.to_string())).unwrap();
        });
        let result = done_rx.recv_timeout(std::time::Duration::from_secs(1));
        start_tx.send(()).unwrap();
        assert!(applied_rx.recv_timeout(std::time::Duration::from_secs(8)).unwrap());
        worker.join().unwrap();
        owner.join().unwrap();
        assert!(result.unwrap().is_ok(), "request must return while the window thread is blocked");
    }

    #[test]
    fn fullscreen_request_expires_if_the_window_thread_does_not_answer() {
        let _test = REQUEST_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (window_tx, window_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (applied_tx, applied_rx) = std::sync::mpsc::channel();
        let owner = std::thread::spawn(move || {
            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0), w!("STATIC"), w!("test"),
                    WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, None, None, None, None,
                )
            }.unwrap();
            window_tx.send(hwnd.0 as usize).unwrap();
            release_rx.recv().unwrap();
            let mut message = MSG::default();
            assert!(unsafe { PeekMessageW(&mut message, Some(hwnd), fullscreen_message(), fullscreen_message(), PM_REMOVE) }.as_bool());
            applied_tx.send(handle_fullscreen_window_message(hwnd, message.message, message.wParam.0, true)).unwrap();
            unsafe { DestroyWindow(hwnd) }.unwrap();
        });
        let hwnd = window_rx.recv().unwrap();
        request_fullscreen_with_timeout(HWND(hwnd as *mut _), std::time::Duration::from_millis(50)).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !fullscreen_pending().lock().unwrap_or_else(|e| e.into_inner()).is_empty()
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        release_tx.send(()).unwrap();
        let applied = applied_rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        owner.join().unwrap();
        assert!(!applied, "an expired request must not change the window");
    }

    #[test]
    fn fullscreen_message_is_ignored_without_an_enabled_request() {
        let _test = REQUEST_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert!(!fullscreen_window_message(
            HWND::default(),
            fullscreen_message(),
            0
        ));
    }

    #[test]
    fn window_proc_honors_fullscreen_environment() {
        const CHILD: &str = "VICTORY_FULLSCREEN_TEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let enabled = fullscreen_requested(std::env::var_os("VICTORY_FULLSCREEN").as_deref());
            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0), w!("STATIC"), w!("test"),
                    WS_OVERLAPPEDWINDOW, 0, 0, 100, 100, None, None, None, None,
                )
            }.unwrap();
            unsafe { SetWindowLongPtrW(hwnd, GWLP_WNDPROC, super::super::window_proc as *const () as isize) };
            request_fullscreen(hwnd).unwrap();
            let mut message = MSG::default();
            assert!(unsafe { PeekMessageW(&mut message, Some(hwnd), fullscreen_message(), fullscreen_message(), PM_REMOVE) }.as_bool());
            unsafe { DispatchMessageW(&message) };
            let popup = window_long(hwnd, GWL_STYLE, None).unwrap() as u32 & WS_POPUP.0 != 0;
            unsafe { DestroyWindow(hwnd) }.unwrap();
            assert_eq!(popup, enabled);
            return;
        }
        for value in ["0", "1"] {
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "host::fullscreen::fullscreen_tests::window_proc_honors_fullscreen_environment"])
                .env(CHILD, "1")
                .env("VICTORY_FULLSCREEN", value)
                .status()
                .unwrap();
            assert!(status.success(), "fullscreen={value}: {status}");
        }
    }

    #[test]
    fn only_one_enables_fullscreen() {
        assert!(fullscreen_requested(Some(OsStr::new("1"))));
        for value in [
            None,
            Some(OsStr::new("0")),
            Some(OsStr::new("")),
            Some(OsStr::new("true")),
        ] {
            assert!(!fullscreen_requested(value));
        }
    }

    #[test]
    fn popup_removes_decorations_and_keeps_visibility() {
        let (style, ex_style) = fullscreen_styles(
            (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0,
            (WS_EX_CLIENTEDGE | WS_EX_WINDOWEDGE | WS_EX_TOPMOST).0,
        );
        assert_eq!(style & WS_OVERLAPPEDWINDOW.0, 0);
        assert_ne!(style & WS_POPUP.0, 0);
        assert_ne!(style & WS_VISIBLE.0, 0);
        assert_eq!(ex_style & (WS_EX_CLIENTEDGE | WS_EX_WINDOWEDGE).0, 0);
        assert_ne!(ex_style & WS_EX_TOPMOST.0, 0);
    }

    /// The picture keeps its shape, in the middle.
    #[test]
    fn the_picture_keeps_its_shape() {
        let screen = |w, h| RECT { left: 0, top: 0, right: w, bottom: h };
        assert_eq!(fitted(screen(2560, 1440), (1920, 1080)), Some(screen(2560, 1440)));
        assert_eq!(fitted(screen(3440, 1440), (2560, 1440)), Some(RECT { left: 440, top: 0, right: 3000, bottom: 1440 }));
        assert_eq!(fitted(screen(1920, 1200), (1920, 1080)), Some(RECT { left: 0, top: 60, right: 1920, bottom: 1140 }));
        assert_eq!(fitted(screen(1366, 768), (1280, 720)), Some(screen(1366, 768)), "nearly 16:9");
        assert_eq!(fitted(screen(0, 768), (1280, 720)), None);
    }

    #[test]
    fn bounds_must_be_positive_and_not_overflow() {
        assert_eq!(
            rect_size(RECT { left: -100, top: 20, right: 1820, bottom: 1100 }),
            Some((1920, 1080))
        );
        assert_eq!(rect_size(RECT { left: 0, top: 0, right: 0, bottom: 10 }), None);
        assert_eq!(
            rect_size(RECT { left: i32::MIN, top: 0, right: i32::MAX, bottom: 1 }),
            None
        );
    }
}
