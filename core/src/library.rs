//! An in-memory index of one folder, built to stay small and quick with millions of files.
//!
//! All names live in one byte buffer and an entry takes 24 bytes, so a million files need roughly
//! 50 MB. Sizes and dates are read only for the file being looked at.

use crate::formats::{self, Format, Kind, Nature, Viewer};
use crate::tagfile::{name_from_bytes, split_name, stem_key};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{mpsc, Mutex};
use std::{fs, io, thread};

/// Position of a file in the full, sorted folder.
pub type Id = u32;

/// What the list knows about a file beyond its name.
pub mod mark {
    pub const TAGGED: u8 = 1;
    /// Sent to the destination folder.
    pub const MOVED: u8 = 2;
    pub const BOOKMARKED: u8 = 4;
    /// Looked at, now or earlier. Like the marks above except for tags, this comes from the store.
    pub const SEEN: u8 = 8;
    pub const SELECTED: u8 = 16;
    /// Made here since the folder was opened.
    pub const NEW: u8 = 32;
}
use mark::*;

// Only used while scanning.
const TAG_FILE: u8 = 64;
const EMPTY: u8 = 128;

#[derive(Clone)]
struct Entry {
    stem: u64,
    name_at: u32,
    dir: u32,
    name_len: u16,
    kind: Kind,
    flags: u8,
}

#[derive(Default, Clone)]
pub struct Library {
    root: PathBuf,
    subfolders: bool,
    /// Everything has been read.
    complete: bool,
    dirs: Vec<PathBuf>,
    dir_ids: HashMap<PathBuf, u32>,
    names: Vec<u8>,
    entries: Vec<Entry>,
    /// Ids ordered by folder and stem, to find files that share a tag file.
    by_stem: Vec<Id>,
    filter: Filter,
    /// Ids that pass the filter, or all of them.
    view: Option<Vec<Id>>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Filter {
    pub text: String,
    /// Files of any of these kinds, or of every kind if there are none.
    pub kinds: Vec<Kind>,
    pub tagged: Option<bool>,
    pub bookmarked: bool,
    /// Only files with one of these ids, for filters that need more than the index knows.
    #[serde(skip)]
    pub only: Option<HashSet<Id>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    pub id: Id,
    pub name: String,
    /// Where it is, seen from the opened folder. Empty for files directly in it.
    pub folder: String,
    pub path: String,
    pub kind: Kind,
    pub viewer: Viewer,
    pub nature: Nature,
    pub tagged: bool,
    pub moved: bool,
    pub bookmarked: bool,
    pub seen: bool,
    pub selected: bool,
    /// Made here and not looked at yet.
    pub new: bool,
}

#[derive(Debug, Default, Serialize, PartialEq)]
pub struct ScanReport {
    pub cancelled: bool,
    /// Folders that could not be read, with the reason.
    pub unreadable: Vec<String>,
}

impl Library {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn count(&self, mark: u8) -> usize {
        self.entries.par_iter().filter(|e| e.flags & mark != 0).count()
    }

    pub fn has(&self, id: Id, mark: u8) -> bool {
        self.entries.get(id as usize).is_some_and(|e| e.flags & mark != 0)
    }

    pub fn set(&mut self, id: Id, mark: u8, on: bool) {
        if let Some(e) = self.entries.get_mut(id as usize) {
            e.flags = if on { e.flags | mark } else { e.flags & !mark };
        }
    }

    /// Takes marks off all files.
    pub fn clear(&mut self, marks: u8) {
        self.entries.par_iter_mut().for_each(|e| e.flags &= !marks);
    }

    /// The opened folder, and those that listed files were moved to.
    pub fn folders(&self) -> Vec<PathBuf> {
        let elsewhere = self.dirs.iter().filter(|d| !d.starts_with(&self.root));
        std::iter::once(&self.root).chain(elsewhere).cloned().collect()
    }

