//! What the app knows while it runs. The interface asks for it and never keeps its own copy.

use crate::drawings::Drawings;
use crate::media::Media;
use anyhow::{anyhow, Result};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use tag_core::library::{self, mark, Id, Library, Shift};
use tag_core::ops::Journey;
use tag_core::store::{History, Store, Workspace};
use tauri::{AppHandle, Emitter, Manager};

pub struct App {
    pub handle: AppHandle,
    pub store: Mutex<Store>,
    pub view: Mutex<View>,
    pub data_file: PathBuf,
    /// Shown once after the start, such as what was imported.
    pub messages: Mutex<Vec<String>>,
    /// Held while files are being changed, so that nothing else changes them or swaps the list.
    work: Mutex<()>,
    cancel_work: Mutex<Arc<AtomicBool>>,
    cancel_scan: Mutex<Arc<AtomicBool>>,
    /// Counts selections, so that reading the tags of an outdated one stops early.
    pub selection: AtomicU64,
    pub media: Arc<Media>,
    /// Kept, because on Linux what was copied is gone together with it.
    clipboard: Mutex<Option<arboard::Clipboard>>,
    pub drawings: Drawings,
}

/// The opened folder as it is being looked at.
#[derive(Default)]
pub struct View {
    /// Shared with running jobs. A change made meanwhile copies it first.
    pub library: Arc<Library>,
    pub cursor: Option<Id>,
    /// Where a Shift+click selection starts.
    pub anchor: usize,
    /// The file the workspace was left at, until the scan finds it.
    wanted: Option<PathBuf>,
    pub scanning: bool,
    /// Which search for the files with a tag the filter of the library is from.
    pub search: u32,
    /// What happened to files during the scan, which later results of the scan do not know about.
    news: Vec<News>,
    unreadable: Vec<String>,
}

enum News {
    Went(Vec<Journey>),
    /// New files, each after the one it was made from.
    Came(Vec<(PathBuf, PathBuf)>),
    Gone(Vec<PathBuf>),
}

impl News {
    fn apply(&self, library: &mut Library) {
        match self {
            News::Went(journeys) => {
                // One that was renamed and moved made two journeys.
                let mut now: HashMap<&Path, Id> = HashMap::new();
                let mut changes = vec![];
                for Journey { from, to, .. } in journeys {
                    let Some(id) = now.remove(from.as_path()).or_else(|| library.find(from)) else { continue };
                    now.insert(to, id);
                    changes.push((id, to.clone()));
                }
                library.relocate(&changes);
                changes.iter().for_each(|(_, to)| library.refresh_tagged(to));
            }
            News::Came(made) => {
                let unknown = made.iter().filter(|(_, path)| library.find(path).is_none());
                let new: Vec<_> = unknown.filter_map(|(from, path)| Some((library.find(from)?, path.clone()))).collect();
                library.insert(&new);
            }
            News::Gone(paths) => {
                let ids: Vec<_> = paths.iter().filter_map(|p| library.find(p)).collect();
                library.remove(&ids);
            }
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LibraryInfo {
    total: usize,
    shown: usize,
    tagged: usize,
    bookmarked: usize,
    scanning: bool,
    unreadable: Vec<String>,
}

#[derive(Serialize, Clone)]
struct JobInfo<'a> {
    label: &'a str,
    done: usize,
    total: usize,
    /// The numbers are hundredths of one file, not files.
    percent: bool,
}

impl App {
    pub fn new(handle: AppHandle, store: Store, data_file: PathBuf, messages: Vec<String>) -> Self {
        App {
            handle,
            store: Mutex::new(store),
            view: Mutex::default(),
            data_file,
            messages: Mutex::new(messages),
            work: Mutex::default(),
            cancel_work: Mutex::default(),
            cancel_scan: Mutex::default(),
            selection: AtomicU64::new(0),
            media: Media::start(),
            clipboard: Mutex::default(),
            drawings: Drawings::default(),
        }
    }

    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap()
    }

    pub fn with_clipboard(&self, work: impl FnOnce(&mut arboard::Clipboard) -> Result<(), arboard::Error>) -> Result<()> {
        let mut clipboard = self.clipboard.lock().unwrap();
        let clipboard = match &mut *clipboard {
            Some(known) => known,
            none => none.insert(arboard::Clipboard::new()?),
        };
        Ok(work(clipboard)?)
    }

    pub fn view(&self) -> MutexGuard<'_, View> {
        self.view.lock().unwrap()
    }

