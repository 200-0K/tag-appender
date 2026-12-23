//! The window has no system frame, so the interface draws the maximize button. Windows 11 offers its window layouts
//! only on a button it knows of. An invisible window over the button tells Windows about it, and passes on what the
//! mouse does there.

use crate::player::Bounds;
use anyhow::{Context, Result};
use std::cell::Cell;
use tauri::{AppHandle, Emitter, Manager};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct MaximizeButton(isize);

struct Mouse {
    app: AppHandle,
    over: Cell<bool>,
}

/// Has to run on the main thread, which is the one that windows belong to.
pub fn create(app: &AppHandle) -> Result<()> {
    let parent = app.get_webview_window("main").context("no window")?.hwnd()?.0;
    let class = WNDCLASSW { lpfnWndProc: Some(answer), lpszClassName: w!("TagAppenderMaximize"), ..Default::default() };
    // SAFETY: the parent is our own main window, and `answer` takes over the `Mouse` when the window is created.
    let window = unsafe {
        RegisterClassW(&class);
        let window = CreateWindowExW(
            WS_EX_NOPARENTNOTIFY,
            class.lpszClassName,
            w!(""),
            WS_CHILD | WS_CLIPSIBLINGS,
            0,
            0,
            1,
            1,
            Some(HWND(parent as *mut _)),
            None,
            None,
            None,
        )?;
        let mouse = Box::new(Mouse { app: app.clone(), over: Cell::new(false) });
        SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(mouse) as isize);
        window
    };
    app.manage(MaximizeButton(window.0 as isize));
    Ok(())
}

impl MaximizeButton {
    pub fn place(&self, b: Bounds) {
        let window = HWND(self.0 as *mut _);
        // SAFETY: the window belongs to this process and lives as long as the main window.
        let _ = unsafe { SetWindowPos(window, Some(HWND_TOP), b.x, b.y, b.width, b.height, SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }
}

unsafe extern "system" fn answer(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let mouse = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut Mouse;
    let tell = |what: &str| {
        if let Some(mouse) = mouse.as_ref() {
            let _ = mouse.app.emit("maximize", what);
        }
    };
    match message {
        WM_NCHITTEST => return LRESULT(HTMAXBUTTON as isize),
        WM_NCMOUSEMOVE => {
            if mouse.as_ref().is_some_and(|m| !m.over.replace(true)) {
                tell("over");
                let mut leave = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE | TME_NONCLIENT,
                    hwndTrack: window,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut leave);
            }
        }
        WM_NCMOUSELEAVE => {
            if let Some(mouse) = mouse.as_ref() {
                mouse.over.set(false);
            }
            tell("out");
        }
        // Windows would start to draw its own button.
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK => return LRESULT(0),
        WM_NCLBUTTONUP => {
            tell("click");
            return LRESULT(0);
        }
        // There is nothing to draw, so the interface below stays visible.
        WM_ERASEBKGND => return LRESULT(1),
        WM_NCDESTROY if !mouse.is_null() => {
            SetWindowLongPtrW(window, GWLP_USERDATA, 0);
            drop(Box::from_raw(mouse));
        }
        _ => {}
    }
    DefWindowProcW(window, message, wparam, lparam)
}