    /// The opened folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Whether the files of this folder belong in the list. Of others, only what was moved or saved there does.
    pub fn covers(&self, folder: &Path) -> bool {
        folder == self.root || self.subfolders && folder.starts_with(&self.root)
    }

    pub fn has_read(&self, folder: &Path) -> bool {
        self.complete && self.covers(folder)
    }

    /// Those of the files whose format fits.
    pub fn of_format(&self, ids: &[Id], fits: impl Fn(Format) -> bool + Sync) -> Vec<Id> {
        let of = |id: &Id| self.entries.get(*id as usize).map(|e| formats::of(split_name(self.name(e)).1));
        ids.par_iter().copied().filter(|id| of(id).is_some_and(&fits)).collect()
    }

    pub fn marked(&self, mark: u8) -> Vec<Id> {
        (0..self.entries.len() as Id).into_par_iter().filter(|id| self.entries[*id as usize].flags & mark != 0).collect()
    }

    /// Selects exactly the files at these positions of the view.
    pub fn select(&mut self, positions: std::ops::Range<usize>) {
        self.entries.par_iter_mut().for_each(|e| e.flags &= !SELECTED);
        match &self.view {
            Some(ids) => ids[positions].iter().for_each(|id| self.entries[*id as usize].flags |= SELECTED),
            None => self.entries[positions].par_iter_mut().for_each(|e| e.flags |= SELECTED),
        }
    }

    /// Takes over the selection, what is new and the filter from an earlier, less complete version of this list.
    pub fn adopt(&mut self, earlier: &Library) {
        let now = |id: &Id| earlier.path(*id).and_then(|p| self.find(&p));
        let only = earlier.filter.only.as_ref().map(|ids| ids.iter().filter_map(now).collect());
        let marked: Vec<_> = earlier.marked(SELECTED | NEW).into_iter().filter_map(|id| Some((id, now(&id)?))).collect();
        for (id, here) in marked {
            self.entries[here as usize].flags |= earlier.entries[id as usize].flags & (SELECTED | NEW);
        }
        self.set_filter(Filter { only, ..earlier.filter.clone() });
    }

    pub fn view_len(&self) -> usize {
        self.view.as_ref().map_or(self.entries.len(), Vec::len)
    }

    pub fn view_id(&self, position: usize) -> Option<Id> {
        match &self.view {
            Some(ids) => ids.get(position).copied(),
            None => (position < self.entries.len()).then_some(position as Id),
        }
    }

    pub fn view_position(&self, id: Id) -> Option<usize> {
        match &self.view {
            Some(ids) => ids.binary_search(&id).ok(),
            None => ((id as usize) < self.entries.len()).then_some(id as usize),
        }
    }

    pub fn rows(&self, start: usize, count: usize) -> Vec<Row> {
        (start..self.view_len().min(start.saturating_add(count))).filter_map(|p| self.row(self.view_id(p)?)).collect()
    }

    pub fn row(&self, id: Id) -> Option<Row> {
        let e = self.entries.get(id as usize)?;
        let name = self.name(e);
        let Format { kind, viewer, nature } = formats::of(split_name(name).1);
        let dir = &self.dirs[e.dir as usize];
        let is = |mark| e.flags & mark != 0;
        Some(Row {
            id,
            name: String::from_utf8_lossy(name).into_owned(),
            folder: dir.strip_prefix(&self.root).unwrap_or(dir).to_string_lossy().into_owned(),
            path: dir.join(name_from_bytes(name)).to_string_lossy().into_owned(),
            kind,
            viewer,
            nature,
            tagged: is(TAGGED),
            moved: is(MOVED),
            bookmarked: is(BOOKMARKED),
            seen: is(SEEN),
            selected: is(SELECTED),
            new: is(NEW) && !is(SEEN),
        })
    }

    /// The folder of a file as one would name it: from the opened one on, or all of it if the file was moved elsewhere.
    pub fn whereabouts(&self, id: Id) -> Option<String> {
        let dir = &self.dirs[self.entries.get(id as usize)?.dir as usize];
        Some(from_opened(&self.root, dir).to_string_lossy().into_owned())
    }

