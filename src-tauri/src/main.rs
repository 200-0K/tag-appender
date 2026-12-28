#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clip;
mod commands;
mod drawings;
mod hdr;
mod media;
mod player;
#[cfg(windows)]
mod snap;
mod state;
#[cfg(target_os = "linux")]
mod stream;
mod trace;
mod updates;
mod waves;

use anyhow::{ensure, Context, Result};
use commands::plural;
use serde_json::json;
use state::App;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tag_core::store::Store;
use tag_core::{import, ops};
use tauri::webview::Color;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

/// Keeps a second instance away from the same data. Released when the app ends, however it ends.
struct DataLock(#[allow(dead_code)] File);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Like a portable app, it can keep its data in a folder of your choice: --data=folder, or --current for the one it
    // is started from.
    let own_data = match args.iter().find_map(|a| a.strip_prefix("--data=")) {
        Some(folder) => Some(PathBuf::from(folder)),
        None => args.iter().any(|a| a == "--current").then(|| PathBuf::from(".")),
    };
    let folder = args.iter().find(|a| !a.starts_with("--")).map(PathBuf::from);

    let mut builder = tauri::Builder::default();
    if own_data.is_none() {
        // Starting the app again brings the open window to the front instead.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            if let Some(folder) = args.iter().skip(1).find(|a| !a.starts_with("--")) {
                let app = app.state::<App>();
                let _ = commands::startup_folder(&app, &Path::new(&cwd).join(folder)).and_then(|id| app.open(id));
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize().and_then(|()| window.set_focus());
            }
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("media", media::answer)
        .setup(move |app| {
            let handle = app.handle().clone();
            trace::watch(handle.clone());
            #[cfg(windows)]
            trace::windows();
            if let Err(e) = start(&handle, own_data.as_deref(), folder.as_deref()) {
                handle.dialog().message(format!("{e:#}")).kind(MessageDialogKind::Error).title("Tag Appender").blocking_show();
                handle.exit(1);
            }
            Ok(())
        })
        .invoke_handler(|invoke| {
            trace::note(trace::now(), format!("{} came", invoke.message.command()));
            let handler: fn(tauri::ipc::Invoke) -> bool = tauri::generate_handler![
                trace::trace,
                trace::pointer,
                commands::boot,
                commands::set_setting,
                commands::save_workspace,
                commands::add_workspace,
                commands::delete_workspace,
                commands::open_workspace,
                commands::pick_folder,
                commands::go,
                commands::include,
                commands::has_file,
                commands::selection_tags,
                commands::rows,
                commands::rows_on_screen,
                commands::set_filter,
                commands::sort,
                commands::count_with_tag,
                commands::set_bookmark,
                commands::history,
                commands::clear_history,
                commands::read_text,
                commands::layers,
                commands::open_file,
                commands::apply,
                commands::change_tag,
                commands::undoable,
                commands::undo,
                commands::return_file,
                commands::save,
                commands::save_every,
                commands::count_selected,
                commands::deliver,
                commands::show_in_folder,
                commands::copy,
                commands::copy_text,
                commands::auto_tag,
                commands::cancel,
                commands::edit_list,
                commands::lists,
                commands::add_list,
                commands::duplicate_list,
                commands::delete_list,
                commands::import_lists,
                commands::play,
                commands::player_bounds,
                commands::player_set,
                commands::waves,
                commands::stop_player,
                commands::maximize_button,
                updates::check_update,
                updates::install_update,
            ];
            handler(invoke)
        })
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}

/// The Edge driver hands its switches to the web view through this variable, which is ignored as soon as an app sets
/// switches of its own. Tauri does, so both are passed on together here. The second half is what Tauri sets.
#[cfg(all(windows, any(debug_assertions, feature = "webdriver")))]
fn allow_webdriver(window: WebviewWindowBuilder<'_, tauri::Wry, AppHandle>) -> WebviewWindowBuilder<'_, tauri::Wry, AppHandle> {
    match std::env::var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS") {
        Ok(switches) => {
            // Logging would open a console window on top of the app.
            let switches: Vec<_> = switches.split(' ').filter(|s| !s.starts_with("--enable-logging")).collect();
            window.additional_browser_args(&format!(
                "{} --disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required",
                switches.join(" ")
            ))
        }
        Err(_) => window,
    }
}

/// Windows keeps an invisible frame around a window without decorations. Tauri does not count it, so the window would
/// sit a little too far to the right, and stick out of a small screen.
#[cfg(windows)]
fn center(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    let Some(monitor) = window.current_monitor()? else { return Ok(()) };
    let (area, size) = (monitor.work_area(), window.inner_size()?);
    let (outer, inner) = (window.outer_position()?, window.inner_position()?);
    window.set_position(tauri::PhysicalPosition::new(
        area.position.x + (area.size.width as i32 - size.width as i32) / 2 - (inner.x - outer.x),
        area.position.y + (area.size.height as i32 - size.height as i32) / 2 - (inner.y - outer.y),
    ))
}

