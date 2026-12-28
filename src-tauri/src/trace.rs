//! Temporary: says where the time goes between a question of the interface and its answer.

use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::AppHandle;

static LINES: Mutex<Vec<(f64, String)>> = Mutex::new(vec![]);

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs_f64() * 1000.0
}

pub fn note(at: f64, what: String) {
    LINES.lock().unwrap().push((at, what));
}

/// Notes work that took longer than usual.
pub fn since(start: f64, what: impl FnOnce() -> String) {
    let took = now() - start;
    if took > 30.0 {
        note(start, format!("{} took {took:.0}", what()));
    }
}

/// Asks the main thread for a sign of life all the time.
pub fn watch(app: AppHandle) {
    std::thread::spawn(move || loop {
        let start = now();
        let (tell, told) = std::sync::mpsc::channel();
        let _ = app.run_on_main_thread(move || drop::<std::sync::mpsc::Sender<()>>(tell));
        // Nothing is sent, but the other end goes away.
        if told.recv_timeout(Duration::from_millis(120)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            #[cfg(windows)]
            snapshot();
            let _ = told.recv();
        }
        since(start, || "main thread".into());
        std::thread::sleep(Duration::from_millis(10));
    });
}

/// Writes down what every thread is doing right now.
#[cfg(windows)]
fn snapshot() {
    use std::os::windows::io::AsRawHandle;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Diagnostics::Debug::{MiniDumpNormal, MiniDumpWriteDump};
    use windows::Win32::System::Threading::GetCurrentProcess;
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let Some(folder) = std::env::var_os("SNAPSHOTS") else { return };
    let start = now();
    let number = COUNT.fetch_add(1, Relaxed);
    if number >= 12 {
        return;
    }
    let path = std::path::Path::new(&folder).join(format!("{}-{number}.dmp", std::process::id()));
    let Ok(file) = std::fs::File::create(&path) else { return };
    // SAFETY: the process and the file are open.
    let done = unsafe {
        MiniDumpWriteDump(GetCurrentProcess(), std::process::id(), HANDLE(file.as_raw_handle()), MiniDumpNormal, None, None, None)
    };
    note(start, format!("SNAPSHOT {} {:?} took {:.0}", path.display(), done, now() - start));
}

#[tauri::command]
pub fn trace() -> Vec<(f64, String)> {
    std::mem::take(&mut LINES.lock().unwrap())
}

/// Puts the mouse pointer somewhere on the screen.
#[tauri::command]
pub fn pointer(x: i32, y: i32) {
    #[cfg(windows)]
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::SetCursorPos(x, y) };
    #[cfg(not(windows))]
    let _ = (x, y);
}

/// Notes every window of this app and its web view that is shown, hidden or moved.
#[cfg(windows)]
pub fn windows() {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn seen(_: HWINEVENTHOOK, event: u32, window: HWND, object: i32, _: i32, _: u32, _: u32) {
        if object != OBJID_WINDOW.0 {
            return;
        }
        let what = match event {
            EVENT_OBJECT_CREATE => "created",
            EVENT_OBJECT_DESTROY => "destroyed",
            EVENT_OBJECT_SHOW => "shown",
            EVENT_OBJECT_HIDE => "hidden",
            EVENT_OBJECT_REORDER => "reordered",
            EVENT_OBJECT_LOCATIONCHANGE => "moved",
            _ => return,
        };
        let (mut name, mut place, mut process) = ([0; 64], RECT::default(), 0);
        let length = GetClassNameW(window, &mut name) as usize;
        let _ = GetWindowRect(window, &mut place);
        GetWindowThreadProcessId(window, Some(&mut process));
        let name = String::from_utf16_lossy(&name[..length]);
        let whose = if process == std::process::id() { "app" } else { "other" };
        let RECT { left, top, right, bottom } = place;
        note(now(), format!("WINDOW {what}: {name} of {whose} at {left},{top} to {right},{bottom}"));
    }
    std::thread::spawn(|| unsafe {
        SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(seen), 0, 0, WINEVENT_OUTOFCONTEXT);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    });
}