    pub fn workspace(&self) -> Result<Workspace> {
        let store = self.store();
        let wanted = store.settings()?.get("workspace").and_then(|v| v.as_i64());
        let mut all = store.workspaces()?;
        if all.is_empty() {
            store.add_workspace("Default")?;
            all = store.workspaces()?;
        }
        let at = all.iter().position(|w| Some(w.id) == wanted).unwrap_or(0);
        Ok(all.swap_remove(at))
    }

    // Opening a folder

    /// Lists the active workspace's folder in the background. The interface hears about it by event.
    pub fn open(&self) -> Result<()> {
        let _idle = self.idle()?;
        let workspace = self.workspace()?;
        let cancel = Arc::new(AtomicBool::new(false));
        std::mem::replace(&mut *self.cancel_scan.lock().unwrap(), cancel.clone()).store(true, Relaxed);
        {
            let mut view = self.view();
            let mut library = Library::default();
            library.set_filter(view.library.filter());
            *view = View {
                library: Arc::new(library),
                wanted: workspace.current.map(PathBuf::from).filter(|p| p.is_file()),
                scanning: workspace.folder.is_some(),
                ..View::default()
            };
        }
        self.tell_library();
        let folder = workspace.folder.map(PathBuf::from);
        self.media.enter(folder.as_deref());
        let Some(folder) = folder else { return Ok(()) };
        let handle = self.handle.clone();
        thread::spawn(move || {
            let app = handle.state::<App>();
            let result =
                library::scan(&folder, workspace.subfolders, &cancel, |found, complete| app.show(found, complete, &cancel));
            if cancel.load(Relaxed) {
                return;
            }
            let mut view = app.view();
            view.scanning = false;
            view.unreadable = match result {
                Ok(report) => report.unreadable,
                Err(e) => vec![format!("{}: {e}", folder.display())],
            };
            drop(view);
            app.tell_library();
        });
        Ok(())
    }

    fn show(&self, mut found: Library, complete: bool, cancel: &AtomicBool) {
        // Positions change with every result, so wait for a running job that uses them.
        let _idle = self.work.lock().unwrap();
        let mut view = self.view();
        if cancel.load(Relaxed) {
            return;
        }
        view.news.iter().for_each(|news| news.apply(&mut found));
        let _ = self.store().mark(&mut found);
        found.adopt(&view.library);
        view.cursor = view.cursor.and_then(|id| view.library.path(id)).and_then(|p| found.find(&p));
        view.library = Arc::new(found);
        if view.cursor.is_none() {
            let wanted = view.wanted.as_ref().and_then(|p| view.library.find(p));
            // Until the file from last time turns up, show nothing rather than jump around later.
            if wanted.is_some() || view.wanted.is_none() || complete {
                if let Some(id) = wanted.or_else(|| view.library.view_id(0)) {
                    view.look_at(id);
                    if wanted.is_some() || complete {
                        self.saw(&mut view, id);
                    }
                }
            }
        }
        drop(view);
        self.tell_library();
    }

    /// Notes that a file was really shown. While a folder is being read, others may be for a moment.
    pub fn saw(&self, view: &mut View, id: Id) {
        view.library_mut().set(id, mark::SEEN, true);
        if let Some(path) = view.library.path(id) {
            // Without this note, the file only counts as new again after a restart.
            let _ = self.store().add_viewed(&path.to_string_lossy());
        }
    }

    /// Lets bookmarks and history go along with files that went somewhere.
    pub fn follow(&self, journeys: Vec<Journey>) -> Result<()> {
        self.store().follow(&journeys)?;
        let mut view = self.view();
        self.store().mark_moved(view.library_mut(), &journeys)?;
        if view.scanning {
            view.news.push(News::Went(journeys));
        }
        Ok(())
    }

    pub fn clear_history(&self, what: &History<bool>, minutes: Option<u32>) -> Result<()> {
        let _idle = self.idle()?;
        self.store().clear_history(what, minutes)?;
        let mut view = self.view();
        self.store().mark(view.library_mut())?;
        drop(view);
        self.tell_library();
        Ok(())
    }

