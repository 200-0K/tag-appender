//! Signed updates from the project's releases. Builds made without a signing key have no updater.

use crate::player::Player;
use crate::state::App;
use anyhow::{Context, Result};
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use tauri::{AppHandle, Emitter, Manager, Runtime};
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
    let found = find(&app).await.map_err(|e| e.to_string())?;
    Ok(found.map(|u| Update { version: u.version, notes: u.body }))
}

/// Downloads and installs the newest version, then starts it. Reports progress from 0 to 1.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    install(&app).await.map_err(|e| e.to_string())
}

async fn find(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>> {
    // On Windows the installer starts the app again. It would repeat how the app was started, see `restart_args`.
    let own_args = installer_args(&restart_args(app)?);
    let updater = app.updater_builder().restart_after_install(false).installer_args(own_args).build()?;
    Ok(updater.check().await?)
}

async fn install(app: &AppHandle) -> Result<()> {
    let state = app.state::<App>();
    drop(state.idle()?);
    let Some(update) = find(app).await? else { return Ok(()) };
    let loaded = AtomicU64::new(0);
    let progress = |chunk: usize, total: Option<u64>| {
        let loaded = loaded.fetch_add(chunk as u64, Relaxed) + chunk as u64;
        if let Some(total) = total.filter(|t| *t > 0) {
            let _ = app.emit("update", loaded as f64 / total as f64);
        }
    };
    let package = update.download(progress, || {}).await?;
    app.state::<Player>().quit().await;
    // Nothing may change files from here on. On Windows, installing ends this process.
    let _idle = state.idle()?;
    update.install(package)?;
    app.cleanup_before_exit();
    let mut env = app.env();
    env.args_os.truncate(1);
    env.args_os.extend(restart_args(app)?.into_iter().map(Into::into));
    tauri::process::restart(&env)
}

/// What the new version is started with. Repeating the original arguments would open the folder given back then again,
/// and look for the data in the wrong place, because the installer runs in another folder.
fn restart_args(app: &AppHandle) -> Result<Vec<String>> {
    let state = app.state::<App>();
    let data = state.data_file.parent().context("The data has no folder.")?;
    let usual = app.path().app_data_dir()?;
    Ok(if data == usual { vec![] } else { vec!["--current".into(), format!("--data={}", data.display())] })
}

/// The installer only takes a single text, in which Windows programs find their arguments by spaces and quotes.
fn installer_args(app_args: &[String]) -> Vec<String> {
    let quoted = app_args.iter().map(|arg| {
        if !arg.contains(' ') {
            return arg.clone();
        }
        // A backslash before the last quote would make it part of the text.
        let backslashes = arg.len() - arg.trim_end_matches('\\').len();
        format!("\"{arg}{}\"", "\\".repeat(backslashes))
    });
    ["/R".into(), "/ARGS".into()].into_iter().chain(quoted).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_with_spaces_reach_the_new_version() {
        let args = |list: &[&str]| installer_args(&list.iter().map(|a| a.to_string()).collect::<Vec<_>>()).join(" ");
        assert_eq!(args(&[]), "/R /ARGS");
        assert_eq!(args(&["--current", r"--data=D:\tags"]), r"/R /ARGS --current --data=D:\tags");
        assert_eq!(args(&["--current", r"--data=D:\my tags\"]), r#"/R /ARGS --current "--data=D:\my tags\\""#);
    }
}
