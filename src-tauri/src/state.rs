//! What the app knows while it runs. The interface asks for it and never keeps its own copy.

use crate::media::Media;
use anyhow::{anyhow, Result};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use tag_core::library::{self, mark, Filter, Id, Library};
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
}

/// The opened folder as it is being looked at.
#[derive(Default)]
pub struct View {
    /// Shared with running jobs. A change made meanwhile copies it first.
    pub library: Arc<Library>,
    pub filter: Filter,
    pub cursor: Option<Id>,
    /// Where a Shift+click selection starts.
    pub anchor: usize,
    /// The file the workspace was left at, until the scan finds it.
    wanted: Option<PathBuf>,
    pub scanning: bool,
    /// Files renamed or moved during the scan, which later results of the scan do not know about.
    relocated: Vec<Journey>,
    unreadable: Vec<String>,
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
        }
    }

    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap()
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
            let filter = Filter { only: None, ..std::mem::take(&mut view.filter) };
            *view = View {
                filter,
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
        for Journey { from, to, .. } in &view.relocated {
            if let Some(id) = found.find(from) {
                found.relocate(&[(id, to.clone())]);
                found.refresh_tagged(to);
            }
        }
        let _ = self.store().mark(&mut found);
        found.adopt(&view.library);
        let cursor = view.cursor.and_then(|id| view.library.path(id)).and_then(|p| found.find(&p));
        found.set_filter(&view.filter);
        view.cursor = cursor;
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
            view.relocated.extend(journeys);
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
        let job = Job {
            app: self,
            label,
            cancel,
            started: Instant::now(),
            last: AtomicU64::new(0),
            shown: AtomicBool::new(false),
            at: AtomicUsize::new(0),
        };
        let result = task(&job);
        if job.shown.load(Relaxed) {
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
    label: &'a str,
    pub cancel: Arc<AtomicBool>,
    started: Instant,
    last: AtomicU64,
    shown: AtomicBool,
    at: AtomicUsize,
}

impl Job<'_> {
    /// Reports progress at most ten times a second, and not at all for quick tasks.
    pub fn progress(&self, done: usize, total: usize) {
        let done = self.at.fetch_max(done, Relaxed).max(done);
        let now = self.started.elapsed().as_millis() as u64;
        let last = self.last.load(Relaxed);
        if self.started.elapsed() < Duration::from_millis(250) || now < last + 100 {
            return;
        }
        if self.last.compare_exchange(last, now, Relaxed, Relaxed).is_ok() {
            self.shown.store(true, Relaxed);
            let _ = self.app.handle.emit("job", Some(JobInfo { label: self.label, done, total }));
        }
    }
}