    pub fn path(&self, id: Id) -> Option<PathBuf> {
        let e = self.entries.get(id as usize)?;
        Some(self.dirs[e.dir as usize].join(name_from_bytes(self.name(e))))
    }

    pub fn find(&self, path: &Path) -> Option<Id> {
        let name = path.file_name()?.as_encoded_bytes();
        self.sharing(path).into_iter().find(|id| self.name(&self.entries[*id as usize]) == name)
    }

    /// Every listed file that would use the same tag file as `path`, including `path` itself.
    pub fn sharing(&self, path: &Path) -> Vec<Id> {
        let (Some(name), Some(parent)) = (path.file_name(), path.parent()) else { return vec![] };
        match self.dir_ids.get(parent) {
            Some(dir) => self.with_stem(*dir, stem_key(name.as_encoded_bytes())),
            None => vec![],
        }
    }

    /// Like `sharing`, for a file that is already known.
    pub fn siblings(&self, id: Id) -> Vec<Id> {
        self.entries.get(id as usize).map_or(vec![], |e| self.with_stem(e.dir, e.stem))
    }

    /// Updates the tagged mark of every file that uses this tag file, from what is on disk.
    pub fn refresh_tagged(&mut self, file: &Path) {
        let tagged = has_tags(file);
        for id in self.sharing(file) {
            self.set(id, TAGGED, tagged);
        }
    }

    fn with_stem(&self, dir: u32, stem: u64) -> Vec<Id> {
        let key = (dir, stem);
        let from = self.by_stem.partition_point(|id| self.stem_of(*id) < key);
        let mut ids: Vec<Id> = self.by_stem[from..].iter().take_while(|id| self.stem_of(**id) == key).copied().collect();
        ids.sort_unstable();
        ids
    }

    /// The one that is set, without the files it was narrowed down to.
    pub fn filter(&self) -> Filter {
        Filter { only: None, ..self.filter.clone() }
    }

    pub fn set_filter(&mut self, filter: Filter) {
        let is_needed = filter != Filter::default();
        self.filter = filter;
        self.view = is_needed.then(|| self.fitting((0..self.entries.len() as Id).into_par_iter()));
    }

    fn fitting(&self, ids: impl ParallelIterator<Item = Id>) -> Vec<Id> {
        let filter = &self.filter;
        let text = crate::text::folded(&filter.text);
        let fits = |id: &Id| {
            let e = &self.entries[*id as usize];
            (filter.kinds.is_empty() || filter.kinds.contains(&e.kind))
                && filter.tagged.is_none_or(|t| t == (e.flags & TAGGED != 0))
                && (!filter.bookmarked || e.flags & BOOKMARKED != 0)
                && filter.only.as_ref().is_none_or(|ids| ids.contains(id))
                && (text.is_empty() || contains(self.name(e), &text))
        };
        ids.filter(fits).collect()
    }

    /// Records files that now have another path. They keep their place in the list.
    pub fn relocate(&mut self, changes: &[(Id, PathBuf)]) {
        for (id, path) in changes {
            if (*id as usize) < self.entries.len() {
                let entry = self.entry(path);
                let e = &mut self.entries[*id as usize];
                *e = Entry { flags: e.flags, ..entry };
            }
        }
        if !changes.is_empty() {
            self.index_stems();
        }
    }

