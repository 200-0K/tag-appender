//! Everything the interface can ask for.

use crate::clip::{self, Clip};
use crate::drawings::{Ask, Asking, Drawing, Page};
use crate::player::{self, Bounds, Player};
use crate::state::{App, Job};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::SystemTime;
use tag_core::create::{self, Name, New};
use tag_core::edit::Edit;
use tag_core::export::{self, Cut, Format};
use tag_core::formats::{self, Kind, Nature, Viewer};
use tag_core::library::{mark, Filter, Id, Library, Row};
use tag_core::ops::{self, Clash, Outcome, Plan, Questions, Request, Shared, Step, TagCounts, Unit};
use tag_core::order::{self, Order};
use tag_core::preview::layers::What;
use tag_core::preview::{OnlyWebView, Whole};
use tag_core::store::{Group, History, HistoryItem, Section, TagList, Workspace};
use tag_core::{autotag, import, pool, preview, tagfile};
use tauri::ipc::{self, Channel, InvokeBody};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

type Reply<T> = std::result::Result<T, String>;

/// Runs a command away from the interface's thread and turns errors into text.
async fn run<T: Send + 'static>(app: AppHandle, task: impl FnOnce(&App) -> Result<T> + Send + 'static) -> Reply<T> {
    let name = std::any::type_name_of_val(&task).to_string();
    let polled = crate::trace::now();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let start = crate::trace::now();
        let result = task(&app.state::<App>());
        crate::trace::note(
            start,
            format!("{name} runs, asked at -{:.0}, took {:.0}", start - polled, crate::trace::now() - start),
        );
        result
    })
    .await;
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
    /// Whether parts of video and sound can be saved.
    clips: bool,
    /// Where the web view gets video and sound from on systems where it cannot use `media:`.
    stream: Option<String>,
    updates: bool,
    can_replace: bool,
}

#[tauri::command]
pub async fn boot(app: AppHandle) -> Reply<Boot> {
    let version = app.package_info().version.to_string();
    let (player, updates) = (Player::is_available(&app), crate::updates::are_available());
    let clips = player::program(&app).is_ok();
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
            clips,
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
pub async fn add_workspace(app: AppHandle, name: String) -> Reply<i64> {
    run(app, move |app| app.store().add_workspace(&name)).await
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
        app.open(id)?;
        workspaces(app)
    })
    .await
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Reply<Option<String>> {
    run(app, |app| {
        let mut dialog = app.handle.dialog().file();
        // Keeps it in front of the window.
        if let Some(window) = app.handle.get_webview_window("main") {
            dialog = dialog.set_parent(&window);
        }
        let picked = dialog.blocking_pick_folder();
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
    /// It is only the first file so far, and nobody chose it.
    provisional: bool,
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
    /// Its folder, from the opened one on.
    whereabouts: String,
    size: Option<u64>,
    /// In milliseconds since 1970, or before it.
    created: Option<i64>,
    modified: Option<i64>,
    /// Where the file was before it was moved.
    moved_from: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "to", rename_all = "camelCase")]
pub enum Target {
    Stay,
    /// Only the current file, without the others that are selected.
    Current,
    /// This file, if the filter does not hide it.
    File {
        path: PathBuf,
    },
    /// The first file, which may be another one while the folder is still being read.
    First,
    Start,
    End,
    Step {
        by: isize,
    },
    /// The file after the last selected one.
    Next,
    At(Known),
    Toggle(Known),
    Range(Known),
    All,
    None,
    Bookmark {
        forward: bool,
    },
}

const TAGS_READ_AT_ONCE: usize = 500;

fn focus(app: &App) -> Focus {
    let (library, workspace, provisional, cursor, ids) = {
        let view = app.view();
        (view.library.clone(), view.workspace, view.provisional, view.cursor, view.chosen())
    };
    app.selection.fetch_add(1, Relaxed);
    let position = cursor.and_then(|id| library.view_position(id));
    let millis = |time: std::io::Result<SystemTime>| order::micros(time.ok()?).map(|t| t.div_euclid(1000));
    let file = cursor.and_then(|id| library.row(id).zip(library.whereabouts(id))).map(|(row, whereabouts)| {
        let about = Path::new(&row.path).metadata().ok();
        let moved_from = row.moved.then(|| app.store().moved_from(&row.path).ok().flatten()).flatten();
        FileInfo {
            size: about.as_ref().map(|a| a.len()),
            created: about.as_ref().and_then(|a| millis(a.created())),
            modified: about.as_ref().and_then(|a| millis(a.modified())),
            moved_from,
            whereabouts,
            row,
        }
    });
    if let Some(file) = file.as_ref().filter(|_| !provisional) {
        // Written right away, so that the place is kept however the app ends. This does not wait for the disk.
        let _ = app.store().set_current(workspace, &file.row.path);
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
    Focus { position, shown: library.view_len(), selected, seen, provisional, file, tags, near }
}

fn go_to(app: &App, target: Target) -> Focus {
    let mut view = app.view();
    view.provisional &= matches!(target, Target::Stay);
    let only = match target {
        Target::Stay => None,
        Target::Current => view.cursor,
        Target::File { path } => view.library.find(&path).filter(|id| view.library.shows(*id)),
        Target::First => {
            let for_now = view.scanning;
            app.look_at_first(&mut view, for_now);
            None
        }
        Target::Start => view.library.view_id(0),
        Target::End => view.library.view_len().checked_sub(1).and_then(|last| view.library.view_id(last)),
        Target::Step { by } => match view.cursor {
            Some(id) => view.library.step(id, by),
            None => view.library.view_id(0),
        },
        Target::Next => view.chosen().last().and_then(|last| view.library.step(*last, 1)),
        Target::At(file) => file.shown(&view.library),
        Target::Toggle(file) => {
            if let Some(id) = file.shown(&view.library) {
                let on = !view.library.has(id, mark::SELECTED);
                view.library_mut().set(id, mark::SELECTED, on);
                view.anchor = Some(id);
                view.go_on_at(id);
            }
            None
        }
        Target::Range(file) => {
            let position = |id: Id| view.library.view_position(id);
            if let Some((id, to)) = file.shown(&view.library).and_then(|id| Some((id, position(id)?))) {
                // The filter can hide the file where it began.
                let from = [view.anchor, view.cursor].into_iter().flatten().find_map(position).unwrap_or(to);
                view.library_mut().select(from.min(to)..from.max(to) + 1);
                view.go_on_at(id);
            }
            None
        }
        Target::All => {
            let all = 0..view.library.view_len();
            view.library_mut().select(all);
            None
        }
        Target::None => {
            view.library_mut().select(0..0);
            None
        }
        Target::Bookmark { forward } => {
            let mut marks = view.library.marked(mark::BOOKMARKED);
            marks.retain(|id| view.library.shows(*id));
            if forward {
                marks.iter().find(|id| Some(**id) > view.cursor).or(marks.first()).copied()
            } else {
                marks.iter().rev().find(|id| Some(**id) < view.cursor).or(marks.last()).copied()
            }
        }
    };
    if let Some(id) = only {
        app.look_at(&mut view, id);
    }
    drop(view);
    focus(app)
}

#[tauri::command]
pub async fn go(app: AppHandle, target: Target) -> Reply<Focus> {
    run(app, move |app| Ok(go_to(app, target))).await
}

/// Selects only this file, unless it is selected already. The interface may not know yet what the last click selected.
#[tauri::command]
pub async fn include(app: AppHandle, file: Known) -> Reply<Option<Focus>> {
    run(app, move |app| {
        let view = app.view();
        let selected = file.shown(&view.library).is_some_and(|id| view.library.has(id, mark::SELECTED));
        drop(view);
        Ok((!selected).then(|| go_to(app, Target::At(file))))
    })
    .await
}

/// Whether this file is in the open folder, also if the filter hides it.
#[tauri::command]
pub async fn has_file(app: AppHandle, path: PathBuf) -> Reply<bool> {
    run(app, move |app| Ok(app.view().library.find(&path).is_some())).await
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
        Ok(pool::apart(|| ops::count_tags(&library, &ids, || app.selection.load(Relaxed) != started)))
    })
    .await
}