    pub fn tell_library(&self) {
        let info = {
            let view = self.view();
            let l = &view.library;
            LibraryInfo {
                total: l.len(),
                shown: l.view_len(),
                tagged: l.count(mark::TAGGED),
                bookmarked: l.count(mark::BOOKMARKED),
                scanning: view.scanning,
                unreadable: view.unreadable.clone(),
            }
        };
        let _ = self.handle.emit("library", info);
    }

    // Long tasks

    /// Keeps tasks from starting while the result is held. Fails while one is running.
    pub fn idle(&self) -> Result<MutexGuard<'_, ()>> {
        self.work.try_lock().map_err(|_| anyhow!("Wait until the current task is done, or cancel it."))
    }

    /// Runs one task at a time, with progress the interface can show and a way to cancel it.
    pub fn work<T>(&self, label: &str, task: impl FnOnce(&Job) -> Result<T>) -> Result<T> {
        let _busy = self.idle()?;
        let cancel = Arc::new(AtomicBool::new(false));
        *self.cancel_work.lock().unwrap() = cancel.clone();
        let info = JobInfo { label, done: 0, total: 0, percent: false };
        let job = Job { app: self, cancel, state: Mutex::new(Progress { info, shown: None }) };
        let result = thread::scope(|scope| {
            let (ended, end) = mpsc::channel::<()>();
            let job = &job;
            // Quick tasks are not worth a word. The others may take long before there is any progress to tell of.
            scope.spawn(move || {
                if end.recv_timeout(Duration::from_millis(250)) == Err(mpsc::RecvTimeoutError::Timeout) {
                    job.show(&mut job.state.lock().unwrap());
                }
            });
            let result = task(job);
            drop(ended);
            result
        });
        if job.state.lock().unwrap().shown.is_some() {
            let _ = self.handle.emit("job", None::<JobInfo>);
        }
        result
    }

    pub fn cancel(&self) {
        self.cancel_work.lock().unwrap().store(true, Relaxed);
    }
}

impl View {
    pub fn library_mut(&mut self) -> &mut Library {
        Arc::make_mut(&mut self.library)
    }

    /// Lists new files after the ones they were made from.
    pub fn add(&mut self, made: &[(PathBuf, PathBuf)]) {
        // The others are in folders that are not open.
        let listed = |(from, path): &&(PathBuf, PathBuf)| {
            path.parent().is_some_and(|folder| self.library.covers(folder) || from.parent() == Some(folder))
        };
        let made: Vec<_> = made.iter().filter(listed).cloned().collect();
        let new: Vec<_> = made.iter().filter_map(|(from, path)| Some((self.library.find(from)?, path.clone()))).collect();
        if !new.is_empty() {
            self.shift(0, |library| library.insert(&new));
        }
        if self.scanning {
            self.news.push(News::Came(made));
        }
    }

    /// Takes files off the list that are gone.
    pub fn remove(&mut self, paths: &[PathBuf]) {
        let ids: Vec<Id> = paths.iter().filter_map(|p| self.library.find(p)).collect();
        if !ids.is_empty() {
            self.shift(ids.len(), |library| library.remove(&ids));
        }
        if self.scanning {
            self.news.push(News::Gone(paths.to_vec()));
        }
    }

    fn shift(&mut self, gone: usize, change: impl FnOnce(&mut Library) -> Shift) {
        let place = self.cursor.and_then(|id| self.library.view_position(id));
        // The file on screen, and the ones before it in case it goes. A new file comes after its original.
        let near: Vec<Id> =
            place.into_iter().flat_map(|at| (0..=at).rev().take(gone + 1)).filter_map(|at| self.library.view_id(at)).collect();
        let first = self.library.view_id(self.anchor);
        let shift = change(self.library_mut());
        let position = |id: Id| shift.now(id).and_then(|id| self.library.view_position(id));
        self.anchor = first.and_then(position).unwrap_or_default();
        self.cursor = self.cursor.and_then(|id| shift.now(id));
        if self.cursor.is_none() {
            let next = near.into_iter().find_map(|id| shift.now(id)).or_else(|| self.library.view_id(0));
            next.into_iter().for_each(|id| self.look_at(id));
        }
    }