    /// Lists new files, each right after the one it was made from.
    pub fn insert(&mut self, new: &[(Id, PathBuf)]) -> Shift {
        let mut new: Vec<_> = new.iter().filter(|(after, _)| (*after as usize) < self.entries.len()).collect();
        new.sort_by_key(|(after, _)| *after);
        let old = std::mem::take(&mut self.entries);
        self.entries.reserve_exact(old.len() + new.len());
        let mut copied = 0;
        for (after, path) in &new {
            let next = *after as usize + 1;
            self.entries.extend_from_slice(&old[copied..next]);
            copied = next;
            let flags = NEW | if has_tags(path) { TAGGED } else { 0 };
            let entry = Entry { flags, ..self.entry(path) };
            self.entries.push(entry);
        }
        self.entries.extend_from_slice(&old[copied..]);

        let shift = Shift { places: new.iter().map(|(after, _)| *after).collect(), gone: false };
        self.shifted(&shift);
        let ids: Vec<Id> = shift.places.iter().zip(1..).map(|(after, nth)| after + nth).collect();
        self.index_more(&ids);
        // They have the tags of the originals, so a filter for a tag takes both.
        if let Some(only) = &mut self.filter.only {
            let has_tag = |after: Id| shift.now(after).is_some_and(|id| only.contains(&id));
            let also: Vec<Id> = shift.places.iter().zip(&ids).filter(|(after, _)| has_tag(**after)).map(|(_, id)| *id).collect();
            only.extend(also);
        }
        if let Some(mut view) = self.view.take() {
            view.extend(self.fitting(ids.into_par_iter()));
            view.par_sort_unstable();
            self.view = Some(view);
        }
        shift
    }

    /// Takes files off the list.
    pub fn remove(&mut self, ids: &[Id]) -> Shift {
        let mut places: Vec<Id> = ids.iter().copied().filter(|id| (*id as usize) < self.entries.len()).collect();
        places.sort_unstable();
        places.dedup();
        let (mut at, mut next) = (0, 0);
        self.entries.retain(|_| {
            let gone = places.get(next) == Some(&at);
            (at, next) = (at + 1, next + usize::from(gone));
            !gone
        });
        let shift = Shift { places, gone: true };
        self.shifted(&shift);
        shift
    }

    /// What was in the view stays there, even if it would no longer pass the filter, such as a file that got tags.
    fn shifted(&mut self, shift: &Shift) {
        for ids in std::iter::once(&mut self.by_stem).chain(&mut self.view) {
            *ids = ids.par_iter().filter_map(|id| shift.now(*id)).collect();
        }
        if let Some(only) = &mut self.filter.only {
            *only = only.iter().filter_map(|id| shift.now(*id)).collect();
        }
    }

    fn entry(&mut self, path: &Path) -> Entry {
        let dir = self.dir_id(path.parent().unwrap_or(Path::new("")));
        let name = path.file_name().unwrap_or_default().as_encoded_bytes();
        let name_at = self.names.len() as u32;
        self.names.extend_from_slice(name);
        let kind = formats::of(split_name(name).1).kind;
        Entry { stem: stem_key(name), name_at, dir, name_len: name.len() as u16, kind, flags: 0 }
    }

    fn dir_id(&mut self, dir: &Path) -> u32 {
        if let Some(id) = self.dir_ids.get(dir) {
            return *id;
        }
        let id = self.dirs.len() as u32;
        self.dirs.push(dir.to_owned());
        self.dir_ids.insert(dir.to_owned(), id);
        id
    }

    fn name(&self, e: &Entry) -> &[u8] {
        &self.names[e.name_at as usize..][..e.name_len as usize]
    }

    fn index_stems(&mut self) {
        let mut ids: Vec<Id> = (0..self.entries.len() as Id).collect();
        ids.par_sort_unstable_by_key(|id| self.stem_of(*id));
        self.by_stem = ids;
    }

    /// Sorting everything again would take far longer.
    fn index_more(&mut self, ids: &[Id]) {
        let mut ids = ids.to_vec();
        ids.par_sort_unstable_by_key(|id| self.stem_of(*id));
        let old = std::mem::take(&mut self.by_stem);
        let mut by_stem = Vec::with_capacity(self.entries.len());
        let mut copied = 0;
        for id in ids {
            let next = old.partition_point(|other| self.stem_of(*other) < self.stem_of(id));
            by_stem.extend_from_slice(&old[copied..next]);
            by_stem.push(id);
            copied = next;
        }
        by_stem.extend_from_slice(&old[copied..]);
        self.by_stem = by_stem;
    }