#[tauri::command]
pub async fn rows(app: AppHandle, start: usize, count: usize) -> Reply<Vec<Row>> {
    run(app, move |app| Ok(app.view().library.rows(start, count.min(5000)))).await
}

#[tauri::command]
pub async fn rows_on_screen(app: AppHandle, start: usize, count: usize, visible: usize) -> Reply<()> {
    run(app, move |app| {
        let view = app.view();
        let places = (visible..start.saturating_add(count)).chain((start..visible).rev());
        app.media.list(places.filter_map(|at| view.library.path(view.library.view_id(at)?)));
        Ok(())
    })
    .await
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
        let FilterRequest { filter, tag } = request;
        match tag {
            None => show_only(app, filter),
            // The list must not become another one before the files are shown.
            Some(tag) => with_tag(app, &tag, |_, ids| {
                show_only(app, Filter { only: Some(ids.into_iter().collect()), ..filter });
                Ok(())
            })?,
        }
        app.tell_library();
        Ok(focus(app))
    })
    .await
}

fn show_only(app: &App, filter: Filter) {
    let mut view = app.view();
    view.library_mut().set_filter(filter);
    let visible = view.cursor.is_some_and(|id| view.library.shows(id));
    if !visible {
        match view.library.view_id(0) {
            Some(id) => app.look_at(&mut view, id),
            None => {
                view.library_mut().select(0..0);
                view.cursor = None;
            }
        }
    } else if view.library.count(mark::SELECTED) > 1 {
        // Never leave files selected that can no longer be seen.
        let id = view.cursor.unwrap_or_default();
        view.select_only(id);
    }
}

/// Answers whether this workspace is still the open one.
#[tauri::command]
pub async fn sort(app: AppHandle, workspace: i64, order: Order) -> Reply<bool> {
    run(app, move |app| app.sort(workspace, order)).await
}

/// Does something with the files that have a tag. Until the end, their numbers stay the same.
fn with_tag<T>(app: &App, tag: &str, task: impl FnOnce(&Job, Vec<Id>) -> Result<T>) -> Result<T> {
    app.work(&format!("Looking for {}", named(tag)), |job| {
        let library = app.view().library.clone();
        let found = ops::files_with_tag(&library, tag, &job.cancel, |done, total| job.progress(done, total));
        drop(library);
        ensure!(!job.cancel.load(Relaxed), "Cancelled.");
        task(job, found)
    })
}

#[tauri::command]
pub async fn count_with_tag(app: AppHandle, tag: String) -> Reply<usize> {
    run(app, move |app| with_tag(app, &tag, |_, ids| Ok(ids.len()))).await
}

