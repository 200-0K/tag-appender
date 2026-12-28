//! An in-memory index of one folder, built to stay small and quick with millions of files.
//!
//! All names live in one byte buffer and an entry takes 48 bytes, so a million files need roughly
//! 75 MB. Sizes and dates are read once files are sorted by them, except on Windows, which tells
//! them along with the names.

use crate::formats::{self, Format, Kind, Nature, Viewer};
use crate::order::{By, Details, Order};
use crate::pool;
use crate::tagfile::{name_from_bytes, split_name, stem_key};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};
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

/// In place of `details_at`, when they were not read yet.
const UNREAD: u32 = u32::MAX;

#[derive(Clone)]
struct Entry {
    stem: u64,
    name_at: u32,
    dir: u32,
    /// Apart from the entries, because these are gone through all the time.
    details_at: u32,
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
    details: Vec<Details>,
    entries: Vec<Entry>,
    order: Order,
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

    /// Whether the filter lets this file through.
    pub fn shows(&self, id: Id) -> bool {
        self.view_position(id).is_some()
    }

    /// The file this many steps further in the view, or the last one there is on the way.
    pub fn step(&self, from: Id, by: isize) -> Option<Id> {
        let place = self.view.as_ref().map_or(from as usize, |ids| ids.partition_point(|id| *id < from));
        // If the filter hides the file, the one in its place already is the next one.
        let is_next = by > 0 && self.view_id(place) != Some(from);
        let to = place.saturating_add_signed(by - isize::from(is_next));
        self.view_id(to.min(self.view_len().saturating_sub(1)))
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

    /// Every listed file that would use the same tag file as `path`, including `path` itself. They go by name, however
    /// the list is sorted.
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
        let name = |id: &Id| self.name(&self.entries[*id as usize]);
        ids.sort_by(|a, b| natural(name(a), name(b)));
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

    pub fn order(&self) -> Order {
        self.order
    }

    /// Reads what this order needs and is not known yet. What cannot be read stays unknown.
    pub fn read_details(&self, order: Order, cancel: &AtomicBool, progress: impl Fn(usize, usize) + Sync) -> Vec<(Id, Details)> {
        if order.by == By::Name {
            return vec![];
        }
        let missing: Vec<Id> =
            (0..self.entries.len() as Id).into_par_iter().filter(|id| self.entries[*id as usize].details_at == UNREAD).collect();
        let done = AtomicUsize::new(0);
        let read = |id: &Id| {
            if cancel.load(Relaxed) {
                return None;
            }
            let about = fs::metadata(self.path(*id)?).ok();
            progress(done.fetch_add(1, Relaxed) + 1, missing.len());
            Some((*id, Details::of(&about?)))
        };
        pool::apart(|| missing.par_iter().filter_map(read).collect())
    }

    pub fn learn(&mut self, details: &[(Id, Details)]) {
        for (id, about) in details {
            self.entries[*id as usize].details_at = self.details.len() as u32;
            self.details.push(*about);
        }
    }

    /// Which file comes first in this order, which second, and so on. Those that are equal go by folder and name.
    pub fn sorted(&self, order: Order) -> Vec<Id> {
        pool::apart(|| self.sort_apart(order))
    }

    fn sort_apart(&self, order: Order) -> Vec<Id> {
        struct Place {
            key: u64,
            folder: u32,
            id: Id,
            name_at: u32,
            name_len: u16,
        }
        let backwards = order.by == By::Name && order.reversed;
        let turned = |order: Ordering| if backwards { order.reverse() } else { order };

        // Files that were moved elsewhere come after those that are still here.
        let elsewhere = |dir: &PathBuf| !dir.starts_with(&self.root);
        let mut folders: Vec<_> =
            self.dirs.iter().enumerate().map(|(at, dir)| (elsewhere(dir), dir.as_os_str().as_encoded_bytes(), at)).collect();
        folders.par_sort_by(|a, b| a.0.cmp(&b.0).then_with(|| turned(natural(a.1, b.1))));
        let mut rank = vec![0; folders.len()];
        folders.iter().zip(0..).for_each(|((.., at), nth)| rank[*at] = nth);

        let unknown = Details::default();
        let place = |(e, id): (&Entry, Id)| {
            let Entry { name_at, name_len, dir, details_at, .. } = e;
            let key = order.key(self.details.get(*details_at as usize).unwrap_or(&unknown));
            Place { key, folder: rank[*dir as usize], id, name_at: *name_at, name_len: *name_len }
        };
        let mut places: Vec<Place> = self.entries.par_iter().zip(0..self.entries.len() as Id).map(place).collect();
        let name = |p: &Place| &self.names[p.name_at as usize..][..p.name_len as usize];
        places.par_sort_unstable_by(|a, b| {
            let (one, other) = ((a.key, a.folder), (b.key, b.folder));
            one.cmp(&other).then_with(|| turned(natural(name(a), name(b))))
        });
        places.into_iter().map(|p| p.id).collect()
    }

    /// Puts the files where `sorted` says. What was in the view stays there.
    pub fn arrange(&mut self, order: Order, sorted: &[Id]) -> Shift {
        self.put(order, sorted);
        let mut places = vec![0; sorted.len()];
        sorted.iter().zip(0..).for_each(|(id, place)| places[*id as usize] = place);
        let shift = Shift::Sorted(places);
        self.shifted(&shift);
        if let Some(view) = &mut self.view {
            view.par_sort_unstable();
        }
        shift
    }

    fn put(&mut self, order: Order, sorted: &[Id]) {
        self.order = order;
        self.entries = sorted.par_iter().map(|id| self.entries[*id as usize].clone()).collect();
    }

    fn prepare(&mut self, order: Order, cancel: &AtomicBool) {
        self.learn(&self.read_details(order, cancel, |_, _| ()));
    }

    /// Does all of it at once.
    pub fn sort(&mut self, order: Order, cancel: &AtomicBool) -> Shift {
        self.prepare(order, cancel);
        self.arrange(order, &self.sorted(order))
    }

    /// Records files that now have another path. They keep their place in the list.
    pub fn relocate(&mut self, changes: &[(Id, PathBuf)]) {
        for (id, path) in changes {
            if (*id as usize) < self.entries.len() {
                let entry = self.entry(path);
                let e = &mut self.entries[*id as usize];
                *e = Entry { flags: e.flags, details_at: e.details_at, ..entry };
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

        let places: Vec<Id> = new.iter().map(|(after, _)| *after).collect();
        let ids: Vec<Id> = places.iter().zip(1..).map(|(after, nth)| after + nth).collect();
        let shift = Shift::Came(places);
        self.shifted(&shift);
        self.index_more(&ids);
        // They have the tags of the originals, so a filter for a tag takes both.
        if let Some(only) = &mut self.filter.only {
            let has_tag = |after: Id| shift.now(after).is_some_and(|id| only.contains(&id));
            let also: Vec<Id> = new.iter().zip(&ids).filter(|((after, _), _)| has_tag(*after)).map(|(_, id)| *id).collect();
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
        let shift = Shift::Gone(places);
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
        Entry { stem: stem_key(name), name_at, dir, name_len: name.len() as u16, kind, flags: 0, details_at: UNREAD }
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
        // With what they are sorted by beside them, because looking that up each time takes several times as long.
        let ids = 0..self.entries.len() as Id;
        let mut keyed: Vec<_> = self.entries.par_iter().zip(ids).map(|(e, id)| (e.dir, id, e.stem)).collect();
        keyed.par_sort_unstable_by_key(|(dir, _, stem)| (*dir, *stem));
        self.by_stem = keyed.par_iter().map(|(_, id, _)| *id).collect();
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
    fn finish(mut self, order: Order) -> Self {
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

        self.put(order, &self.sorted(order));
        self.index_stems();
        self
    }
}

/// Where files are in the list after it changed.
pub enum Shift {
    /// The files that are gone, in order.
    Gone(Vec<Id>),
    /// The files that new ones came after, in order.
    Came(Vec<Id>),
    /// Where each file is now.
    Sorted(Vec<Id>),
}

impl Shift {
    /// `None` if the file is gone.
    pub fn now(&self, id: Id) -> Option<Id> {
        let before = |places: &[Id]| places.partition_point(|place| *place < id) as Id;
        match self {
            Shift::Gone(places) if places.get(before(places) as usize) == Some(&id) => None,
            Shift::Gone(places) => Some(id - before(places)),
            Shift::Came(places) => Some(id + before(places)),
            Shift::Sorted(places) => places.get(id as usize).copied(),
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
fn natural(a: &[u8], b: &[u8]) -> Ordering {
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
    /// Name length, flags, and where the details are, if they are known already.
    files: Vec<(u16, u8, u32)>,
    details: Vec<Details>,
}

enum Found {
    Files(Chunk),
    Unreadable(PathBuf, io::Error),
}

/// Reads a folder, handing over a growing sorted library as files turn up.
///
/// `publish` gets the first files within milliseconds, then again each time the number of files
/// has quadrupled, and finally the complete library. That keeps the total sorting work small.
/// In any order but the usual one, nothing is published in the first second, unless that is everything.
/// `order` is asked each time, because it can change meanwhile.
pub fn scan(
    root: &Path,
    subfolders: bool,
    order: impl Fn() -> Order,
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
        let (mut next, started) = (FIRST, Instant::now());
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
                    let known = library.details.len() as u32;
                    library.details.extend(chunk.details);
                    for (len, flags, details_at) in chunk.files {
                        let name = &library.names[at..][..len as usize];
                        let kind = formats::of(split_name(name).1).kind;
                        let stem = stem_key(name);
                        let details_at = if details_at == UNREAD { UNREAD } else { known + details_at };
                        let name_at = at as u32;
                        library.entries.push(Entry { stem, name_at, dir, details_at, name_len: len, kind, flags });
                        at += len as usize;
                    }
                }
            }
            if library.entries.len() >= next {
                let order = order();
                // Many systems tell files by name. In any other order, the first one is only known at the end, and most
                // folders are read before anyone could have used a list that is about to change.
                if order != Order::default() && started.elapsed() < Duration::from_secs(1) {
                    continue;
                }
                next = library.entries.len() * 4;
                library.prepare(order, cancel);
                publish(library.clone().finish(order), false);
            }
        }
        report.cancelled = cancel.load(Relaxed);
        if !report.cancelled {
            library.complete = true;
            let order = order();
            library.prepare(order, cancel);
            publish(library.finish(order), true);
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
    let empty = || Chunk { dir: dir.to_owned(), names: vec![], files: vec![], details: vec![] };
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
        let is_text = split_name(bytes).1.eq_ignore_ascii_case(b"txt");
        let about = if is_text || cfg!(windows) { item.metadata().ok() } else { None };
        let is_empty = about.as_ref().is_some_and(|a| a.len() == 0);
        let flags = if is_text { TAG_FILE | if is_empty { EMPTY } else { 0 } } else { 0 };
        // This is about the link, not about the file it leads to.
        let details = about.filter(|_| !kind.is_symlink()).map(|a| Details::of(&a));
        let details_at = if details.is_some() { chunk.details.len() as u32 } else { UNREAD };
        chunk.details.extend(details);
        chunk.names.extend_from_slice(bytes);
        chunk.files.push((bytes.len() as u16, flags, details_at));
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
        let report = scan(dir, subfolders, Order::default, &AtomicBool::new(false), |l, done| {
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

    static CANCEL: AtomicBool = AtomicBool::new(false);

    fn by(by: By, reversed: bool) -> Order {
        Order { by, reversed }
    }

    /// Days since 1970, and the size.
    fn dated(dir: &Path, name: &str, days: i64, size: usize) {
        fs::write(dir.join(name), vec![b'a'; size]).unwrap();
        let time = crate::order::at(days * 86400);
        fs::File::options().write(true).open(dir.join(name)).unwrap().set_modified(time).unwrap();
    }

    #[test]
    fn sorts_by_date_and_size_in_both_directions() {
        let dir = folder(&[]);
        let files =
            [("b2.jpg", 20_000, 5), ("b10.jpg", 20_000, 5), ("海.JPG", -5000, 0), ("0.jpg", 0, 7), ("ä.mp4", 30_000, 5000)];
        files.iter().for_each(|(name, days, size)| dated(dir.path(), name, *days, *size));
        let mut l = open(dir.path(), false);
        let mut sorted = |order| {
            l.sort(order, &CANCEL);
            assert_eq!(l.order(), order);
            // Looking up files does not depend on the order.
            (0..5).for_each(|id| assert_eq!(l.find(&l.path(id).unwrap()), Some(id)));
            names(&l)
        };
        let alphabet = ["0.jpg", "b2.jpg", "b10.jpg", "ä.mp4", "海.JPG"];
        // Those that are equal always go from A to Z.
        assert_eq!(sorted(by(By::Modified, false)), ["ä.mp4", "b2.jpg", "b10.jpg", "0.jpg", "海.JPG"]);
        assert_eq!(sorted(by(By::Modified, true)), ["海.JPG", "0.jpg", "b2.jpg", "b10.jpg", "ä.mp4"]);
        assert_eq!(sorted(by(By::Size, false)), ["ä.mp4", "0.jpg", "b2.jpg", "b10.jpg", "海.JPG"]);
        assert_eq!(sorted(by(By::Size, true)), ["海.JPG", "b2.jpg", "b10.jpg", "0.jpg", "ä.mp4"]);
        assert_eq!(sorted(Order::default()), alphabet);
        assert_eq!(sorted(by(By::Name, true)), alphabet.iter().rev().copied().collect::<Vec<_>>());
        assert_eq!(sorted(Order::default()), alphabet);
    }

    #[test]
    fn a_folder_is_read_in_the_order_it_has_by_then() {
        let dir = folder(&["old.txt", "z/new.jpg"]);
        dated(dir.path(), "old.jpg", 10, 1);
        dated(&dir.path().join("z"), "newer.jpg", 40_000, 1);
        let mut found = Library::default();
        scan(dir.path(), true, || by(By::Modified, false), &CANCEL, |l, _| found = l).unwrap();
        assert_eq!(names(&found), ["newer.jpg", "new.jpg", "old.jpg"]);
        assert!(found.row(2).unwrap().tagged && found.complete);
    }

    #[test]
    fn what_is_not_known_comes_last_and_other_folders_after_the_open_one() {
        let dir = folder(&["a.jpg", "b.jpg", "z/c.jpg"]);
        let elsewhere = folder(&["0.jpg"]);
        let mut l = open(dir.path(), true);
        l.relocate(&[(0, elsewhere.path().join("0.jpg"))]);
        assert_eq!(names(&l), ["0.jpg", "b.jpg", "c.jpg"]);
        fs::remove_file(dir.path().join("b.jpg")).unwrap();
        for reversed in [false, true] {
            l.sort(by(By::Name, reversed), &CANCEL);
            assert_eq!(names(&l), if reversed { ["c.jpg", "b.jpg", "0.jpg"] } else { ["b.jpg", "c.jpg", "0.jpg"] });
            l.sort(by(By::Size, reversed), &CANCEL);
            // On Windows, the size is known since the folder was read.
            assert!(cfg!(windows) || names(&l)[2] == "b.jpg");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_counts_as_what_it_leads_to() {
        let dir = folder(&["small.jpg"]);
        let far = folder(&[]);
        dated(far.path(), "large", 1, 5000);
        std::os::unix::fs::symlink(far.path().join("large"), dir.path().join("link.jpg")).unwrap();
        std::os::unix::fs::symlink("/nonexistent", dir.path().join("broken.jpg")).unwrap();
        let mut l = open(dir.path(), false);
        l.sort(by(By::Size, false), &CANCEL);
        assert_eq!(names(&l), ["link.jpg", "small.jpg", "broken.jpg"]);
        l.sort(by(By::Size, true), &CANCEL);
        assert_eq!(names(&l), ["small.jpg", "link.jpg", "broken.jpg"]);
    }

    #[test]
    fn another_order_keeps_what_is_shown_selected_and_new() {
        let dir = folder(&["4.txt"]);
        (1..=6).for_each(|n| dated(dir.path(), &format!("{n}.jpg"), n, 1));
        let mut l = open(dir.path(), false);
        l.set_filter(Filter { tagged: Some(false), only: Some([0, 1, 3, 4, 5].into()), ..Default::default() });
        assert_eq!(names(&l), ["1.jpg", "2.jpg", "5.jpg", "6.jpg"]);
        l.select(1..3);
        // It has tags now, but stays in sight until the filter is set again.
        l.set(0, TAGGED, true);
        let shift = l.insert(&[(1, dir.path().join("2 copy.jpg"))]);
        assert_eq!((shift.now(1), shift.now(2)), (Some(1), Some(3)));
        dated(dir.path(), "2 copy.jpg", 99, 1);

        let newest = by(By::Modified, false);
        let shift = l.sort(newest, &CANCEL);
        assert_eq!(names(&l), ["2 copy.jpg", "6.jpg", "5.jpg", "2.jpg", "1.jpg"]);
        assert_eq!(shift.now(0), l.find(&dir.path().join("1.jpg")));
        let marked = |mark| l.marked(mark).into_iter().map(|id| l.row(id).unwrap().name).collect::<Vec<_>>();
        assert_eq!((marked(SELECTED), marked(NEW)), (vec!["5.jpg".into(), "2.jpg".into()], vec!["2 copy.jpg".to_string()]));
        // From one that is hidden, it goes on where it would be.
        let id = |name: &str| l.find(&dir.path().join(name));
        let (hidden, shown) = (id("4.jpg").unwrap(), id("5.jpg").unwrap());
        assert_eq!((l.shows(hidden), l.shows(shown)), (false, true));
        assert_eq!(
            [1, 2, 9, -1, -9].map(|by| l.step(hidden, by)),
            ["2", "1", "1", "5", "2 copy"].map(|n| id(&format!("{n}.jpg")))
        );
        assert_eq!([1, 9, 0, -1].map(|by| l.step(shown, by)), ["2", "1", "5", "6"].map(|n| id(&format!("{n}.jpg"))));

        // The files of a filter are the same ones as before.
        l.set_filter(Filter { tagged: None, ..l.filter.clone() });
        assert_eq!(names(&l), ["2 copy.jpg", "6.jpg", "5.jpg", "4.jpg", "2.jpg", "1.jpg"]);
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