    /// What files share if they share a tag file.
    fn stem_of(&self, id: Id) -> (u32, u64) {
        let e = &self.entries[id as usize];
        (e.dir, e.stem)
    }

    /// Hides tag files, marks what they belong to, and sorts.
    fn finish(mut self) -> Self {
        let tag_files: HashMap<(u32, u64), bool> =
            self.entries.iter().filter(|e| e.flags & TAG_FILE != 0).map(|e| ((e.dir, e.stem), e.flags & EMPTY == 0)).collect();
        if !tag_files.is_empty() {
            let mut owned = HashSet::new();
            for e in self.entries.iter_mut().filter(|e| e.flags & TAG_FILE == 0) {
                if let Some(has_tags) = tag_files.get(&(e.dir, e.stem)) {
                    owned.insert((e.dir, e.stem));
                    e.flags |= if *has_tags { TAGGED } else { 0 };
                }
            }
            // A text file on its own is an ordinary file and stays in the list.
            self.entries.retain(|e| e.flags & TAG_FILE == 0 || !owned.contains(&(e.dir, e.stem)));
        }

        let mut order: Vec<u32> = (0..self.dirs.len() as u32).collect();
        order.par_sort_by(|a, b| {
            let bytes = |i: &u32| self.dirs[*i as usize].as_os_str().as_encoded_bytes();
            natural(bytes(a), bytes(b))
        });
        let mut rank = vec![0u32; order.len()];
        for (at, dir) in order.iter().enumerate() {
            rank[*dir as usize] = at as u32;
        }
        let mut entries = std::mem::take(&mut self.entries);
        entries.par_sort_unstable_by(|a, b| {
            rank[a.dir as usize].cmp(&rank[b.dir as usize]).then_with(|| natural(self.name(a), self.name(b)))
        });
        entries.shrink_to_fit();
        self.entries = entries;
        self.index_stems();
        self
    }
}

/// Where files are in the list after others came or went.
pub struct Shift {
    /// In order: the files that are gone, or those that new ones came after.
    places: Vec<Id>,
    gone: bool,
}

impl Shift {
    /// `None` if the file is gone.
    pub fn now(&self, id: Id) -> Option<Id> {
        let before = self.places.partition_point(|place| *place < id) as Id;
        match self.gone {
            true if self.places.get(before as usize) == Some(&id) => None,
            true => Some(id - before),
            false => Some(id + before),
        }
    }
}

fn has_tags(file: &Path) -> bool {
    fs::metadata(crate::tagfile::path_for(file)).is_ok_and(|m| m.len() > 0)
}

fn contains(name: &[u8], folded: &str) -> bool {
    if name.is_ascii() {
        let needle = folded.as_bytes();
        folded.is_ascii() && name.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
    } else {
        crate::text::folded(&String::from_utf8_lossy(name)).contains(folded)
    }
}

/// Orders `img2` before `img10`, ignoring ASCII case, with a stable result for equal-looking names.
pub fn natural(a: &[u8], b: &[u8]) -> Ordering {
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let order = if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let number = |s: &[u8], at: &mut usize| {
                let start = *at + s[*at..].iter().take_while(|c| **c == b'0').count();
                *at = start + s[start..].iter().take_while(|c| c.is_ascii_digit()).count();
                (start, *at)
            };
            let (x, y) = (number(a, &mut i), number(b, &mut j));
            (x.1 - x.0).cmp(&(y.1 - y.0)).then_with(|| a[x.0..x.1].cmp(&b[y.0..y.1]))
        } else {
            let order = a[i].to_ascii_lowercase().cmp(&b[j].to_ascii_lowercase());
            (i, j) = (i + 1, j + 1);
            order
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    (a.len() - i).cmp(&(b.len() - j)).then_with(|| a.cmp(b))
}

struct Chunk {
    dir: PathBuf,
    names: Vec<u8>,
    /// Name length and flags.
    files: Vec<(u16, u8)>,
}

enum Found {
    Files(Chunk),
    Unreadable(PathBuf, io::Error),
}

/// Reads a folder, handing over a growing sorted library as files turn up.
///
/// `publish` gets the first files within milliseconds, then again each time the number of files
/// has quadrupled, and finally the complete library. That keeps the total sorting work small.
pub fn scan(
    root: &Path,
    subfolders: bool,
    cancel: &AtomicBool,
    mut publish: impl FnMut(Library, bool),
) -> io::Result<ScanReport> {
    const FIRST: usize = 500;
    let root = std::path::absolute(root)?;
    fs::read_dir(&root)?;
    let mut library = Library { root: root.clone(), subfolders, ..Default::default() };

    let (send, found) = mpsc::sync_channel::<Found>(256);
    let queue = Mutex::new(vec![root]);
    let open = AtomicUsize::new(1);
    let workers = if subfolders { thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 16) } else { 1 };

