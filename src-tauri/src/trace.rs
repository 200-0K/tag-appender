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
        let _ = app.run_on_main_thread(move || drop(tell.send(())));
        let _ = told.recv();
        since(start, || "main thread".into());
        std::thread::sleep(Duration::from_millis(10));
    });
}

#[tauri::command]
pub fn trace() -> Vec<(f64, String)> {
    std::mem::take(&mut LINES.lock().unwrap())
}