    /// Selects one file and nothing else.
    pub fn look_at(&mut self, id: Id) {
        self.wanted = None;
        let position = self.library.view_position(id);
        let selected = self.library.count(mark::SELECTED);
        let library = self.library_mut();
        if selected > 0 {
            library.select(0..0);
        }
        library.set(id, mark::SELECTED, true);
        self.cursor = Some(id);
        self.anchor = position.unwrap_or(self.anchor);
    }

    /// The selected files, or the one being looked at.
    pub fn chosen(&self) -> Vec<Id> {
        let ids = self.library.marked(mark::SELECTED);
        if ids.is_empty() {
            self.cursor.into_iter().collect()
        } else {
            ids
        }
    }
}

pub struct Job<'a> {
    app: &'a App,
    pub cancel: Arc<AtomicBool>,
    state: Mutex<Progress<'a>>,
}

struct Progress<'a> {
    info: JobInfo<'a>,
    /// When the interface last heard of it, if it did.
    shown: Option<Instant>,
}

impl Job<'_> {
    pub fn progress(&self, done: usize, total: usize) {
        self.tell(done, total, false);
    }

    /// The same for files that take long, with how much of the current one is done.
    pub fn part(&self, file: usize, files: usize, share: f64) {
        match files {
            1 => self.tell((share * 100.0) as usize, 100, true),
            _ => self.tell(file, files, false),
        }
    }

    /// The interface hears of it at most ten times a second.
    fn tell(&self, done: usize, total: usize, percent: bool) {
        // If another thread has news at the same moment, that is enough.
        let Ok(mut state) = self.state.try_lock() else { return };
        state.info = JobInfo { done: done.max(state.info.done), total, percent, ..state.info };
        if state.shown.is_some_and(|at| at.elapsed() >= Duration::from_millis(100)) {
            self.show(&mut state);
        }
    }

    fn show(&self, state: &mut Progress) {
        state.shown = Some(Instant::now());
        let _ = self.app.handle.emit("job", Some(&state.info));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn news_reaches_a_list_that_was_read_before() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name);
        fs::create_dir(at("完了")).unwrap();
        let write = |names: &[&str]| names.iter().for_each(|name| fs::write(at(name), "tag").unwrap());
        write(&["1 夏.jpg", "2 صيف.jpg", "2 صيف.txt", "3 лето.jpg", "4 verano.jpg"]);
        let mut library = Library::default();
        library::scan(folder.path(), false, &AtomicBool::new(false), |found, _| library = found).unwrap();

        // What happened since then.
        fs::rename(at("1 夏.jpg"), at("完了/夏の海.jpg")).unwrap();
        fs::write(at("完了/夏の海.txt"), "海").unwrap();
        write(&["2 صيف - copy.jpg", "2 صيف - copy.txt"]);
        // Another program gave it tags, so only the new file is known to have some.
        write(&["4 verano.txt", "4 verano - copy.jpg", "4 verano - copy.txt"]);
        fs::remove_file(at("3 лето.jpg")).unwrap();
        let went = |from: &str, to: &str, moved| Journey { from: at(from), to: at(to), moved };
        let news = [
            News::Went(vec![went("1 夏.jpg", "夏の海.jpg", false), went("夏の海.jpg", "完了/夏の海.jpg", true)]),
            News::Came(vec![
                (at("2 صيف.jpg"), at("2 صيف - copy.jpg")),
                (at("4 verano.jpg"), at("4 verano - copy.jpg")),
                (at("not listed.jpg"), at("not listed - copy.jpg")),
            ]),
            News::Gone(vec![at("3 лето.jpg")]),
        ];
        // The second time, nothing is news any more.
        for _ in 0..2 {
            news.iter().for_each(|news| news.apply(&mut library));
            let rows: Vec<_> = (0..library.len() as Id).map(|id| library.row(id).unwrap()).collect();
            let found: Vec<_> = rows.iter().map(|r| (PathBuf::from(&r.path), r.tagged)).collect();
            assert_eq!(
                found,
                [
                    (at("完了/夏の海.jpg"), true),
                    (at("2 صيف.jpg"), true),
                    (at("2 صيف - copy.jpg"), true),
                    (at("4 verano.jpg"), false),
                    (at("4 verano - copy.jpg"), true),
                ]
            );
        }
    }
}
