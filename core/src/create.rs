//! New files made from others. Each has a name and a tag file of its own, with the tags of the original.

use crate::library::{stems_in, Library};
use crate::ops::{file_name, forward, is_text, key_of, numbered, shortened, Outcome, Step, Unit, LONGEST_NAME};
use crate::safefs::{Draft, Stamp};
use crate::tagfile::{self, name_from_bytes, split_name};
use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::thread;

/// How much of a name is about the part that was saved. The rest is for the name of the original.
const LONGEST_ADDITION: usize = 80;

/// A new file that is wanted.
pub struct New {
    pub original: PathBuf,
    pub name: Name,
    pub extension: &'static str,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Name {
    /// The name of the original with something after it, which can be nothing.
    Added(String),
    /// What the user typed.
    Whole(String),
}

/// Plans new files, each in `folder` or beside the original.
pub fn plan(library: &Library, new: &[New], folder: Option<&Path>) -> Result<Vec<Unit>> {
    let mut taken = HashSet::new();
    let mut elsewhere: HashMap<PathBuf, HashMap<u64, u32>> = HashMap::new();
    let mut free = |path: &Path| {
        // One with the same name and another ending would share its tag file.
        let own = !path.exists() && !tagfile::path_for(path).exists() && library.sharing(path).is_empty();
        let folder = path.parent().unwrap_or(Path::new(""));
        if own && !library.has_read(folder) && !elsewhere.contains_key(folder) {
            elsewhere.insert(folder.to_owned(), stems_in(folder).unwrap_or_default());
        }
        own && !elsewhere.get(folder).is_some_and(|stems| stems.contains_key(&key_of(path))) && taken.insert(key_of(path))
    };
    let missing = folder.filter(|f| !f.is_dir());
    let mut read: Option<(&Path, Option<String>)> = None;
    let mut units = vec![];
    for New { original, name, extension } in new {
        let tags = match &read {
            Some((path, tags)) if path == original => tags.clone(),
            _ => tags_of(original)?,
        };
        read = Some((original, tags.clone()));
        let beside = original.parent().unwrap_or(Path::new(""));
        let folder = folder.unwrap_or(beside);
        let name = match name {
            // Without anything after it, the name is the one of the original.
            Name::Added(more) if more.is_empty() && folder == beside => named(original, "copy", extension),
            Name::Added(more) => named(original, more, extension),
            Name::Whole(typed) => typed_name(typed, extension),
        };
        let first = folder.join(name);
        let path = if free(&first) { first } else { (2..).map(|n| numbered(&first, n)).find(|p| free(p)).unwrap_or(first) };
        let mut steps: Vec<_> = missing.map(|path| Step::Folder { path: path.to_owned() }).into_iter().collect();
        steps.push(Step::Create { path: path.clone(), stamp: None });
        if let Some(after) = tags {
            steps.push(Step::Write { path: tagfile::path_for(&path), before: None, after });
        }
        units.push(Unit { steps, made: Some((original.clone(), path)), ..Default::default() });
    }
    Ok(units)
}

fn tags_of(original: &Path) -> Result<Option<String>> {
    if is_text(original) {
        return Ok(None);
    }
    let tags = tagfile::read(&tagfile::path_for(original))?.text().map(str::to_owned);
    Ok(tags.filter(|t| !tagfile::split(t).is_empty()))
}

/// `summer.psd` -> `summer - Moon.png`
fn named(original: &Path, more: &str, extension: &str) -> OsString {
    let more = if more.is_empty() { String::new() } else { format!(" - {}", clean(more, LONGEST_ADDITION, "copy")) };
    let length = if cfg!(windows) { more.encode_utf16().count() } else { more.len() };
    let (stem, _) = split_name(original.file_name().unwrap_or_default().as_encoded_bytes());
    let mut name: OsString = match std::str::from_utf8(stem) {
        Ok(stem) => shortened(stem, room(extension) - length).into(),
        Err(_) => name_from_bytes(stem),
    };
    name.push(format!("{more}.{extension}"));
    name
}