    thread::scope(|scope| {
        for _ in 0..workers {
            let (send, queue, open) = (send.clone(), &queue, &open);
            scope.spawn(move || {
                while open.load(Relaxed) > 0 && !cancel.load(Relaxed) {
                    let Some(dir) = queue.lock().unwrap().pop() else {
                        thread::sleep(std::time::Duration::from_micros(200));
                        continue;
                    };
                    let mut below = vec![];
                    let sent = read_dir(&dir, subfolders, cancel, &mut below, &send);
                    open.fetch_add(below.len(), Relaxed);
                    queue.lock().unwrap().append(&mut below);
                    open.fetch_sub(1, Relaxed);
                    if sent.is_err() {
                        return;
                    }
                }
            });
        }
        drop(send);

        let mut report = ScanReport::default();
        let mut next = FIRST;
        for item in found {
            match item {
                Found::Unreadable(dir, e) => report.unreadable.push(format!("{}: {e}", dir.display())),
                Found::Files(chunk) => {
                    let dir = library.dir_id(&chunk.dir);
                    let mut at = library.names.len();
                    library.names.extend_from_slice(&chunk.names);
                    if library.names.len() > u32::MAX as usize {
                        return Err(io::Error::other("this folder holds more files than can be listed"));
                    }
                    for (len, flags) in chunk.files {
                        let name = &library.names[at..][..len as usize];
                        let kind = formats::of(split_name(name).1).kind;
                        library.entries.push(Entry { stem: stem_key(name), name_at: at as u32, dir, name_len: len, kind, flags });
                        at += len as usize;
                    }
                }
            }
            if library.entries.len() >= next {
                next = library.entries.len() * 4;
                publish(library.clone().finish(), false);
            }
        }
        report.cancelled = cancel.load(Relaxed);
        if !report.cancelled {
            library.complete = true;
            publish(library.finish(), true);
        }
        Ok(report)
    })
}

fn read_dir(
    dir: &Path,
    subfolders: bool,
    cancel: &AtomicBool,
    below: &mut Vec<PathBuf>,
    send: &mpsc::SyncSender<Found>,
) -> Result<(), mpsc::SendError<Found>> {
    let items = match fs::read_dir(dir) {
        Ok(items) => items,
        Err(e) => return send.send(Found::Unreadable(dir.to_owned(), e)),
    };
    let empty = || Chunk { dir: dir.to_owned(), names: vec![], files: vec![] };
    let (mut chunk, mut size) = (empty(), 500);
    for item in items {
        if cancel.load(Relaxed) {
            return Ok(());
        }
        // One bad entry must not hide the rest of the folder.
        let Ok(item) = item else { continue };
        let name: OsString = item.file_name();
        let bytes = name.as_encoded_bytes();
        let Ok(kind) = item.file_type() else { continue };
        if crate::safefs::is_hidden(&item, bytes) {
            continue;
        }
        if kind.is_dir() {
            if subfolders {
                below.push(item.path());
            }
            continue;
        }
        let mut flags = 0;
        if split_name(bytes).1.eq_ignore_ascii_case(b"txt") {
            flags = TAG_FILE | if item.metadata().is_ok_and(|m| m.len() == 0) { EMPTY } else { 0 };
        }
        chunk.names.extend_from_slice(bytes);
        chunk.files.push((bytes.len() as u16, flags));
        if chunk.files.len() == size {
            send.send(Found::Files(std::mem::replace(&mut chunk, empty())))?;
            size = 8192;
        }
    }
    if chunk.files.is_empty() {
        Ok(())
    } else {
        send.send(Found::Files(chunk))
    }
}

