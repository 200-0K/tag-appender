//! Tagging, renaming and moving files, planned first and undoable afterwards.
//!
//! `plan` works out every step without touching a file and asks when names clash. `run` performs
//! the steps. The caller writes them to the history in between, so even a crash can be undone.

use crate::edit::Edit;
use crate::library::{natural, stems_in, Id, Library};
use crate::safefs::{self, Stamp};
use crate::tagfile::{self, name_from_bytes, split_name, stem_key, TagFile};
use anyhow::{bail, Context, Result};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

/// Examples shown in a question. The counts cover the rest.
const EXAMPLES: usize = 50;

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Write {
        path: PathBuf,
        before: Option<String>,
        after: String,
    },
    Move {
        from: PathBuf,
        to: PathBuf,
    },
    Recycle {
        path: PathBuf,
    },
    /// A folder for new files. Undo removes it only if nothing else is in it.
    Folder {
        path: PathBuf,
    },
    /// A new file that was made from another one. The stamp is there as soon as it is written.
    Create {
        path: PathBuf,
        stamp: Option<Stamp>,
    },
}

/// Steps that succeed or fail together, and what they mean for the list.
#[derive(Debug, Clone, Default)]
pub struct Unit {
    /// The files this is about. If one is gone, nothing is done, so no tags are written for a file that is not there.
    pub files: Vec<PathBuf>,
    pub steps: Vec<Step>,
    /// Final path of each file that changed name or folder, and whether it was sent to the destination.
    pub relocated: Vec<(Id, PathBuf, bool)>,
    /// Files whose tag file may have changed.
    pub touched: Vec<PathBuf>,
    /// The new file that this makes, and the one it is made from.
    pub made: Option<(PathBuf, PathBuf)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shared {
    /// Give every file its own name, and so its own tag file.
    Rename,
    /// Keep one tag file for all. Files whose `.txt` holds notes stay untagged.
    Share,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Clash {
    KeepBoth,
    Replace,
    Skip,
}

#[derive(Debug, Clone, Default)]
pub struct Request {
    pub ids: Vec<Id>,
    pub edit: Option<Edit>,
    pub move_to: Option<PathBuf>,
    /// `None` means ask.
    pub shared: Option<Shared>,
    pub clash: Option<Clash>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Questions {
    pub shared: Vec<SharedName>,
    pub shared_count: usize,
    pub clashes: Vec<ClashingName>,
    pub clash_count: usize,
    /// How many of the clashes can be settled by replacing.
    pub replaceable: usize,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct SharedName {
    pub tag_file: String,
    /// The `.txt` holds notes, so only the file being tagged gets a new name.
    pub notes: bool,
    pub renames: Vec<(String, String)>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct ClashingName {
    pub name: String,
    pub keep_both: String,
}

#[derive(Debug, Default)]
pub struct Plan {
    pub units: Vec<Unit>,
    /// Some files get other tags. The rest only go elsewhere.
    pub changes_tags: bool,
    pub questions: Questions,
    /// Text files, whose tags would have nowhere to go.
    pub untaggable: usize,
    pub not_moved: usize,
}

impl Plan {
    pub fn needs_answer(&self) -> bool {
        self.questions.shared_count > 0 || self.questions.clash_count > 0
    }
}

pub fn plan(library: &Library, request: &Request) -> Result<Plan> {
    let mut plan = Plan::default();
    let selected: HashSet<Id> = request.ids.iter().copied().collect();
    let mut dest = request.move_to.as_deref().map(Destination::read).transpose()?;

    // Files that share a tag file are handled together. Reading is the slow part, so do it in parallel.
    let mut groups: Vec<Vec<Id>> = request.ids.par_iter().map(|id| library.siblings(*id)).filter(|g| !g.is_empty()).collect();
    groups.sort_unstable();
    groups.dedup();
    let read: Vec<Result<Group>> = groups.into_par_iter().map(|ids| Group::read(library, ids, &selected)).collect();

    let mut taken: HashMap<PathBuf, HashSet<u64>> = HashMap::new();
    for group in read {
        let group = group?;
        let files = group.members.iter().filter(|m| m.selected).map(|m| m.path.clone()).collect();
        let mut unit = Unit { files, ..Default::default() };
        let mut bundles = group.edit(library, request, &mut taken, &mut unit, &mut plan)?;
        if let Some(dest) = &mut dest {
            for bundle in &mut bundles {
                dest.receive(bundle, request.clash, &mut unit, &mut plan)?;
            }
        }
        if !unit.steps.is_empty() {
            plan.units.push(unit);
        }
    }
    Ok(plan)
}

struct Member {
    id: Id,
    path: PathBuf,
    selected: bool,
}

struct Group {
    members: Vec<Member>,
    tag_path: PathBuf,
    tags: TagFile,
}

/// Files that travel together with one tag file.
struct Bundle {
    files: Vec<(Id, PathBuf)>,
    tag: BundleTag,
}

enum BundleTag {
    None,
    Own(PathBuf),
    /// Others still use the original, so the destination gets a copy.
    Copy(String),
}

impl Group {
    fn read(library: &Library, ids: Vec<Id>, selected: &HashSet<Id>) -> Result<Self> {
        let member = |id: Id| Some(Member { id, path: library.path(id)?, selected: selected.contains(&id) });
        let mut members: Vec<Member> = ids.into_iter().filter_map(member).collect();
        // Which of them keeps the tag file must not depend on how the list is sorted.
        members.sort_by(|a, b| natural(file_name(&a.path).as_bytes(), file_name(&b.path).as_bytes()));
        let tag_path = tagfile::path_for(&members[0].path);
        // `notes.txt` would be its own tag file, so its text must never be read as tags.
        let is_itself = members.iter().any(|m| is_text(&m.path));
        let tags = if is_itself {
            TagFile::Notes
        } else {
            tagfile::read(&tag_path).with_context(|| format!("reading {}", tag_path.display()))?
        };
        Ok(Group { members, tag_path, tags })
    }

    fn edit(
        &self,
        library: &Library,
        request: &Request,
        taken: &mut HashMap<PathBuf, HashSet<u64>>,
        unit: &mut Unit,
        plan: &mut Plan,
    ) -> Result<Vec<Bundle>> {
        let (text_files, chosen): (Vec<&Member>, Vec<&Member>) =
            self.members.iter().filter(|m| m.selected).partition(|m| is_text(&m.path));
        if request.edit.is_some() {
            plan.untaggable += text_files.len();
        }
        let bundle = |members: &[&Member], tag| Bundle { files: members.iter().map(|m| (m.id, m.path.clone())).collect(), tag };
        let mut bundles: Vec<Bundle> = text_files.iter().map(|m| bundle(&[*m], BundleTag::None)).collect();
        if chosen.is_empty() {
            return Ok(bundles);
        }

        let alone = chosen.len() == self.members.len();
        let notes = self.tags == TagFile::Notes;
        let new = request.edit.as_ref().map(|e| e.apply(self.tags.tags()));
        let changed = new.filter(|new| match &self.tags {
            TagFile::Tags { tags, .. } => *new != sorted(tags),
            TagFile::Missing | TagFile::Notes => !new.is_empty(),
        });

        plan.changes_tags |= changed.is_some();
        let needs_names = changed.is_some() && (notes || !alone);
        if needs_names && request.shared != Some(Shared::Share) {
            let renaming: Vec<&Member> = if notes { chosen.clone() } else { self.members.iter().collect() };
            let dir = self.tag_path.parent().unwrap_or(Path::new(""));
            let used = taken.entry(dir.to_owned()).or_default();
            let mut number = if notes { 2 } else { 1 };
            let mut named = vec![];
            for member in renaming {
                let path = loop {
                    let path = numbered(&member.path, number);
                    number += 1;
                    if is_free(library, &path) && used.insert(key_of(&path)) {
                        break path;
                    }
                };
                named.push((member, path));
            }
            if request.shared.is_none() {
                plan.questions.shared_count += 1;
                if plan.questions.shared.len() < EXAMPLES {
                    plan.questions.shared.push(SharedName {
                        tag_file: file_name(&self.tag_path),
                        notes,
                        renames: named.iter().map(|(m, to)| (file_name(&m.path), file_name(to))).collect(),
                    });
                }
            }
            let new_text = tagfile::format(changed.as_deref().unwrap_or_default());
            let mut original = self.tags.text();
            for (member, path) in named {
                unit.steps.push(Step::Move { from: member.path.clone(), to: path.clone() });
                unit.relocated.push((member.id, path.clone(), false));
                let own = tagfile::path_for(&path);
                // The first file takes the existing tag file along, the others get a copy.
                let mut has_tags = original.is_some() || self.tags.text().is_some();
                let before = match original.take() {
                    Some(text) => {
                        unit.steps.push(Step::Move { from: self.tag_path.clone(), to: own.clone() });
                        Some(text.to_owned())
                    }
                    None => None,
                };
                let after = if member.selected { Some(new_text.clone()) } else { self.tags.text().map(str::to_owned) };
                if let Some(after) = after.filter(|a| before.as_ref() != Some(a)) {
                    unit.steps.push(Step::Write { path: own.clone(), before, after });
                    has_tags = true;
                }
                unit.touched.push(path.clone());
                if member.selected {
                    bundles.push(Bundle {
                        files: vec![(member.id, path)],
                        tag: if has_tags { BundleTag::Own(own) } else { BundleTag::None },
                    });
                }
            }
            return Ok(bundles);
        }

        let mut text = self.tags.text().map(str::to_owned);
        if let Some(new) = changed.filter(|_| !notes) {
            let after = tagfile::format(&new);
            unit.steps.push(Step::Write { path: self.tag_path.clone(), before: text.take(), after: after.clone() });
            unit.touched.push(self.tag_path.clone());
            text = Some(after);
        } else if needs_names {
            plan.untaggable += chosen.len();
        }
        let tag = match text {
            None => BundleTag::None,
            Some(_) if alone => BundleTag::Own(self.tag_path.clone()),
            Some(text) => BundleTag::Copy(text),
        };
        bundles.push(bundle(&chosen, tag));
        Ok(bundles)
    }
}

/// The folder files are moved to, and the names already used there.
struct Destination {
    dir: PathBuf,
    stems: HashMap<u64, u32>,
    /// The folders that files came from so far, and whether each is this one.
    sources: HashMap<PathBuf, bool>,
}

impl Destination {
    fn read(dir: &Path) -> Result<Self> {
        let dir = std::path::absolute(dir)?;
        let stems = stems_in(&dir).with_context(|| format!("The destination folder {} cannot be read", dir.display()))?;
        Ok(Destination { dir, stems, sources: HashMap::new() })
    }

    fn receive(&mut self, bundle: &mut Bundle, answer: Option<Clash>, unit: &mut Unit, plan: &mut Plan) -> Result<()> {
        let (dir, sources) = (&self.dir, &mut self.sources);
        bundle.files.retain(|(_, path)| {
            let source = path.parent().unwrap_or(path);
            if !sources.contains_key(source) {
                sources.insert(source.to_owned(), safefs::same_folder(source, dir));
            }
            !sources[source]
        });
        let Some((_, first)) = bundle.files.first() else { return Ok(()) };
        let mut number = None;
        if self.stems.contains_key(&key_of(first)) {
            let free = (2..).find(|n| !self.stems.contains_key(&key_of(&numbered(first, *n)))).unwrap_or(2);
            let replaced = self.replaceable(bundle);
            if answer.is_none() {
                plan.questions.clash_count += 1;
                plan.questions.replaceable += usize::from(replaced.is_some());
                if plan.questions.clashes.len() < EXAMPLES {
                    let (name, keep_both) = (file_name(first), file_name(&numbered(first, free)));
                    plan.questions.clashes.push(ClashingName { name, keep_both });
                }
            }
            match (answer, replaced) {
                (Some(Clash::Skip), _) => {
                    plan.not_moved += bundle.files.len();
                    return Ok(());
                }
                (Some(Clash::Replace), Some(old)) => unit.steps.extend(old.into_iter().map(|path| Step::Recycle { path })),
                // What cannot be replaced safely is kept under a new name.
                _ => number = Some(free),
            }
        }

        let target =
            |path: &Path| self.dir.join(number.map_or(path.to_owned(), |n| numbered(path, n)).file_name().unwrap_or_default());
        let mut tag_target = None;
        for (id, path) in &bundle.files {
            let to = target(path);
            unit.steps.push(Step::Move { from: path.clone(), to: to.clone() });
            unit.relocated.push((*id, to.clone(), true));
            unit.touched.push(path.clone());
            unit.touched.push(to.clone());
            tag_target = Some(tagfile::path_for(&to));
            *self.stems.entry(key_of(&to)).or_insert(0) += 1;
        }
        if let Some(to) = tag_target {
            match &bundle.tag {
                BundleTag::None => {}
                BundleTag::Own(from) => unit.steps.push(Step::Move { from: from.clone(), to }),
                BundleTag::Copy(text) => unit.steps.push(Step::Write { path: to, before: None, after: text.clone() }),
            }
        }
        Ok(())
    }

    /// The files to recycle if the bundle can take their place without affecting any other file.
    fn replaceable(&self, bundle: &Bundle) -> Option<Vec<PathBuf>> {
        let mut old = vec![];
        for (_, path) in &bundle.files {
            let there = self.dir.join(path.file_name()?);
            there.is_file().then(|| old.push(there))?;
        }
        let tag = tagfile::path_for(&old[0]);
        if tag.exists() {
            matches!(tagfile::read(&tag), Ok(TagFile::Tags { .. })).then(|| old.push(tag))?;
        }
        (self.stems.get(&key_of(&old[0])) == Some(&(old.len() as u32))).then_some(old)
    }
}

pub(crate) fn is_text(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("txt"))
}

pub(crate) fn key_of(path: &Path) -> u64 {
    stem_key(path.file_name().unwrap_or_default().as_encoded_bytes())
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

fn sorted(tags: &[String]) -> Vec<String> {
    let mut tags = tags.to_vec();
    tags.sort();
    tags
}

/// Whether a new file can have this path. One with the same name and another ending would share its tag file.
pub(crate) fn is_free(library: &Library, path: &Path) -> bool {
    library.sharing(path).is_empty() && !path.exists() && !tagfile::path_for(path).exists()
}

/// `cat.jpg` -> `cat (2).jpg`
pub(crate) fn numbered(path: &Path, n: u32) -> PathBuf {
    let (stem, ext) = split_name(path.file_name().unwrap_or_default().as_encoded_bytes());
    path.with_file_name(name_with(stem, &format!(" ({n})"), ext))
}

/// A name with something added before its ending. The end of a very long one makes room for that.
pub(crate) fn name_with(stem: &[u8], added: &str, ext: &[u8]) -> OsString {
    let length = if cfg!(windows) { added.encode_utf16().count() } else { added.len() };
    let mut name: OsString = match std::str::from_utf8(stem) {
        Ok(stem) => shortened(stem, room(ext).saturating_sub(length)).into(),
        Err(_) => name_from_bytes(stem),
    };
    name.push(added);
    if !ext.is_empty() {
        name.push(".");
        name.push(name_from_bytes(ext));
    }
    name
}

/// How long a name can be before its ending, so that the one of the tag file fits too.
pub(crate) fn room(ext: &[u8]) -> usize {
    const LONGEST: usize = 255;
    LONGEST.saturating_sub(".".len() + ext.len().max("txt".len()))
}

/// The start of a text that takes no more than `room`. Windows counts in UTF-16, the others in bytes.
pub(crate) fn shortened(text: &str, room: usize) -> &str {
    let mut used = 0;
    let end = text.char_indices().find(|(_, c)| {
        used += if cfg!(windows) { c.len_utf16() } else { c.len_utf8() };
        used > room
    });
    end.map_or(text, |(at, _)| text[..at].trim_end())
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    /// Units that went through.
    pub done: usize,
    /// Position and reason of each unit that did not. Its files are as they were.
    #[serde(skip)]
    pub failed: BTreeMap<usize, String>,
    pub cancelled: bool,
}

/// How many of some files have each tag.
#[derive(Debug, Default, Serialize, PartialEq)]
pub struct TagCounts {
    pub total: usize,
    pub tags: Vec<(String, usize)>,
    /// Text files, and files whose `.txt` holds notes.
    pub without_tag_file: usize,
}

fn read_tags(library: &Library, id: Id) -> TagFile {
    match library.path(id) {
        Some(path) if !is_text(&path) => tagfile::read(&tagfile::path_for(&path)).unwrap_or(TagFile::Notes),
        _ => TagFile::Notes,
    }
}

/// Counts tags, or gives up with `None` as soon as `outdated` says nobody waits for them.
pub fn count_tags(library: &Library, ids: &[Id], outdated: impl Fn() -> bool + Sync) -> Option<TagCounts> {
    type Part = (HashMap<String, usize>, usize);
    let count = |mut part: Part, id: &Id| {
        if outdated() {
            return None;
        }
        match read_tags(library, *id) {
            TagFile::Tags { tags, .. } => tags.into_iter().for_each(|t| *part.0.entry(t).or_insert(0) += 1),
            TagFile::Notes => part.1 += 1,
            TagFile::Missing => {}
        }
        Some(part)
    };
    let merge = |mut a: Part, b: Part| {
        b.0.into_iter().for_each(|(tag, n)| *a.0.entry(tag).or_insert(0) += n);
        Some((a.0, a.1 + b.1))
    };
    let (tags, without_tag_file) = ids.par_iter().try_fold(Part::default, count).try_reduce(Part::default, merge)?;
    let mut tags: Vec<_> = tags.into_iter().collect();
    tags.sort();
    Some(TagCounts { total: ids.len(), tags, without_tag_file })
}

/// Every listed file that has this tag.
pub fn files_with_tag(library: &Library, tag: &str, cancel: &AtomicBool, progress: impl Fn(usize, usize) + Sync) -> Vec<Id> {
    let tagged = library.marked(crate::library::mark::TAGGED);
    let done = AtomicUsize::new(0);
    let has = |id: &Id| {
        progress(done.fetch_add(1, Relaxed) + 1, tagged.len());
        !cancel.load(Relaxed) && read_tags(library, *id).tags().iter().any(|t| t == tag)
    };
    tagged.par_iter().copied().filter(has).collect()
}

/// Performs all units. Moves run one after another, because parallel copies slow disks down.
pub fn run(units: &[Unit], cancel: &AtomicBool, progress: impl Fn(usize) + Sync) -> Outcome {
    let done = AtomicUsize::new(0);
    let work = |(at, unit): (usize, &Unit)| {
        let result =
            if cancel.load(Relaxed) { Err("cancelled".to_owned()) } else { unit.perform().map_err(|e| format!("{e:#}")) };
        progress(done.fetch_add(1, Relaxed) + 1);
        result.err().map(|e| (at, e))
    };
    let moves = units.iter().any(|u| u.steps.iter().any(|s| matches!(s, Step::Move { .. })));
    let failed: BTreeMap<_, _> = if moves {
        units.iter().enumerate().filter_map(work).collect()
    } else {
        units.par_iter().enumerate().filter_map(work).collect()
    };
    Outcome { done: units.len() - failed.len(), failed, cancelled: cancel.load(Relaxed) }
}

impl Unit {
    fn perform(&self) -> Result<()> {
        // A drive that does not answer is no proof that the file is gone. The steps say more then.
        if let Some(gone) = self.files.iter().find(|p| matches!(p.try_exists(), Ok(false))) {
            bail!("{} is no longer in the folder. Press F5 to read the folder again.", file_name(gone));
        }
        forward(&self.steps)
    }
}

pub(crate) fn forward(steps: &[Step]) -> Result<()> {
    for (at, step) in steps.iter().enumerate() {
        if let Err(e) = step.apply() {
            for done in steps[..at].iter().rev() {
                done.revert().context("and putting things back failed too")?;
            }
            return Err(e);
        }
    }
    Ok(())
}

fn backward(steps: &[Step]) -> Result<()> {
    for (at, step) in steps.iter().enumerate().rev() {
        if let Err(e) = step.revert() {
            for undone in &steps[at + 1..] {
                undone.apply().context("and putting things back failed too")?;
            }
            return Err(e);
        }
    }
    Ok(())
}

/// What `undo` did, for the list to catch up with.
#[derive(Debug, Default)]
pub struct Undone {
    /// Reasons for units that could not be undone. Their files are as they were.
    pub failed: Vec<String>,
    /// The steps of those units, and of the ones it did not come to, for another try.
    pub left: Vec<Vec<Step>>,
    /// It ended before it came to all of them.
    pub cancelled: bool,
    /// Where each file was last and where it is again.
    pub returned: Vec<(PathBuf, PathBuf)>,
    /// New files that are gone again.
    pub removed: Vec<PathBuf>,
    touched: Vec<PathBuf>,
}

/// Puts everything back, until `cancel` becomes true.
pub fn undo(units: &[Vec<Step>], cancel: &AtomicBool, progress: impl Fn(usize)) -> Undone {
    let mut result = Undone::default();
    for (at, steps) in units.iter().enumerate() {
        if cancel.load(Relaxed) {
            result.cancelled = true;
            result.left.extend_from_slice(&units[at..]);
            break;
        }
        match backward(steps) {
            Err(e) => {
                result.failed.push(format!("{e:#}"));
                result.left.push(steps.clone());
            }
            Ok(()) => {
                let mut trail: Vec<(PathBuf, PathBuf)> = vec![];
                for step in steps.iter().rev() {
                    match step {
                        // Follow a file back through several moves to where it started.
                        Step::Move { from, to } => match trail.iter_mut().find(|(_, now)| now == to) {
                            Some((_, now)) => *now = from.clone(),
                            None => trail.push((to.clone(), from.clone())),
                        },
                        Step::Write { path, .. } | Step::Recycle { path } => result.touched.push(path.clone()),
                        Step::Create { path, .. } => result.removed.push(path.clone()),
                        Step::Folder { .. } => {}
                    }
                }
                result.touched.extend(trail.iter().flat_map(|(last, first)| [last.clone(), first.clone()]));
                result.returned.append(&mut trail);
            }
        }
        progress(at + 1);
    }
    result
}

impl Undone {
    pub fn journeys(&self) -> Vec<Journey> {
        self.returned.iter().map(|(from, to)| Journey { from: from.clone(), to: to.clone(), moved: false }).collect()
    }

    pub fn update_library(&self, library: &mut Library) {
        let home: Vec<_> = self.returned.iter().filter_map(|(last, first)| Some((library.find(last)?, first.clone()))).collect();
        library.relocate(&home);
        self.touched.iter().for_each(|p| library.refresh_tagged(p));
    }
}

/// Where a file went.
#[derive(Debug, Clone, PartialEq)]
pub struct Journey {
    pub from: PathBuf,
    pub to: PathBuf,
    /// It was moved to the chosen folder, not renamed or taken back.
    pub moved: bool,
}

/// A file that was renamed and moved made two journeys. Has to be asked before the list is brought up to date.
pub fn journeys(library: &Library, units: &[Unit], failed: &BTreeMap<usize, String>) -> Vec<Journey> {
    let mut now: HashMap<Id, PathBuf> = HashMap::new();
    let mut journeys = vec![];
    for (_, unit) in units.iter().enumerate().filter(|(at, _)| !failed.contains_key(at)) {
        for (id, to, moved) in &unit.relocated {
            let from = now.insert(*id, to.clone()).or_else(|| library.path(*id));
            journeys.extend(from.map(|from| Journey { from, to: to.clone(), moved: *moved }));
        }
    }
    journeys
}

/// Brings the list up to date with the units that went through.
pub fn update_library(library: &mut Library, units: &[Unit], failed: &BTreeMap<usize, String>) {
    let done = || units.iter().enumerate().filter(|(at, _)| !failed.contains_key(at)).map(|(_, u)| u);
    let changes: Vec<_> = done().flat_map(|u| &u.relocated).map(|(id, path, _)| (*id, path.clone())).collect();
    library.relocate(&changes);
    done().flat_map(|u| &u.touched).for_each(|p| library.refresh_tagged(p));
}

/// A plan that takes one moved file, and its own tag file, back to where it came from.
pub fn plan_return(library: &Library, id: Id, original: &Path) -> Result<Unit> {
    let path = library.path(id).context("This file is no longer in the list.")?;
    if original.exists() {
        bail!("There is already a file called {} in the original folder.", file_name(original));
    }
    let mut unit = Unit { touched: vec![path.clone(), original.to_owned()], ..Default::default() };
    unit.relocated.push((id, original.to_owned(), false));
    unit.steps.push(Step::Move { from: path.clone(), to: original.to_owned() });
    let (tag, tag_home) = (tagfile::path_for(&path), tagfile::path_for(original));
    if !is_text(&path) {
        if let TagFile::Tags { text, .. } = tagfile::read(&tag)? {
            let others = stems_in(path.parent().unwrap_or(Path::new("")))?.get(&key_of(&path)).copied().unwrap_or(0) > 2;
            match tagfile::read(&tag_home)? {
                TagFile::Missing if others => unit.steps.push(Step::Write { path: tag_home, before: None, after: text }),
                TagFile::Missing => unit.steps.push(Step::Move { from: tag, to: tag_home }),
                _ => bail!("{} already exists in the original folder.", file_name(&tag_home)),
            }
        }
    }
    Ok(unit)
}

/// After a crash, removes what the process had not finished and keeps only the steps that really happened, so that
/// they can still be undone.
pub fn recover(units: Vec<Vec<Step>>, process: u32) -> Vec<Vec<Step>> {
    let folders: HashSet<&Path> = units.iter().flatten().flat_map(Step::folders).collect();
    for folder in folders {
        // The folder may be gone or on a drive that is not connected. Then there is nothing to tidy up.
        let _ = safefs::remove_unfinished(folder, process);
    }
    let happened = |mut steps: Vec<Step>| {
        // Steps run in order, so everything before the last visible one happened too.
        let count = steps.iter().rposition(Step::happened).map_or(0, |at| at + 1);
        steps.truncate(count);
        steps
    };
    units.into_iter().map(happened).filter(|s| !s.is_empty()).collect()
}

impl Step {
    fn apply(&self) -> Result<()> {
        match self {
            Step::Write { path, before: None, after } => {
                safefs::write_new(path, after.as_bytes()).with_context(|| format!("Could not create {}", file_name(path)))
            }
            Step::Write { path, before: Some(before), after } => replace_text(path, before, after),
            Step::Move { from, to } => {
                safefs::move_new(from, to).with_context(|| format!("Could not move {} to {}", file_name(from), to.display()))
            }
            Step::Recycle { path } => recycle(path),
            Step::Folder { path } => make_folder(path),
            Step::Create { path, .. } => bail!("{} has to be saved again", file_name(path)),
        }
    }

    pub(crate) fn revert(&self) -> Result<()> {
        match self {
            Step::Write { path, before: Some(before), after } => replace_text(path, after, before),
            Step::Write { path, before: None, after } => {
                expect_text(path, after)?;
                fs::remove_file(path).with_context(|| format!("Could not remove {}", file_name(path)))
            }
            Step::Move { from, to } => {
                safefs::move_new(to, from).with_context(|| format!("Could not move {} back to {}", file_name(to), from.display()))
            }
            Step::Recycle { path } => restore(path),
            Step::Folder { path } => {
                let _ = fs::remove_dir(path);
                Ok(())
            }
            Step::Create { path, stamp } => remove_created(path, stamp.as_ref()),
        }
    }

    /// The files it changes.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        let paths = match self {
            Step::Write { path, .. } | Step::Recycle { path } | Step::Create { path, .. } | Step::Folder { path } => {
                [Some(path), None]
            }
            Step::Move { from, to } => [Some(from), Some(to)],
        };
        paths.into_iter().flatten().map(|p| p.as_path())
    }

    fn folders(&self) -> impl Iterator<Item = &Path> {
        self.paths().filter_map(Path::parent)
    }

    fn happened(&self) -> bool {
        match self {
            Step::Write { path, after, .. } => fs::read_to_string(path).is_ok_and(|now| now == *after),
            Step::Move { from, to } => !from.exists() && to.exists(),
            Step::Recycle { path } => !path.exists(),
            Step::Folder { path } => path.is_dir(),
            Step::Create { path, stamp } => stamp.as_ref().is_some_and(|s| s.fits(path)),
        }
    }

    pub fn to_row(&self) -> Result<(&'static str, String, Option<String>)> {
        let text = |p: &Path| {
            p.to_str()
                .map(str::to_owned)
                .with_context(|| format!("{} has characters in its name that cannot be stored. Rename it first.", p.display()))
        };
        Ok(match self {
            Step::Write { path, before, after } => ("write", text(path)?, Some(serde_json::to_string(&(before, after))?)),
            Step::Move { from, to } => ("move", text(from)?, Some(text(to)?)),
            Step::Recycle { path } => ("recycle", text(path)?, None),
            Step::Folder { path } => ("folder", text(path)?, None),
            Step::Create { path, stamp } => ("create", text(path)?, Some(serde_json::to_string(stamp)?)),
        })
    }

    pub fn from_row(kind: &str, a: String, b: Option<String>) -> Result<Self> {
        let (a, b) = (PathBuf::from(a), b.unwrap_or_default());
        Ok(match kind {
            "write" => {
                let (before, after) = serde_json::from_str(&b)?;
                Step::Write { path: a, before, after }
            }
            "move" => Step::Move { from: a, to: b.into() },
            "recycle" => Step::Recycle { path: a },
            "folder" => Step::Folder { path: a },
            "create" => Step::Create { path: a, stamp: serde_json::from_str(&b)? },
            other => bail!("unknown step {other}"),
        })
    }
}

fn expect_text(path: &Path, expected: &str) -> Result<()> {
    let now = fs::read_to_string(path).with_context(|| format!("Could not read {}", file_name(path)))?;
    anyhow::ensure!(now == expected, "{} was changed by another program in the meantime", file_name(path));
    Ok(())
}

fn replace_text(path: &Path, from: &str, to: &str) -> Result<()> {
    expect_text(path, from)?;
    safefs::write_atomic(path, to.as_bytes()).with_context(|| format!("Could not write {}", file_name(path)))
}

fn make_folder(path: &Path) -> Result<()> {
    fs::create_dir(path)
        .or_else(|e| if path.is_dir() { Ok(()) } else { Err(e) })
        .with_context(|| format!("Could not make the folder {}", path.display()))
}

fn to_trash(path: &Path) -> std::result::Result<(), trash::Error> {
    #[allow(unused_mut)]
    let mut trash = trash::TrashContext::default();
    #[cfg(target_os = "macos")]
    {
        // The usual way there lets Finder do it, for which the system asks the user first.
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        trash.set_delete_method(DeleteMethod::NsFileManager);
    }
    trash.delete(path)
}

/// To the Recycle Bin, because the file it was made from may be gone by now.
fn remove_created(path: &Path, stamp: Option<&Stamp>) -> Result<()> {
    if matches!(path.try_exists(), Ok(false)) {
        return Ok(());
    }
    anyhow::ensure!(stamp.is_some_and(|s| s.fits(path)), "{} was changed by another program in the meantime", file_name(path));
    // Not every drive has one.
    to_trash(path)
        .or_else(|_| if path.exists() { fs::remove_file(path) } else { Ok(()) })
        .with_context(|| format!("Could not remove {}", file_name(path)))
}

#[cfg(any(windows, target_os = "linux"))]
fn recycle(path: &Path) -> Result<()> {
    to_trash(path).with_context(|| format!("Could not move {} to the Recycle Bin", file_name(path)))
}

#[cfg(any(windows, target_os = "linux"))]
fn restore(path: &Path) -> Result<()> {
    let (name, folder) = (path.file_name().unwrap_or_default(), path.parent().unwrap_or(path));
    let newest = trash::os_limited::list()?
        .into_iter()
        .filter(|item| safefs::same_name(&item.name, name) && safefs::same_folder(&item.original_parent, folder))
        .max_by_key(|item| item.time_deleted)
        .with_context(|| format!("{} is no longer in the Recycle Bin", file_name(path)))?;
    trash::os_limited::restore_all([newest]).map_err(|e| anyhow::anyhow!("Could not restore {}: {e}", file_name(path)))
}

/// macOS cannot restore from the Trash by itself, so replacing is refused there instead.
#[cfg(target_os = "macos")]
fn recycle(_: &Path) -> Result<()> {
    bail!("Replacing files is not available on macOS yet. Choose Keep both.")
}

#[cfg(target_os = "macos")]
fn restore(_: &Path) -> Result<()> {
    bail!("Restoring from the Trash is not available on macOS")
}