#[tauri::command]
pub async fn set_bookmark(app: AppHandle, file: Known, on: bool) -> Reply<()> {
    run(app, move |app| {
        let mut view = app.view();
        let (id, path) = file.find(&view.library)?;
        app.store().set_bookmark(&path.to_string_lossy(), on)?;
        view.library_mut().set(id, mark::BOOKMARKED, on);
        drop(view);
        app.tell_library();
        Ok(())
    })
    .await
}

/// How much there is to clear.
#[tauri::command]
pub async fn history(app: AppHandle, minutes: Option<u32>) -> Reply<History<u32>> {
    run(app, move |app| app.store().history(minutes)).await
}

#[tauri::command]
pub async fn clear_history(app: AppHandle, what: History<bool>, minutes: Option<u32>) -> Reply<()> {
    run(app, move |app| app.clear_history(&what, minutes)).await
}

#[tauri::command]
pub async fn read_text(app: AppHandle, file: Known) -> Reply<(String, bool)> {
    run(app, move |app| preview::text(&file.path(app)?)).await
}

/// A layer of a Photoshop file. The outermost ones have no group.
#[derive(Serialize)]
pub struct LayerRow {
    name: String,
    what: What,
    visible: bool,
    opacity: u8,
    /// Only shows where the layer below it does.
    clipped: bool,
    /// What cannot be drawn like Photoshop does.
    inexact: Option<&'static str>,
    group: Option<usize>,
}

#[derive(Serialize)]
pub struct LayerList {
    /// From the bottom to the top. A group comes after the layers in it.
    rows: Vec<LayerRow>,
    /// Whether Photoshop saved the finished picture too.
    finished: bool,
}

/// `screen` is how large the picture is seen.
#[tauri::command]
pub async fn layers(app: AppHandle, file: Known, screen: (u32, u32)) -> Reply<LayerList> {
    run(app, move |app| {
        let opened = app.media.layers(&file.path(app)?, Some(screen))?;
        let layers = &opened.all.layers;
        let mut group = vec![None; layers.len()];
        for (at, layer) in layers.iter().enumerate() {
            layer.children.iter().for_each(|child| group[*child] = Some(at));
        }
        let rows = layers.iter().zip(group).map(|(l, group)| LayerRow {
            name: l.name.clone(),
            what: l.what,
            visible: l.visible,
            opacity: l.opacity,
            clipped: l.clipped,
            inexact: l.inexact,
            group,
        });
        Ok(LayerList { rows: rows.collect(), finished: opened.all.finished })
    })
    .await
}