fn start(app: &AppHandle, own_data: Option<&Path>, folder: Option<&Path>) -> Result<()> {
    let data = match own_data {
        Some(folder) => std::path::absolute(folder)?,
        None => app.path().app_data_dir()?,
    };
    fs::create_dir_all(&data).with_context(|| format!("Could not create {}", data.display()))?;
    let lock = File::create(data.join("tag-appender.lock"))?;
    // An app that was just closed may need a moment to finish.
    let asked = Instant::now();
    while lock.try_lock().is_err() {
        ensure!(asked.elapsed() < Duration::from_secs(2), "Tag Appender is already open with this data.");
        std::thread::sleep(Duration::from_millis(30));
    }
    app.manage(DataLock(lock));

    let data_file = data.join("tag-appender.db");
    let mut store = Store::open(&data_file)?;
    let mut messages = vec![];
    if store.created {
        let old = if own_data.is_some() { data.clone() } else { app.path().config_dir()?.join("tag-appender") };
        let found = import::from_version_2(&mut store, &old.join("config.json"), &[std::env::current_dir()?])?;
        if found.workspaces + found.lists > 0 {
            messages.push(format!(
                "Brought over {} and {} from version 2. The old files are unchanged.",
                plural(found.workspaces, "workspace"),
                plural(found.lists, "tag list")
            ));
        }
        messages.extend(found.problems.into_iter().map(|p| format!("Could not bring over {p}")));
    }
    for cut_short in store.interrupted()? {
        let steps = ops::recover(store.operation(cut_short.id)?, cut_short.process);
        store.replace_steps(cut_short.id, &steps)?;
        if !steps.is_empty() {
            messages.push(format!(
                "The app was closed in the middle of this: {}. You can undo the part that was done.",
                cut_short.label
            ));
        }
    }

    let settings = store.settings()?;
    let size = |key: &str, usual: f64| settings.get("window").and_then(|w| w[key].as_f64()).unwrap_or(usual);
    let maximized = settings.get("window").is_some_and(|w| w["maximized"] == true);
    let light = settings.get("theme").is_some_and(|t| t == "light");
    let (width, height) = (size("width", 1360.0), size("height", 860.0));

    app.manage(player::Player::new(app.clone()));
    #[cfg(target_os = "linux")]
    app.manage(stream::start(app.clone())?);
    app.manage(App::new(app.clone(), store, data_file, messages));
    let state = app.state::<App>();
    if let Some(folder) = folder {
        if let Err(e) = commands::startup_folder(&state, folder) {
            state.messages.lock().unwrap().push(format!("{e:#}"));
        }
    }

    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title("Tag Appender")
        .inner_size(width, height)
        .min_inner_size(880.0, 560.0)
        .prevent_overflow()
        .center()
        .maximized(maximized)
        // The colour of the interface, so that nothing flashes before it is drawn.
        .background_color(if light { Color(250, 250, 251, 255) } else { Color(20, 21, 23, 255) })
        // The web view has to see dragged tags itself.
        .disable_drag_drop_handler();
    // The header of the interface is the title bar.
    #[cfg(not(target_os = "macos"))]
    let window = window.decorations(false).shadow(true);
    #[cfg(target_os = "macos")]
    let window = window
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .traffic_light_position(tauri::LogicalPosition::new(18.0, 24.0));
    #[cfg(all(windows, any(debug_assertions, feature = "webdriver")))]
    let window = allow_webdriver(window);
    let window = window.build()?;
    #[cfg(windows)]
    {
        if !maximized {
            center(&window)?;
        }
        snap::create(app)?;
        // Videos are below the web view. What it leaves out shows the window's own colour otherwise.
        window.as_ref().set_background_color(Some(Color(0, 0, 0, 0)))?;
    }
    let app = app.clone();
    window.clone().on_window_event(move |event| {
        if let WindowEvent::CloseRequested { .. } = event {
            let maximized = window.is_maximized().unwrap_or(false);
            let scale = window.scale_factor().unwrap_or(1.0);
            let state = app.state::<App>();
            let store = state.store();
            let known = store.settings().ok().and_then(|s| s.get("window").cloned());
            let value = match (maximized, window.inner_size()) {
                (false, Ok(size)) => {
                    let size = size.to_logical::<f64>(scale);
                    json!({ "width": size.width, "height": size.height, "maximized": false })
                }
                // Keep the size to go back to.
                _ => {
                    let mut value = known.unwrap_or(json!({}));
                    value["maximized"] = maximized.into();
                    value
                }
            };
            let _ = store.set_setting("window", &value);
        }
    });
    Ok(())
}
