//! Everything the interface can ask for.

use crate::player::{Bounds, Player};
use crate::state::App;
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::SystemTime;
use tag_core::edit::Edit;
use tag_core::formats::Viewer;
use tag_core::library::{mark, Filter, Id, Row};
use tag_core::ops::{self, Clash, Questions, Request, Shared, Step, TagCounts, Unit};
use tag_core::store::{Group, Tag, TagList, Workspace};
use tag_core::{autotag, import, preview, tagfile};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

type Reply<T> = std::result::Result<T, String>;

/// Runs a command away from the interface's thread and turns errors into text.
async fn run<T: Send + 'static>(app: AppHandle, task: impl FnOnce(&App) -> Result<T> + Send + 'static) -> Reply<T> {
    let result = tauri::async_runtime::spawn_blocking(move || task(&app.state::<App>())).await;
    result.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))
}

// Start and settings

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Boot {
    version: String,
    data_file: String,
    settings: BTreeMap<String, Value>,
    workspace: Workspace,
    workspaces: Vec<Workspace>,
    lists: Vec<Group>,
    messages: Vec<String>,
    /// Whether the bundled player is there. Without it the web view plays what it can.
    player: bool,
    /// Where the web view gets video and sound from on systems where it cannot use `media:`.
    stream: Option<String>,
    updates: bool,
    can_replace: bool,
}

#[tauri::command]
pub async fn boot(app: AppHandle) -> Reply<Boot> {
    let version = app.package_info().version.to_string();
    let (player, updates) = (Player::is_available(&app), crate::updates::are_available(&app));
    #[cfg(target_os = "linux")]
    let stream = Some(app.state::<crate::stream::Stream>().0.clone());
    #[cfg(not(target_os = "linux"))]
    let stream = None;
    run(app, move |app| {
        let workspace = app.workspace()?;
        let store = app.store();
        Ok(Boot {
            version,
            data_file: app.data_file.display().to_string(),
            settings: store.settings()?,
            workspace,
            workspaces: store.workspaces()?,
            lists: store.lists()?,
            messages: std::mem::take(&mut *app.messages.lock().unwrap()),
            player,
            stream,
            updates,
            can_replace: !cfg!(target_os = "macos"),
        })
    })
    .await
}

#[tauri::command]
pub async fn set_setting(app: AppHandle, key: String, value: Value) -> Reply<()> {
    run(app, move |app| app.store().set_setting(&key, &value)).await
}

// Workspaces

#[derive(Serialize)]
pub struct Workspaces {
    all: Vec<Workspace>,
    active: Workspace,
}

fn workspaces(app: &App) -> Result<Workspaces> {
    let active = app.workspace()?;
    Ok(Workspaces { all: app.store().workspaces()?, active })
}

#[tauri::command]
pub async fn save_workspace(app: AppHandle, workspace: Workspace) -> Reply<Workspaces> {
    run(app, move |app| {
        app.store().save_workspace(&workspace)?;
        workspaces(app)
    })
    .await
}

#[tauri::command]
pub async fn add_workspace(app: AppHandle, name: String) -> Reply<Workspaces> {
    run(app, move |app| {
        let store = app.store();
        let id = store.add_workspace(&name)?;
        store.set_setting("workspace", &id.into())?;
        drop(store);
        workspaces(app)
    })
    .await
}

#[tauri::command]
pub async fn delete_workspace(app: AppHandle, id: i64) -> Reply<Workspaces> {
    run(app, move |app| {
        app.store().delete_workspace(id)?;
        workspaces(app)
    })
    .await
}