#[tauri::command]
pub async fn open_file(app: AppHandle, file: Known, in_folder: bool) -> Reply<()> {
    run(app, move |app| {
        let path = file.path(app)?;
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

/// Shows a new file that is not in the list.
#[tauri::command]
pub async fn show_in_folder(app: AppHandle, path: PathBuf) -> Reply<()> {
    run(app, move |app| Ok(app.handle.opener().reveal_item_in_dir(path)?)).await
}

/// A file as the interface knows it. When files came or went since, its number may belong to another one by now.
#[derive(Deserialize)]
pub struct Known {
    id: Id,
    path: String,
}

impl Known {
    fn id(&self, library: &Library) -> Option<Id> {
        let is_it = |id: &Id| library.path(*id).is_some_and(|p| p.to_string_lossy() == self.path);
        Some(self.id).filter(is_it).or_else(|| library.find(Path::new(&self.path)))
    }

    /// Only if the filter does not hide it.
    fn shown(&self, library: &Library) -> Option<Id> {
        self.id(library).filter(|id| library.shows(*id))
    }

    fn find(&self, library: &Library) -> Result<(Id, PathBuf)> {
        let found = self.id(library).and_then(|id| Some((id, library.path(id)?)));
        found.context("This file is no longer in the list.")
    }

    fn path(&self, app: &App) -> Result<PathBuf> {
        Ok(self.find(&app.view().library)?.1)
    }
}

// Tagging and moving

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    edit: Option<Edit>,
    move_files: bool,
    shared: Option<Shared>,
    clash: Option<Clash>,
    /// Whether this goes on after a question. It is about the same files then, whichever are selected by now.
    answered: bool,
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
    failed: usize,
    /// The first few reasons.
    errors: Vec<String>,
    untaggable: usize,
    not_moved: usize,
    cancelled: bool,
}

const ERRORS_SHOWN: usize = 20;

/// `noted` hears when other files can be selected, because from then on it is known which ones this is about.
#[tauri::command]
pub async fn apply(app: AppHandle, change: Change, noted: Channel<()>) -> Reply<Changed> {
    run(app, move |app| {
        app.work("Tagging", |job| {
            let asked = std::mem::take(&mut *app.asked.lock().unwrap());
            let ids = {
                let view = app.view();
                if change.answered {
                    let mut ids: Vec<Id> = asked.iter().filter_map(|path| view.library.find(path)).collect();
                    ids.sort_unstable();
                    ids
                } else {
                    view.chosen()
                }
            };
            let _ = noted.send(());
            ensure!(!ids.is_empty(), "No file is selected.");
            let move_to = if change.move_files {
                let to = app.workspace()?.move_to.context("Choose a folder to move files to first.")?;
                Some(PathBuf::from(to))
            } else {
                None
            };
            let settings = app.store().settings()?;
            let preset = |key: &str| settings.get(key).cloned().unwrap_or_default();
            let what = what(&app.view().library, &ids);
            let to = move_to.as_deref().map(name_of);
            job.begin(&match &to {
                None => format!("Tagging {what}"),
                Some(to) => format!("Moving {what} to {to}"),
            });
            let request = Request {
                edit: change.edit,
                shared: change.shared.or_else(|| serde_json::from_value(preset("shared")).ok()),
                clash: change.clash.or_else(|| serde_json::from_value(preset("clash")).ok()),
                move_to,
                ids,
            };
            let done = |what: &str, tags: bool| match &to {
                None => format!("Tagged {what}"),
                Some(to) if tags => format!("Tagged {what} → {to}"),
                Some(to) => format!("Moved {what} to {to}"),
            };
            let changed = change_files(app, job, &request, &what, done)?;
            if let Changed::Ask { .. } = changed {
                let library = app.view().library.clone();
                *app.asked.lock().unwrap() = request.ids.iter().filter_map(|id| library.path(*id)).collect();
            }
            Ok(changed)
        })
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
        let to = to.map(|t| t.trim().to_owned());
        with_tag(app, &tag, |job, ids| {
            let count = plural(ids.len(), "file");
            let edit = Some(Edit::Replace { from: tag.clone(), to: to.clone() });
            let request = Request { ids, edit, shared: Some(Shared::Share), ..Default::default() };
            let (tag, to) = (named(&tag), to.as_deref().map(named));
            job.begin(&match &to {
                Some(to) => format!("Renaming {tag} to {to}"),
                None => format!("Removing {tag}"),
            });
            let done = |what: &str, _| match &to {
                Some(to) => format!("Renamed {tag} to {to} in {what}"),
                None => format!("Removed {tag} from {what}"),
            };
            change_files(app, job, &request, &count, done)
        })
    })
    .await
}

/// `done` makes the text for afterwards, from what was changed and whether that gave files other tags. The files have to
/// be looked up in the same task, because their numbers can change before it.
fn change_files(app: &App, job: &Job, request: &Request, what: &str, done: impl Fn(&str, bool) -> String) -> Result<Changed> {
    // This can take long, and the files can be looked at meanwhile.
    let library = app.view().library.clone();
    let plan = ops::plan(&library, request)?;
    drop(library);
    if job.cancel.load(Relaxed) {
        return Ok(Changed::Done(Summary { cancelled: true, ..Default::default() }));
    }
    if plan.needs_answer() {
        return Ok(Changed::Ask { questions: plan.questions });
    }
    let Plan { mut units, changes_tags, untaggable, not_moved, .. } = plan;
    let done = |what: &str| done(what, changes_tags);
    Ok(Changed::Done(Summary { untaggable, not_moved, ..perform(app, what, done, &mut units, job)? }))
}

/// Writes the steps down, does them, and brings the list and bookmarks up to date.
fn perform(app: &App, what: &str, done: impl Fn(&str) -> String, units: &mut [Unit], job: &Job) -> Result<Summary> {
    app.handle.state::<Player>().release(units.iter().flat_map(|u| &u.steps).flat_map(Step::paths));
    perform_by(app, what, done, units, |units, _| ops::run(units, &job.cancel, |done| job.progress(done, units.len())))
}

/// `act` does it. It gets the number under which the steps were written down.
fn perform_by(
    app: &App,
    what: &str,
    done: impl Fn(&str) -> String,
    units: &mut [Unit],
    act: impl FnOnce(&mut [Unit], i64) -> Outcome,
) -> Result<Summary> {
    if units.is_empty() {
        return Ok(Summary::default());
    }
    let mut label = done(what);
    let id = app.store().begin_operation(&label, units)?;
    let outcome = act(units, id);
    let failed = outcome.failed;
    if !failed.is_empty() {
        label = done(&part(outcome.done, units.len()));
        app.store().relabel_operation(id, &label)?;
    }
    app.store().finish_operation(id, failed.keys().copied())?;

    let mut view = app.view();
    let journeys = ops::journeys(&view.library, units, &failed);
    ops::update_library(view.library_mut(), units, &failed);
    let made: Vec<_> =
        units.iter().enumerate().filter(|(at, _)| !failed.contains_key(at)).filter_map(|(_, u)| u.made.clone()).collect();
    view.add(&made);
    drop(view);
    app.follow(journeys)?;
    app.tell_library();

    let errors: Vec<String> = failed.into_values().filter(|e| e != "cancelled").collect();
    Ok(Summary {
        label: if outcome.done > 0 { label } else { String::new() },
        failed: errors.len(),
        errors: errors.into_iter().take(ERRORS_SHOWN).collect(),
        cancelled: outcome.cancelled,
        ..Default::default()
    })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Undone {
    label: String,
    errors: Vec<String>,
    /// How far it came before it was cancelled.
    part: Option<String>,
    /// The tag list that something was put back into.
    list: Option<i64>,
}

/// What undo would take back.
#[tauri::command]
pub async fn undoable(app: AppHandle) -> Reply<Option<HistoryItem>> {
    run(app, |app| app.store().last_operation()).await
}

#[tauri::command]
pub async fn undo(app: AppHandle) -> Reply<Undone> {
    run(app, |app| {
        let last = app.store().last_operation()?.context("There is nothing to undo.")?;
        let list = app.store().undo_list_change(&last)?;
        if list.is_some() {
            return Ok(Undone { label: last.label, errors: vec![], part: None, list });
        }
        app.work(&format!("Undoing: {}", last.label), |job| {
            let units = app.store().operation(last.id)?;
            app.handle.state::<Player>().release(units.iter().flatten().flat_map(Step::paths));
            app.store().reopen_operation(last.id)?;
            let undone = ops::undo(&units, &job.cancel, |done| job.progress(done, units.len()));
            app.store().finish_undo(&last, units.len(), &undone)?;

            let mut view = app.view();
            undone.update_library(view.library_mut());
            view.remove(&undone.removed);
            drop(view);
            app.store().forget_files(&undone.removed)?;
            app.follow(undone.journeys())?;
            app.tell_library();
            let part = undone.cancelled.then(|| part(units.len() - undone.left.len(), units.len()));
            Ok(Undone { label: last.label, errors: undone.failed.into_iter().take(ERRORS_SHOWN).collect(), part, list: None })
        })
    })
    .await
}

/// Takes one moved file back to where it came from, with the tags it has now.
#[tauri::command]
pub async fn return_file(app: AppHandle, file: Known) -> Reply<Summary> {
    run(app, move |app| {
        let name = name_of(Path::new(&file.path));
        app.work(&format!("Moving {name} back"), |job| {
            let library = app.view().library.clone();
            let (id, path) = file.find(&library)?;
            let from =
                app.store().moved_from(&path.to_string_lossy())?.context("It is no longer known where this file came from.")?;
            let unit = ops::plan_return(&library, id, Path::new(&from))?;
            drop(library);
            perform(app, &name, |what| format!("Moved {what} back"), &mut [unit], job)
        })
    })
    .await
}

// Saving and copying

/// A new file to be made from another one.
#[derive(Clone, Deserialize)]
pub struct Wanted {
    name: Name,
    #[serde(flatten)]
    content: Content,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum Content {
    Picture {
        format: Format,
        /// For a JPG, up to 100.
        quality: u8,
        #[serde(flatten)]
        seen: Seen,
    },
    /// Pages of a PDF as one of their own.
    Pages { pages: Vec<u32> },
    /// A part of a video or sound.
    Clip(Clip),
}

impl Content {
    fn extension(&self) -> &'static str {
        match self {
            Content::Picture { format, .. } => format.extension(),
            Content::Pages { .. } => "pdf",
            Content::Clip(clip) => clip.format.extension(),
        }
    }
}

/// How a file is seen, and which part of it.
#[derive(Clone, Default, Deserialize)]
pub struct Seen {
    /// For the layers of a Photoshop file, from 0 for hidden to 255. Without them, it is the finished picture.
    looks: Option<Vec<u8>>,
    /// For the picture of a video at this time.
    at: Option<f64>,
    /// For a document.
    page: Option<Page>,
    #[serde(flatten)]
    cut: Cut,
}

impl Seen {
    /// Lets something be done with these pixels.
    fn of<T>(&self, app: &App, path: &Path, asking: Asking, task: impl FnOnce(export::View) -> Result<T>) -> Result<T> {
        if let Some(looks) = &self.looks {
            let layers = app.media.layers(path, None)?;
            return task(export::View::new(export::Seen::Layers(&layers.all, looks), &self.cut)?);
        }
        let of = |picture: &Whole, cut: &Cut| task(export::View::new(export::Seen::Picture(picture), cut)?);
        if let Some(at) = self.at {
            return of(&Whole::of_png(&frame(app, path, at)?)?, &self.cut);
        }
        if let Some(page) = self.page {
            return of(&asking.page(path, page)?, &self.cut);
        }
        match app.media.whole(path) {
            // It is already cut when it comes back.
            Err(e) if e.is::<OnlyWebView>() => {
                of(&asking.svg(&e.downcast::<OnlyWebView>()?.0, self.cut.clone())?, &Cut::default())
            }
            whole => of(&*whole?, &self.cut),
        }
    }
}

/// The player has the picture that is on screen. Without it, the file has to be opened again.
fn frame(app: &App, path: &Path, at: f64) -> Result<Vec<u8>> {
    let player = app.handle.state::<Player>();
    match tauri::async_runtime::block_on(player.frame(path))? {
        Some(png) => Ok(png),
        None => clip::frame(&player::program(&app.handle)?, path, at),
    }
}

/// Where new files go.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    /// Next to the originals.
    Beside,
    /// A folder of this name in the opened one.
    Exports,
    At(PathBuf),
}

#[derive(Default, Serialize)]
pub struct Saved {
    #[serde(flatten)]
    summary: Summary,
    /// The first new file.
    path: Option<String>,
}

/// Makes new files from one, with its tags.
#[tauri::command]
pub async fn save(app: AppHandle, file: Known, wanted: Vec<Wanted>, place: Place, ask: Channel<Ask>) -> Reply<Saved> {
    run(app, move |app| {
        let original = file.path(app)?;
        save_all(app, wanted.into_iter().map(|w| (original.clone(), w)).collect(), &place, &ask)
    })
    .await
}

/// What becomes of the selected files, by what they are.
#[derive(Deserialize)]
pub struct Every {
    picture: Option<Wanted>,
    video: Option<Wanted>,
    sound: Option<Wanted>,
    document: Option<EachPage>,
}

/// One picture of each page.
#[derive(Deserialize)]
struct EachPage {
    format: Format,
    quality: u8,
    dpi: u32,
}

impl EachPage {
    fn picture(&self, number: u32) -> Wanted {
        let seen = Seen { page: Some(Page { number, dpi: self.dpi }), ..Default::default() };
        let content = Content::Picture { format: self.format, quality: self.quality, seen };
        Wanted { name: Name::Added(format!("page {number}")), content }
    }
}

#[tauri::command]
pub async fn save_every(app: AppHandle, every: Every, place: Place, ask: Channel<Ask>, noted: Channel<()>) -> Reply<Saved> {
    run(app, move |app| {
        let (mut files, documents) = {
            let chosen = Chosen::of(app);
            let _ = noted.send(());
            let kinds: [(_, Fits); 3] = [(every.picture, is_picture), (every.video, is_video), (every.sound, is_sound)];
            let mut files = vec![];
            for (wanted, fits) in kinds {
                let Some(wanted) = wanted else { continue };
                files.extend(chosen.paths(fits).into_iter().map(|path| (path, wanted.clone())));
            }
            (files, if every.document.is_some() { chosen.paths(is_document) } else { vec![] })
        };
        if let (Some(page), false) = (every.document, documents.is_empty()) {
            let Some(counts) = count_pages(app, &documents, &ask)? else {
                return Ok(Saved { summary: Summary { cancelled: true, ..Default::default() }, ..Default::default() });
            };
            let pages = |(path, count): (PathBuf, u32)| (1..=count).map(move |number| (path.clone(), number));
            files.extend(documents.into_iter().zip(counts).flat_map(pages).map(|(path, number)| (path, page.picture(number))));
        }
        save_all(app, files, &place, &ask)
    })
    .await
}

/// How many pages each of these has, or nothing if the user has had enough.
fn count_pages(app: &App, documents: &[PathBuf], ask: &Channel<Ask>) -> Result<Option<Vec<u32>>> {
    app.work("Counting pages", |job| {
        let asking = Asking { drawings: &app.drawings, ask, cancel: &job.cancel };
        // One that cannot be opened says why when its first page is asked for.
        let counts: Vec<_> = documents.iter().map(|_| AtomicU32::new(1)).collect();
        let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let count = || loop {
            let at = next.fetch_add(1, Relaxed);
            let Some(path) = documents.get(at).filter(|_| !job.cancel.load(Relaxed)) else { break };
            if let Ok(pages) = asking.count(path) {
                counts[at].store(pages, Relaxed);
            }
            job.progress(done.fetch_add(1, Relaxed) + 1, documents.len());
        };
        thread::scope(|scope| (0..at_once()).for_each(|_| drop(scope.spawn(count))));
        Ok((!job.cancel.load(Relaxed)).then(|| counts.into_iter().map(AtomicU32::into_inner).collect()))
    })
}

/// How many files are written together. The disk would hardly be faster with more.
fn at_once() -> usize {
    thread::available_parallelism().map_or(1, |n| n.get().min(4))
}

fn save_all(app: &App, files: Vec<(PathBuf, Wanted)>, place: &Place, ask: &Channel<Ask>) -> Result<Saved> {
    let library = app.view().library.clone();
    let folder = match place {
        Place::Beside => None,
        Place::Exports => Some(library.root().join("Exports")),
        Place::At(folder) => Some(folder.clone()),
    };
    let new = |(original, wanted): &(PathBuf, Wanted)| New {
        original: original.clone(),
        name: wanted.name.clone(),
        extension: wanted.content.extension(),
    };
    let mut units = create::plan(&library, &files.iter().map(new).collect::<Vec<_>>(), folder.as_deref())?;
    drop(library);
    let what = match units.as_slice() {
        [Unit { made: Some((_, path)), .. }] => name_of(path),
        many => plural(many.len(), "file"),
    };
    let there = folder.map_or(String::new(), |f| format!(" in {}", name_of(&f)));
    app.work(&format!("Saving {what}"), |job| {
        let asking = Asking { drawings: &app.drawings, ask, cancel: &job.cancel };
        let (done, turns, videos) = (AtomicUsize::new(0), export::Turns::default(), Mutex::new(()));
        let write = |at: usize, to: &Path| {
            let (original, wanted) = &files[at];
            let share = |share| {
                ensure!(!job.cancel.load(Relaxed), "Cancelled.");
                job.part(done.load(Relaxed), files.len(), share);
                Ok(())
            };
            match &wanted.content {
                Content::Picture { format, quality, seen } => {
                    // Layers are only read where they are being drawn.
                    let _turn = seen.looks.is_none().then(|| turns.wait_for(original));
                    let progress = |rows, all| share(rows as f64 / all as f64);
                    let mut out = BufWriter::new(File::options().write(true).open(to)?);
                    seen.of(app, original, asking, |view| view.write(*format, *quality, &mut out, &progress))?;
                    out.flush()?;
                }
                Content::Pages { pages } => {
                    share(0.0)?;
                    std::fs::write(to, asking.pages(original, pages.clone())?)?;
                }
                Content::Clip(clip) => {
                    // One video already keeps every core busy.
                    let _turn = clip.format.has_picture().then(|| videos.lock().unwrap());
                    share(0.0)?;
                    clip::save(&player::program(&app.handle)?, original, clip, to, &share)?;
                }
            }
            done.fetch_add(1, Relaxed);
            Ok(())
        };
        let summary = perform_by(
            app,
            &what,
            |what| format!("Saved {what}{there}"),
            &mut units,
            |units, id| create::run(units, at_once(), &job.cancel, write, |at, n, step| app.store().note_step(id, at, n, step)),
        )?;
        let path = units.iter().filter_map(|u| u.made.as_ref()).map(|(_, path)| path).find(|path| path.exists());
        Ok(Saved { summary, path: path.map(|p| p.to_string_lossy().into_owned()) })
    })
}

/// The selected files, and the list that has them under these numbers.
struct Chosen {
    library: Arc<Library>,
    ids: Vec<Id>,
}

type Fits = fn(formats::Format) -> bool;

fn is_picture(format: formats::Format) -> bool {
    format.viewer == Viewer::Picture
}

fn is_layered(format: formats::Format) -> bool {
    format.nature == Nature::Layers
}

fn is_document(format: formats::Format) -> bool {
    format.viewer == Viewer::Pdf
}

fn is_video(format: formats::Format) -> bool {
    format.viewer == Viewer::Player && format.kind == Kind::Video
}

fn is_sound(format: formats::Format) -> bool {
    format.viewer == Viewer::Player && format.kind == Kind::Audio
}

impl Chosen {
    fn of(app: &App) -> Self {
        let view = app.view();
        Chosen { ids: view.chosen(), library: view.library.clone() }
    }

    fn paths(&self, fits: Fits) -> Vec<PathBuf> {
        self.library.of_format(&self.ids, fits).into_iter().filter_map(|id| self.library.path(id)).collect()
    }

    fn count(&self, fits: Fits) -> usize {
        self.library.of_format(&self.ids, fits).len()
    }
}

/// What of the selected files can be exported.
#[derive(Serialize)]
pub struct Counted {
    pictures: usize,
    /// How many of the pictures are from Photoshop.
    layered: usize,
    videos: usize,
    sounds: usize,
    documents: usize,
}

#[tauri::command]
pub async fn count_selected(app: AppHandle) -> Reply<Counted> {
    run(app, |app| {
        let chosen = Chosen::of(app);
        // Parts of video and sound are made by the player.
        let played = |fits| if player::program(&app.handle).is_ok() { chosen.count(fits) } else { 0 };
        Ok(Counted {
            pictures: chosen.count(is_picture),
            layered: chosen.count(is_layered),
            videos: played(is_video),
            sounds: played(is_sound),
            documents: chosen.count(is_document),
        })
    })
    .await
}

/// Gets a drawing that was asked for, or the reason why there is none.
#[tauri::command]
pub fn deliver(app: State<App>, request: ipc::Request) -> Reply<()> {
    let id = header(&request, "id").ok_or("The number of the drawing is missing.")?;
    app.drawings.arrived(
        id,
        match request.body() {
            InvokeBody::Raw(bytes) => Ok(match header(&request, "width") {
                Some(width) => Drawing::Pixels(width, bytes.clone()),
                None => Drawing::File(bytes.clone()),
            }),
            InvokeBody::Json(answer) => match answer["count"].as_u64() {
                Some(count) => Ok(Drawing::Count(count as u32)),
                None => Err(answer["error"].as_str().unwrap_or("It cannot be drawn.").into()),
            },
        },
    );
    Ok(())
}

#[tauri::command]
pub async fn copy_text(app: AppHandle, text: String) -> Reply<()> {
    run(app, move |app| app.with_clipboard(|c| c.set_text(text)).context("The text could not be copied")).await
}

/// Puts a picture into the clipboard, with every pixel.
#[tauri::command]
pub async fn copy(app: AppHandle, file: Known, seen: Seen, ask: Channel<Ask>) -> Reply<()> {
    run(app, move |app| {
        let path = file.path(app)?;
        app.work(&format!("Copying {}", name_of(&path)), |job| {
            let progress = |done, all| {
                ensure!(!job.cancel.load(Relaxed), "Cancelled.");
                job.part(0, 1, done as f64 / all as f64);
                Ok(())
            };
            let asking = Asking { drawings: &app.drawings, ask: &ask, cancel: &job.cancel };
            let picture = seen.of(app, &path, asking, |view| view.pixels(&progress))?;
            let (width, height) = (picture.width() as usize, picture.height() as usize);
            let image = arboard::ImageData { width, height, bytes: picture.into_raw().into() };
            app.with_clipboard(|c| c.set_image(image)).context("The picture could not be copied")
        })
    })
    .await
}

fn header(request: &ipc::Request, name: &str) -> Option<usize> {
    request.headers().get(name)?.to_str().ok()?.parse().ok()
}

#[tauri::command]
pub async fn auto_tag(app: AppHandle, noted: Channel<()>) -> Reply<Summary> {
    run(app, move |app| {
        let Chosen { ids, library } = Chosen::of(app);
        let _ = noted.send(());
        let command = app.workspace()?.auto_tag;
        ensure!(!command.trim().is_empty(), "Enter the command to run first.");
        ensure!(!ids.is_empty(), "No file is selected.");
        let what = what(&library, &ids);
        let paths: Vec<PathBuf> = ids.iter().filter_map(|id| library.path(*id)).collect();
        drop(library);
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
                app.store().finish_operation(id, [])?;
                ops::update_library(app.view().library_mut(), &units, &BTreeMap::new());
                app.tell_library();
            }
            Ok(Summary {
                label: if went_well > 0 { label } else { String::new() },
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

fn what(library: &Library, ids: &[Id]) -> String {
    match ids {
        [id] => library.path(*id).map(|p| name_of(&p)).unwrap_or_default(),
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
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// A name in a sentence. The marks around it (Unicode's "isolates") keep its writing direction from mixing up the
/// words beside it, and tell the interface what it can shorten.
fn named(name: &str) -> String {
    format!("\u{2068}{}\u{2069}", name.replace(['\u{2068}', '\u{2069}'], ""))
}

fn name_of(path: &Path) -> String {
    named(&file_name(path))
}

// Tag lists

#[derive(Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum ListEdit {
    Read,
    Rename { name: String },
    AddTags { names: Vec<String>, group: Option<i64> },
    DeleteTags { ids: Vec<i64> },
    RenameTag { id: i64, name: String },
    LockTags { ids: Vec<i64>, locked: bool },
    MoveTags { ids: Vec<i64>, group: Option<i64>, before: Option<i64> },
    AddGroup { name: String },
    RenameGroup { id: i64, name: String },
    DeleteGroup { id: i64 },
    MoveGroup { id: i64, before: Option<i64> },
    // Everything at once, as it was written in a text.
    Rewrite { sections: Vec<Section> },
}

#[derive(Serialize)]
pub struct Edited {
    list: TagList,
    /// What was done, if it can be undone.
    label: Option<String>,
}

/// Changes a tag list and returns how it looks now.
#[tauri::command]
pub async fn edit_list(app: AppHandle, list: i64, edit: ListEdit) -> Reply<Edited> {
    run(app, move |app| {
        let mut store = app.store();
        let mut label = None;
        match edit {
            ListEdit::Read => {}
            ListEdit::Rename { name } => store.rename_list(list, &name)?,
            ListEdit::AddTags { names, group } => {
                let names: Vec<String> = names.iter().flat_map(|n| tagfile::split(n)).collect();
                store.add_tags(list, group, &names)?;
            }
            ListEdit::DeleteTags { ids } => {
                let what = match ids[..] {
                    [id] => store.list(list)?.tags.into_iter().find(|t| t.id == id).map(|t| named(&t.name)),
                    _ => None,
                };
                let text = format!("Deleted {} from the list", what.unwrap_or_else(|| plural(ids.len(), "tag")));
                store.delete_tags(list, &ids, label.insert(text))?;
            }
            ListEdit::RenameTag { id, name } => store.rename_tag(id, &name)?,
            ListEdit::LockTags { ids, locked } => store.lock_tags(&ids, locked)?,
            ListEdit::MoveTags { ids, group, before } => store.move_tags(list, &ids, group, before)?,
            ListEdit::AddGroup { name } => drop(store.add_group(list, &name)?),
            ListEdit::RenameGroup { id, name } => store.rename_group(id, &name)?,
            ListEdit::DeleteGroup { id } => {
                let group = store.list(list)?.groups.into_iter().find(|g| g.id == id).context("This group no longer exists.")?;
                store.delete_group(list, id, label.insert(format!("Deleted the group {}", named(&group.name))))?;
            }
            ListEdit::MoveGroup { id, before } => store.move_group(list, id, before)?,
            ListEdit::Rewrite { sections } => {
                let text = format!("Edited {}", named(&store.list(list)?.name));
                store.rewrite_list(list, &sections, label.insert(text))?;
            }
        }
        Ok(Edited { list: store.list(list)?, label })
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

/// Returns the copy.
#[tauri::command]
pub async fn duplicate_list(app: AppHandle, list: i64) -> Reply<i64> {
    run(app, move |app| app.store().duplicate_list(list)).await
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
pub async fn play(app: AppHandle, file: Known) -> Reply<()> {
    let path = file.path(&app.state::<App>()).map_err(|e| e.to_string())?;
    let settings = app.state::<App>().store().settings().unwrap_or_default();
    app.state::<Player>().open(&path, &settings).await.map_err(|e| format!("{e:#}"))
}

/// This and `stop_player` are not async, so they take effect in the order they were sent.
#[tauri::command]
pub fn player_bounds(app: AppHandle, bounds: Option<Bounds>) {
    app.state::<Player>().place(bounds);
}

/// Not async, so that one comes after the other.
#[tauri::command]
pub fn player_set(app: AppHandle, name: String, value: Value) -> Reply<()> {
    app.state::<Player>().set(&name, value).map_err(|e| e.to_string())
}

/// Tells how loud each part of a file is, as far as that is known.
#[tauri::command]
pub async fn waves(app: AppHandle, file: Known, duration: f64, tell: Channel<Vec<u8>>) -> Reply<()> {
    run(app, move |app| {
        ensure!(duration > 0.0, "It has no length.");
        let program = player::program(&app.handle)?;
        let tell = |levels| drop(tell.send(levels));
        app.handle.state::<Player>().waves.listen(&program, &file.path(app)?, duration, tell)
    })
    .await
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

/// Returns the workspace that has this folder now.
pub fn startup_folder(app: &App, folder: &Path) -> Result<i64> {
    if !folder.is_dir() {
        bail!("{} is not a folder.", folder.display());
    }
    let mut workspace = app.workspace()?;
    workspace.folder = Some(std::path::absolute(folder)?.to_string_lossy().into_owned());
    app.store().save_workspace(&workspace)?;
    Ok(workspace.id)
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