/// How many files in a folder use each stem, to spot name clashes before moving files there.
pub fn stems_in(dir: &Path) -> io::Result<HashMap<u64, u32>> {
    let mut stems = HashMap::new();
    for item in fs::read_dir(dir)? {
        *stems.entry(stem_key(item?.file_name().as_encoded_bytes())).or_insert(0) += 1;
    }
    Ok(stems)
}

fn from_opened<'a>(root: &Path, dir: &'a Path) -> &'a Path {
    match root.parent() {
        Some(above) if dir.starts_with(root) => dir.strip_prefix(above).unwrap_or(dir),
        _ => dir,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_of_a_file_begins_with_the_opened_one() {
        let shown = |root: &str, dir: &str| from_opened(Path::new(root), Path::new(dir)).to_str().unwrap().to_owned();
        assert_eq!(shown("/home/me/旅行", "/home/me/旅行"), "旅行");
        assert_eq!(shown("/home/me/旅行", "/home/me/旅行/京都 秋"), "旅行/京都 秋");
        assert_eq!(shown("/صور", "/صور/العيد"), "صور/العيد");
        // There is nothing above the root.
        assert_eq!(shown("/", "/"), "/");
        assert_eq!(shown("/", "/japan"), "/japan");
        // Moved elsewhere, also when that begins with the same letters.
        assert_eq!(shown("/home/me/Family", "/mnt/done"), "/mnt/done");
        assert_eq!(shown("/home/me/Family", "/home/me/Family done"), "/home/me/Family done");
        #[cfg(windows)]
        {
            assert_eq!(shown(r"D:\Pictures\Family", r"D:\Pictures\Family\Japan\Day 1"), r"Family\Japan\Day 1");
            assert_eq!(shown(r"D:\", r"D:\"), r"D:\");
            assert_eq!(shown(r"D:\", r"D:\Japan"), r"D:\Japan");
            assert_eq!(shown(r"\\server\photos", r"\\server\photos\2024"), r"\\server\photos\2024");
            assert_eq!(shown(r"\\server\photos\Family", r"\\server\photos\Family\2024"), r"Family\2024");
            assert_eq!(shown(r"D:\Pictures\Family", r"E:\done"), r"E:\done");
        }
    }

    fn folder(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for f in files {
            let path = dir.path().join(f);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, if f.ends_with("empty.txt") { "" } else { "a" }).unwrap();
        }
        dir
    }

    fn open(dir: &Path, subfolders: bool) -> Library {
        let mut result = None;
        let report = scan(dir, subfolders, &AtomicBool::new(false), |l, done| {
            if done {
                result = Some(l)
            }
        });
        assert_eq!(report.unwrap(), ScanReport::default());
        result.unwrap()
    }

    fn names(l: &Library) -> Vec<String> {
        l.rows(0, 100).into_iter().map(|r| r.name).collect()
    }

    #[test]
    fn sorts_naturally_and_hides_tag_files() {
        let dir = folder(&["img10.jpg", "img2.JPG", "IMG1.png", "img2.txt", "alone.txt", ".hidden", "empty.jpg", "empty.txt"]);
        let l = open(dir.path(), false);
        assert_eq!(names(&l), ["alone.txt", "empty.jpg", "IMG1.png", "img2.JPG", "img10.jpg"]);
        assert_eq!(l.rows(0, 9).iter().filter(|r| r.tagged).map(|r| r.name.as_str()).collect::<Vec<_>>(), ["img2.JPG"]);
        assert_eq!(l.count(TAGGED), 1);
    }

    #[test]
    fn opens_folders_the_old_app_could_not() {
        let dir = folder(&["Art [2024]/a.jpg", "Art [2024]/{b}.jpg"]);
        assert_eq!(open(&dir.path().join("Art [2024]"), false).len(), 2);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/nonexistent", dir.path().join("broken.jpg")).unwrap();
            assert_eq!(names(&open(dir.path(), false)), ["broken.jpg"]);
        }
    }

    #[test]
    fn subfolders_are_optional() {
        let dir = folder(&["a.jpg", "z/b.jpg", "z/deep/c.jpg", "b/d.jpg"]);
        assert_eq!(names(&open(dir.path(), false)), ["a.jpg"]);
        assert_eq!(names(&open(dir.path(), true)), ["a.jpg", "d.jpg", "b.jpg", "c.jpg"]);
    }

    #[test]
    fn finds_files_that_share_a_tag_file() {
        let dir = folder(&["cat.jpg", "cat.mp4", "cat.txt", "cat (1).jpg", "sub/cat.jpg"]);
        let l = open(dir.path(), true);
        let ids = l.sharing(&dir.path().join("cat.jpg"));
        assert_eq!(ids.iter().map(|i| l.row(*i).unwrap().name).collect::<Vec<_>>(), ["cat.jpg", "cat.mp4"]);
        assert_eq!(l.path(l.find(&dir.path().join("sub/cat.jpg")).unwrap()).unwrap(), dir.path().join("sub/cat.jpg"));
        assert_eq!(l.find(&dir.path().join("cat.png")), None);
    }

    #[test]
    fn filters_and_keeps_places_after_a_move() {
        let dir = folder(&["a.jpg", "b.mp4", "c.jpg", "c.txt"]);
        let mut l = open(dir.path(), false);
        l.set_filter(Filter { kinds: vec![Kind::Image], tagged: Some(false), ..Default::default() });
        assert_eq!(names(&l), ["a.jpg"]);
        l.set_filter(Filter { text: "C".into(), ..Default::default() });
        assert_eq!(names(&l), ["c.jpg"]);
        assert_eq!((l.view_id(0), l.view_position(2), l.view_position(0)), (Some(2), Some(0), None));
        l.set_filter(Filter::default());
        l.relocate(&[(0, dir.path().join("done/zebra.jpg"))]);
        assert_eq!(names(&l), ["zebra.jpg", "b.mp4", "c.jpg"]);
        assert_eq!(l.path(0).unwrap(), dir.path().join("done/zebra.jpg"));
        assert_eq!(l.find(&dir.path().join("done/zebra.jpg")), Some(0));
        assert_eq!((l.row(0).unwrap().folder, l.row(1).unwrap().folder), ("done".into(), "".into()));
    }

    #[test]
    fn selects_what_the_view_shows_and_keeps_it_when_more_files_turn_up() {
        let dir = folder(&["b1.jpg", "b2.jpg", "b3.jpg", "c.mp4"]);
        let mut l = open(dir.path(), false);
        l.set_filter(Filter { text: "b".into(), ..Default::default() });
        l.select(1..3);
        assert_eq!(l.marked(SELECTED), [1, 2]);
        l.set_filter(Filter::default());
        l.select(3..4);
        assert_eq!(l.marked(SELECTED), [3]);

        fs::write(dir.path().join("a.jpg"), "").unwrap();
        l.set_filter(Filter { text: "b".into(), only: Some([1, 2, 3].into()), ..Default::default() });
        let mut fuller = open(dir.path(), false);
        fuller.adopt(&l);
        assert_eq!(fuller.marked(SELECTED), [4]);
        assert_eq!(names(&fuller), ["b2.jpg", "b3.jpg"]);
    }
}