fn typed_name(typed: &str, extension: &str) -> OsString {
    let ending = format!(".{extension}");
    let split = typed.len().saturating_sub(ending.len());
    let has_ending = typed.is_char_boundary(split) && typed[split..].eq_ignore_ascii_case(&ending);
    // One that starts with a dot would be hidden.
    let name = clean(if has_ending { &typed[..split] } else { typed }.trim_start_matches(['.', ' ']), room(extension), "picture");
    format!("{name}{ending}").into()
}

/// For a name without its ending, so that the one of the tag file fits too.
fn room(extension: &str) -> usize {
    LONGEST_NAME - ".".len() - extension.len().max("txt".len())
}

/// Names of layers can have any characters, and more of them than a file.
fn clean(text: &str, room: usize, otherwise: &str) -> String {
    let allowed = text.chars().filter_map(|c| match c {
        '/' | '\\' | ':' | '|' => Some('-'),
        '"' | '*' | '?' | '<' | '>' => None,
        c if c.is_control() => Some(' '),
        c => Some(c),
    });
    let words = allowed.collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    match shortened(&words, room).trim_end_matches(['.', ' ']) {
        "" => otherwise.into(),
        name => name.into(),
    }
}

/// Makes the files, `at_once` as many as that. `write` puts the content of one into a file that is there already. `note`
/// keeps what identifies it, before it gets its name, so that even after a crash it can be told from other files. It
/// gets the numbers of the unit and of the step in it.
pub fn run(
    units: &mut [Unit],
    at_once: usize,
    cancel: &AtomicBool,
    write: impl Fn(usize, &Path) -> Result<()> + Sync,
    note: impl Fn(usize, usize, &Step) -> Result<()> + Sync,
) -> Outcome {
    let all = units.len();
    let failed = Mutex::new(vec![]);
    let waiting = Mutex::new(units.iter_mut().enumerate());
    let work = || loop {
        let next = waiting.lock().unwrap().next();
        let Some((at, unit)) = next else { break };
        let made =
            if cancel.load(Relaxed) { Err(anyhow!("")) } else { make(unit, |to| write(at, to), |n, step| note(at, n, step)) };
        if let Err(e) = made {
            failed.lock().unwrap().push((at, if cancel.load(Relaxed) { "cancelled".into() } else { format!("{e:#}") }));
        }
    };
    thread::scope(|scope| {
        for _ in 1..at_once.min(all) {
            scope.spawn(work);
        }
        work();
    });
    let mut failed = failed.into_inner().unwrap();
    failed.sort_unstable();
    // Only now, because the others may have needed the same folder.
    for (at, _) in &failed {
        let _ = units[*at].steps.iter().filter(|s| matches!(s, Step::Folder { .. })).try_for_each(Step::revert);
    }
    Outcome { done: all - failed.len(), failed, cancelled: cancel.load(Relaxed) }
}

fn make(unit: &mut Unit, write: impl FnOnce(&Path) -> Result<()>, note: impl FnOnce(usize, &Step) -> Result<()>) -> Result<()> {
    let at = unit.steps.iter().position(|s| matches!(s, Step::Create { .. })).context("There is nothing to save.")?;
    let (before, rest) = unit.steps.split_at_mut(at);
    let Some((created @ Step::Create { .. }, after)) = rest.split_first_mut() else { bail!("There is nothing to save.") };
    forward(before)?;
    create(created, write, |step| note(at, step))?;
    forward(after).or_else(|e| {
        created.revert()?;
        Err(e)
    })
}

fn create(step: &mut Step, write: impl FnOnce(&Path) -> Result<()>, note: impl FnOnce(&Step) -> Result<()>) -> Result<()> {
    let Step::Create { path, stamp } = step else { return Ok(()) };
    let (path, name) = (path.clone(), file_name(path));
    let draft = Draft::beside(&path).with_context(|| format!("Could not save {name}"))?;
    write(draft.path()).with_context(|| format!("Could not save {name}"))?;
    *stamp = Some(Stamp::of(draft.path())?);
    note(step)?;
    draft.finish(&path).with_context(|| format!("Could not save {name}"))
}