#[tauri::command]
pub async fn open_workspace(app: AppHandle, id: i64) -> Reply<Workspaces> {
    run(app, move |app| {
        app.store().set_setting("workspace", &id.into())?;
        app.open()?;
        workspaces(app)
    })
    .await
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Reply<Option<String>> {
    run(app, |app| {
        let picked = app.handle.dialog().file().blocking_pick_folder();
        Ok(picked.map(|p| p.to_string()))
    })
    .await
}

// The list

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Focus {
    position: Option<usize>,
    shown: usize,
    selected: usize,
    seen: usize,
    file: Option<FileInfo>,
    /// Left out when many files are selected, because reading their tags takes a moment.
    tags: Option<TagCounts>,
    /// The files on either side, so that their pictures can be loaded early.
    near: Vec<Row>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileInfo {
    #[serde(flatten)]
    row: Row,
    size: Option<u64>,
    created: Option<u64>,
    modified: Option<u64>,
    can_return: bool,
}

#[derive(Deserialize)]
#[serde(tag = "to", rename_all = "camelCase")]
pub enum Target {
    Stay,
    Step {
        by: i64,
    },
    /// The file after the last selected one.
    Next,
    At {
        position: usize,
    },
    Toggle {
        position: usize,
    },
    Range {
        position: usize,
    },
    All,
    None,
    Bookmark {
        forward: bool,
    },
}

const TAGS_READ_AT_ONCE: usize = 500;

fn focus(app: &App) -> Focus {
    let (library, cursor, ids) = {
        let view = app.view();
        (view.library.clone(), view.cursor, view.chosen())
    };
    app.selection.fetch_add(1, Relaxed);
    let position = cursor.and_then(|id| library.view_position(id));
    let millis =
        |t: std::io::Result<SystemTime>| t.ok()?.duration_since(SystemTime::UNIX_EPOCH).ok().map(|d| d.as_millis() as u64);
    let file = cursor.and_then(|id| library.row(id)).map(|row| {
        let about = Path::new(&row.path).metadata().ok();
        let can_return = row.moved && app.store().moved_from(&row.path).is_ok_and(|p| p.is_some());
        FileInfo {
            size: about.as_ref().map(|a| a.len()),
            created: about.as_ref().and_then(|a| millis(a.created())),
            modified: about.as_ref().and_then(|a| millis(a.modified())),
            can_return,
            row,
        }
    });
    if let Some(file) = &file {
        // Written right away, so that the place is kept however the app ends. This does not wait for the disk.
        let _ = app.workspace().and_then(|w| match w.current.as_ref() == Some(&file.row.path) {
            true => Ok(()),
            false => app.store().set_current(w.id, &file.row.path),
        });
    }
    let tags = if ids.len() <= TAGS_READ_AT_ONCE { ops::count_tags(&library, &ids, || false) } else { None };
    let near: Vec<Row> = position.map_or(vec![], |at| {
        [1, 2, -1].iter().filter_map(|d| library.view_id(at.checked_add_signed(*d)?)).filter_map(|id| library.row(id)).collect()
    });
    if file.iter().map(|f| &f.row).chain(&near).any(|r| r.viewer == Viewer::Player) && Player::is_available(&app.handle) {
        let handle = app.handle.clone();
        // Problems are shown when a file is really played.
        tauri::async_runtime::spawn(async move { handle.state::<Player>().prepare().await });
    }
    app.media.expect(file.iter().map(|f| &f.row).chain(&near).map(|r| PathBuf::from(&r.path)).collect());
    let (selected, seen) = (library.count(mark::SELECTED), library.count(mark::SEEN));
    Focus { position, shown: library.view_len(), selected, seen, file, tags, near }
}

#[tauri::command]
pub async fn go(app: AppHandle, target: Target) -> Reply<Focus> {
    run(app, move |app| {
        let mut view = app.view();
        let len = view.library.view_len();
        let here = view.cursor.and_then(|id| view.library.view_position(id));
        let mut only = None;
        match target {
            Target::Stay => {}
            Target::Step { by } => only = Some(here.unwrap_or(0).saturating_add_signed(by as isize)),
            Target::At { position } => only = Some(position),
            Target::Next => {
                let last = view.chosen().into_iter().rev().find_map(|id| view.library.view_position(id));
                only = last.map(|at| at + 1);
            }
            Target::Toggle { position } => {
                if let Some(id) = view.library.view_id(position) {
                    let on = !view.library.has(id, mark::SELECTED);
                    view.library_mut().set(id, mark::SELECTED, on);
                    (view.cursor, view.anchor) = (Some(id), position);
                }
            }
            Target::Range { position } if len > 0 => {
                let (from, to) = (view.anchor.min(position), view.anchor.max(position).min(len - 1));
                view.library_mut().select(from.min(to)..to + 1);
                view.cursor = view.library.view_id(position.min(len - 1));
            }
            Target::Range { .. } => {}
            Target::All => view.library_mut().select(0..len),
            Target::None => view.library_mut().select(0..0),
            Target::Bookmark { forward } => {
                let marks: Vec<usize> =
                    view.library.marked(mark::BOOKMARKED).into_iter().filter_map(|id| view.library.view_position(id)).collect();
                let here = here.unwrap_or(0);
                only = if forward {
                    marks.iter().find(|p| **p > here).or(marks.first())
                } else {
                    marks.iter().rev().find(|p| **p < here).or(marks.last())
                }
                .copied();
            }
        }
        if let Some(id) = only.filter(|_| len > 0).and_then(|at| view.library.view_id(at.min(len - 1))) {
            view.look_at(id);
        }
        drop(view);
        Ok(focus(app))
    })
    .await
}

/// The tags of a large selection. Gives up when another selection is made meanwhile.
#[tauri::command]
pub async fn selection_tags(app: AppHandle) -> Reply<Option<TagCounts>> {
    run(app, |app| {
        let started = app.selection.load(Relaxed);
        let (library, ids) = {
            let view = app.view();
            (view.library.clone(), view.chosen())
        };
        Ok(ops::count_tags(&library, &ids, || app.selection.load(Relaxed) != started))
    })
    .await
}

#[tauri::command]
pub async fn rows(app: AppHandle, start: usize, count: usize) -> Reply<Vec<Row>> {
    run(app, move |app| Ok(app.view().library.rows(start, count.min(2000)))).await
}

#[derive(Deserialize)]
pub struct FilterRequest {
    #[serde(flatten)]
    filter: Filter,
    tag: Option<String>,
}

#[tauri::command]
pub async fn set_filter(app: AppHandle, request: FilterRequest) -> Reply<Focus> {
    run(app, move |app| {
        let mut filter = request.filter;
        if let Some(tag) = request.tag {
            filter.only = Some(with_tag(app, &tag)?.into_iter().collect::<HashSet<Id>>());
        }
        let mut view = app.view();
        view.library_mut().set_filter(&filter);
        view.filter = filter;
        let visible = view.cursor.is_some_and(|id| view.library.view_position(id).is_some());
        if !visible {
            match view.library.view_id(0) {
                Some(id) => view.look_at(id),
                None => {
                    view.library_mut().select(0..0);
                    view.cursor = None;
                }
            }
        } else if view.library.count(mark::SELECTED) > 1 {
            // Never leave files selected that can no longer be seen.
            let id = view.cursor.unwrap_or_default();
            view.look_at(id);
        }
        drop(view);
        app.tell_library();
        Ok(focus(app))
    })
    .await
}

fn with_tag(app: &App, tag: &str) -> Result<Vec<Id>> {
    let library = app.view().library.clone();
    app.work(&format!("Looking for {tag}"), |job| {
        let found = ops::files_with_tag(&library, tag, &job.cancel, |done, total| job.progress(done, total));
        ensure!(!job.cancel.load(Relaxed), "Cancelled.");
        Ok(found)
    })
}

#[tauri::command]
pub async fn count_with_tag(app: AppHandle, tag: String) -> Reply<usize> {
    run(app, move |app| Ok(with_tag(app, &tag)?.len())).await
}

#[tauri::command]
pub async fn set_bookmark(app: AppHandle, id: Id, on: bool) -> Reply<()> {
    run(app, move |app| {
        let mut view = app.view();
        let path = view.library.row(id).context("This file is no longer in the list.")?.path;
        app.store().set_bookmark(&path, on)?;
        view.library_mut().set(id, mark::BOOKMARKED, on);
        drop(view);
        app.tell_library();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn read_text(app: AppHandle, id: Id) -> Reply<(String, bool)> {
    run(app, move |app| preview::text(&path_of(app, id)?)).await
}

#[tauri::command]
pub async fn open_file(app: AppHandle, id: Id, in_folder: bool) -> Reply<()> {
    run(app, move |app| {
        let path = path_of(app, id)?;
        let opener = app.handle.opener();
        if in_folder {
            opener.reveal_item_in_dir(&path)?
        } else {
            opener.open_path(path.to_string_lossy(), None::<&str>)?
        }
        Ok(())
    })
    .await
}

fn path_of(app: &App, id: Id) -> Result<PathBuf> {
    app.view().library.path(id).context("This file is no longer in the list.")
}

// Tagging and moving

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    edit: Option<Edit>,
    move_files: bool,
    shared: Option<Shared>,
    clash: Option<Clash>,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Changed {
    Ask { questions: Questions },
    Done(Summary),
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    /// What happened, in words. Empty when nothing had to change.
    label: String,
    can_undo: bool,
    failed: usize,
    /// The first few reasons.
    errors: Vec<String>,
    untaggable: usize,
    not_moved: usize,
    cancelled: bool,
}

const ERRORS_SHOWN: usize = 20;

#[tauri::command]
pub async fn apply(app: AppHandle, change: Change) -> Reply<Changed> {
    run(app, move |app| {
        let ids = app.view().chosen();
        ensure!(!ids.is_empty(), "No file is selected.");
        let move_to = if change.move_files {
            let to = app.workspace()?.move_to.context("Choose a folder to move files to first.")?;
            Some(PathBuf::from(to))
        } else {
            None
        };
        let settings = app.store().settings()?;
        let preset = |key: &str| settings.get(key).cloned().unwrap_or_default();
        let request = Request {
            edit: change.edit,
            shared: change.shared.or_else(|| serde_json::from_value(preset("shared")).ok()),
            clash: change.clash.or_else(|| serde_json::from_value(preset("clash")).ok()),
            move_to,
            ids,
        };
        let what = what(app, &request.ids);
        let (tags, to) = (request.edit.is_some(), request.move_to.as_deref().map(folder_name));
        match to {
            None => change_files(app, &format!("Tagging {what}"), &what, |what| format!("Tagged {what}"), request),
            Some(to) => {
                let done =
                    |what: &str| if tags { format!("Tagged {what} and moved to {to}") } else { format!("Moved {what} to {to}") };
                change_files(app, &format!("Moving {what} to {to}"), &what, done, request)
            }
        }
    })
    .await
}

/// Renames a tag in every listed file, or removes it when there is no new name.
#[tauri::command]
pub async fn change_tag(app: AppHandle, tag: String, to: Option<String>) -> Reply<Changed> {
    run(app, move |app| {
        if let Some(to) = &to {
            ensure!(tagfile::split(to).len() == 1, "Enter one tag without commas.");
        }
        let ids = with_tag(app, &tag)?;
        let count = plural(ids.len(), "file");
        let to = to.map(|t| t.trim().to_owned());
        let edit = Some(Edit::Replace { from: tag.clone(), to: to.clone() });
        let request = Request { ids, edit, shared: Some(Shared::Share), ..Default::default() };
        match to {
            Some(to) => {
                let done = |what: &str| format!("Renamed {tag} to {to} in {what}");
                change_files(app, &format!("Renaming {tag} to {to}"), &count, done, request)
            }
            None => change_files(app, &format!("Removing {tag}"), &count, |what| format!("Removed {tag} from {what}"), request),
        }
    })
    .await
}

/// `doing` is shown during the change. `done` makes the text for afterwards from what was changed.
fn change_files(app: &App, doing: &str, what: &str, done: impl Fn(&str) -> String, request: Request) -> Result<Changed> {
    let library = app.view().library.clone();
    app.work(doing, |job| {
        let plan = ops::plan(&library, &request)?;
        if plan.needs_answer() {
            return Ok(Changed::Ask { questions: plan.questions });
        }
        drop(library);
        let mut summary = perform(app, what, done, &plan.units, job)?;
        (summary.untaggable, summary.not_moved) = (plan.untaggable, plan.not_moved);
        Ok(Changed::Done(summary))
    })
}

/// Writes the steps down, does them, and brings the list and bookmarks up to date.
fn perform(app: &App, what: &str, done: impl Fn(&str) -> String, units: &[Unit], job: &crate::state::Job) -> Result<Summary> {
    if units.is_empty() {
        return Ok(Summary::default());
    }
    if units.iter().any(|u| !u.relocated.is_empty()) {
        // Windows cannot move a file that is being played.
        app.handle.state::<Player>().release();
    }
    let mut label = done(what);
    let id = app.store().begin_operation(&label, units)?;
    let outcome = ops::run(units, &job.cancel, |done| job.progress(done, units.len()));
    let failed: Vec<usize> = outcome.failed.iter().map(|f| f.0).collect();
    if !failed.is_empty() {
        label = done(&part(outcome.done, units.len()));
        app.store().relabel_operation(id, &label)?;
    }
    app.store().finish_operation(id, &failed)?;

    let mut view = app.view();
    let missed: HashSet<usize> = failed.iter().copied().collect();
    let mut journeys = vec![];
    for (_, unit) in units.iter().enumerate().filter(|(at, _)| !missed.contains(at)) {
        for (id, to, moved) in &unit.relocated {
            journeys.extend(view.library.path(*id).map(|from| (from, to.clone(), *moved)));
        }
    }
    ops::update_library(view.library_mut(), units, &outcome.failed);
    follow(app, &journeys)?;
    view.remember_relocated(journeys.into_iter());
    drop(view);
    app.tell_library();

    let errors: Vec<String> = outcome.failed.into_iter().map(|f| f.1).filter(|e| e != "cancelled").collect();
    Ok(Summary {
        label: if outcome.done > 0 { label } else { String::new() },
        can_undo: outcome.done > 0,
        failed: errors.len(),
        errors: errors.into_iter().take(ERRORS_SHOWN).collect(),
        cancelled: outcome.cancelled,
        ..Default::default()
    })
}

/// Bookmarks stay with their files.
fn follow(app: &App, journeys: &[(PathBuf, PathBuf, bool)]) -> Result<()> {
    let store = app.store();
    let marked = store.bookmarks()?;
    for (from, to, _) in journeys {
        let from = from.to_string_lossy();
        if marked.contains(from.as_ref()) {
            store.move_bookmark(&from, &to.to_string_lossy())?;
        }
    }
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Undone {
    label: String,
    errors: Vec<String>,
}

/// What undo would take back.
#[tauri::command]
pub async fn undoable(app: AppHandle) -> Reply<Option<String>> {
    run(app, |app| Ok(app.store().last_operation()?.map(|o| o.label))).await
}

#[tauri::command]
pub async fn undo(app: AppHandle) -> Reply<Undone> {
    run(app, |app| {
        let last = app.store().last_operation()?.context("There is nothing to undo.")?;
        app.work(&format!("Undoing: {}", last.label), |job| {
            app.handle.state::<Player>().release();
            let units = app.store().operation(last.id)?;
            app.store().reopen_operation(last.id)?;
            let undone = ops::undo(&units, |done| job.progress(done, units.len()));
            app.store().finish_undo(&last, units.len(), &undone.left)?;

            let mut view = app.view();
            undone.update_library(view.library_mut());
            let journeys: Vec<_> = undone.returned.into_iter().map(|(from, to)| (from, to, false)).collect();
            follow(app, &journeys)?;
            view.remember_relocated(journeys.into_iter());
            drop(view);
            app.tell_library();
            Ok(Undone { label: last.label, errors: undone.failed.into_iter().take(ERRORS_SHOWN).collect() })
        })
    })
    .await
}

/// Takes one moved file back to where it came from, with the tags it has now.
#[tauri::command]
pub async fn return_file(app: AppHandle, id: Id) -> Reply<Summary> {
    run(app, move |app| {
        let path = path_of(app, id)?;
        let from =
            app.store().moved_from(&path.to_string_lossy())?.context("It is no longer known where this file came from.")?;
        let unit = ops::plan_return(&app.view().library, id, Path::new(&from))?;
        let name = file_name(&path);
        let summary = app
            .work(&format!("Moving {name} back"), |job| perform(app, &name, |what| format!("Moved {what} back"), &[unit], job))?;
        app.view().library_mut().set(id, mark::MOVED, false);
        Ok(summary)
    })
    .await
}

#[tauri::command]
pub async fn auto_tag(app: AppHandle) -> Reply<Summary> {
    run(app, |app| {
        let command = app.workspace()?.auto_tag;
        ensure!(!command.trim().is_empty(), "Enter the command to run first.");
        let ids = app.view().chosen();
        ensure!(!ids.is_empty(), "No file is selected.");
        let what = what(app, &ids);
        let paths: Vec<PathBuf> = ids.iter().filter_map(|id| app.view().library.path(*id)).collect();
        app.work(&format!("Auto tagging {what}"), |job| {
            let (mut units, mut errors, mut tried) = (vec![], vec![], 0);
            for (at, path) in paths.iter().enumerate() {
                let tag_path = tagfile::path_for(path);
                let before = tagfile::read(&tag_path)?;
                let result = autotag::run(&command, path, &job.cancel);
                if job.cancel.load(Relaxed) {
                    break;
                }
                if let Err(e) = result {
                    errors.push(format!("{}: {e:#}", file_name(path)));
                }
                // The program wrote the tags itself. Noting the change makes it undoable.
                if let Some(after) = tagfile::read(&tag_path)?.text().map(str::to_owned) {
                    let before = before.text().map(str::to_owned);
                    if before.as_ref() != Some(&after) && *tag_path != **path {
                        let steps = vec![Step::Write { path: tag_path, before, after }];
                        units.push(Unit { steps, touched: vec![path.clone()], ..Default::default() });
                    }
                }
                tried = at + 1;
                job.progress(tried, paths.len());
            }
            let went_well = tried - errors.len();
            let what = if went_well < paths.len() { part(went_well, paths.len()) } else { what };
            let label = format!("Auto tagged {what}");
            if !units.is_empty() {
                let id = app.store().begin_operation(&label, &units)?;
                app.store().finish_operation(id, &[])?;
                ops::update_library(app.view().library_mut(), &units, &[]);
                app.tell_library();
            }
            Ok(Summary {
                label: if went_well > 0 { label } else { String::new() },
                can_undo: !units.is_empty(),
                failed: errors.len(),
                errors: errors.into_iter().take(ERRORS_SHOWN).collect(),
                cancelled: job.cancel.load(Relaxed),
                ..Default::default()
            })
        })
    })
    .await
}

#[tauri::command]
pub async fn cancel(app: AppHandle) {
    app.state::<App>().cancel();
}

fn what(app: &App, ids: &[Id]) -> String {
    match ids {
        [id] => path_of(app, *id).map(|p| file_name(&p)).unwrap_or_default(),
        many => plural(many.len(), "file"),
    }
}

/// `3 of 1,200 files`
fn part(done: usize, all: usize) -> String {
    format!("{} of {}", number(done), plural(all, "file"))
}

pub fn plural(count: usize, one: &str) -> String {
    format!("{} {one}{}", number(count), if count == 1 { "" } else { "s" })
}

/// `1234567` -> `1,234,567`
fn number(n: usize) -> String {
    let digits = n.to_string();
    let mut text = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn folder_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

// Tag lists

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum ListEdit {
    Read,
    Rename { name: String },
    AddTags { names: Vec<String>, group: Option<i64> },
    DeleteTags { ids: Vec<i64> },
    RestoreTags { tags: Vec<Tag>, order: Vec<i64> },
    RenameTag { id: i64, name: String },
    LockTags { ids: Vec<i64>, locked: bool },
    MoveTags { ids: Vec<i64>, group: Option<i64>, before: Option<i64> },
    AddGroup { name: String },
    RenameGroup { id: i64, name: String },
    DeleteGroup { id: i64 },
    RestoreGroup { group: Group, before: Option<i64>, tags: Vec<i64> },
    MoveGroup { id: i64, before: Option<i64> },
}

/// Changes a tag list and returns how it looks now.
#[tauri::command]
pub async fn edit_list(app: AppHandle, list: i64, edit: ListEdit) -> Reply<TagList> {
    run(app, move |app| {
        let mut store = app.store();
        match edit {
            ListEdit::Read => {}
            ListEdit::Rename { name } => store.rename_list(list, &name)?,
            ListEdit::AddTags { names, group } => {
                let names: Vec<String> = names.iter().flat_map(|n| tagfile::split(n)).collect();
                store.add_tags(list, group, &names)?;
            }
            ListEdit::DeleteTags { ids } => store.delete_tags(&ids)?,
            ListEdit::RestoreTags { tags, order } => store.restore_tags(list, &tags, &order)?,
            ListEdit::RenameTag { id, name } => store.rename_tag(id, &name)?,
            ListEdit::LockTags { ids, locked } => store.lock_tags(&ids, locked)?,
            ListEdit::MoveTags { ids, group, before } => store.move_tags(list, &ids, group, before)?,
            ListEdit::AddGroup { name } => drop(store.add_group(list, &name)?),
            ListEdit::RenameGroup { id, name } => store.rename_group(id, &name)?,
            ListEdit::DeleteGroup { id } => store.delete_group(id)?,
            ListEdit::RestoreGroup { group, before, tags } => store.restore_group(list, &group, before, &tags)?,
            ListEdit::MoveGroup { id, before } => store.move_group(list, id, before)?,
        }
        store.list(list)
    })
    .await
}

#[tauri::command]
pub async fn lists(app: AppHandle) -> Reply<Vec<Group>> {
    run(app, |app| app.store().lists()).await
}

#[tauri::command]
pub async fn add_list(app: AppHandle, name: String) -> Reply<i64> {
    run(app, move |app| app.store().add_list(&name)).await
}

#[tauri::command]
pub async fn delete_list(app: AppHandle, id: i64) -> Reply<()> {
    run(app, move |app| app.store().delete_list(id)).await
}

/// Asks for `.ta` or text files and adds each as a tag list. Returns the last one.
#[tauri::command]
pub async fn import_lists(app: AppHandle) -> Reply<Option<i64>> {
    run(app, |app| {
        let Some(picked) = app.handle.dialog().file().add_filter("Tag lists", &["ta", "txt", "csv"]).blocking_pick_files() else {
            return Ok(None);
        };
        let mut last = None;
        for file in picked {
            let path = file.into_path()?;
            last = Some(import::list(&mut app.store(), &path).with_context(|| file_name(&path))?);
        }
        Ok(last)
    })
    .await
}

// Player

#[tauri::command]
pub async fn play(app: AppHandle, id: Id) -> Reply<()> {
    let path = path_of(&app.state::<App>(), id).map_err(|e| e.to_string())?;
    let settings = app.state::<App>().store().settings().unwrap_or_default();
    let volume = settings.get("volume").and_then(Value::as_f64).unwrap_or(100.0);
    let muted = settings.get("muted").and_then(Value::as_bool).unwrap_or(false);
    app.state::<Player>().open(&path, volume, muted).await.map_err(|e| format!("{e:#}"))
}

/// This and `stop_player` are not async, so they take effect in the order they were sent.
#[tauri::command]
pub fn player_bounds(app: AppHandle, bounds: Option<Bounds>) {
    app.state::<Player>().place(bounds);
}

#[tauri::command]
pub async fn player_set(app: AppHandle, name: String, value: Value) -> Reply<()> {
    let set = |name: &str| app.state::<Player>().send(&["set_property".into(), name.into(), value.clone()]);
    match name.as_str() {
        "pause" | "volume" | "mute" | "time-pos" | "speed" => set(&name),
        _ => return Err(format!("unknown player setting {name}")),
    }
    Ok(())
}

#[tauri::command]
pub fn stop_player(app: AppHandle) {
    app.state::<Player>().stop();
}

/// Says where the interface draws the maximize button. Only Windows wants to know.
#[tauri::command]
pub fn maximize_button(app: AppHandle, bounds: Bounds) {
    #[cfg(windows)]
    app.state::<crate::snap::MaximizeButton>().place(bounds);
    #[cfg(not(windows))]
    let _ = (app, bounds);
}

pub fn startup_folder(app: &App, folder: &Path) -> Result<()> {
    if !folder.is_dir() {
        bail!("{} is not a folder.", folder.display());
    }
    let mut workspace = app.workspace()?;
    workspace.folder = Some(std::path::absolute(folder)?.to_string_lossy().into_owned());
    app.store().save_workspace(&workspace)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_readable() {
        assert_eq!(plural(1, "file"), "1 file");
        assert_eq!(plural(999, "file"), "999 files");
        assert_eq!(plural(1000, "file"), "1,000 files");
        assert_eq!(part(35776, 1234567), "35,776 of 1,234,567 files");
    }
}
