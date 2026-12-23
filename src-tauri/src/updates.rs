//! Signed updates from the project's releases. Builds made without a signing key have no updater.

use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use tauri::{AppHandle, Emitter, Runtime};
use tauri_plugin_updater::UpdaterExt;

#[derive(Serialize)]
pub struct Update {
    version: String,
    notes: Option<String>,
}

pub fn are_available<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.config().plugins.0.contains_key("updater")
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> Result<Option<Update>, String> {
    if !are_available(&app) {
        return Ok(None);
    }
    let found = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    Ok(found.map(|u| Update { version: u.version, notes: u.body }))
}

/// Downloads and installs the newest version, then starts it. Reports progress from 0 to 1.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let found = app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())?;
    let Some(update) = found else { return Ok(()) };
    let loaded = AtomicU64::new(0);
    let progress = |chunk: usize, total: Option<u64>| {
        let loaded = loaded.fetch_add(chunk as u64, Relaxed) + chunk as u64;
        if let Some(total) = total.filter(|t| *t > 0) {
            let _ = app.emit("update", loaded as f64 / total as f64);
        }
    };
    update.download_and_install(progress, || {}).await.map_err(|e| e.to_string())?;
    app.restart()
}
