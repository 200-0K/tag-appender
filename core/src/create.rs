//! New files made from others. Each has a name and a tag file of its own, with the tags of the original.

use crate::library::Library;
use crate::ops::{file_name, forward, is_text, key_of, numbered, shortened, Outcome, Step, Unit, LONGEST_NAME};
use crate::safefs::{Draft, Stamp};
use crate::tagfile::{self, name_from_bytes, split_name};
use anyhow::{anyhow, bail, Context, Result};
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// How much of a name is about the part that was saved. The rest is for the name of the original.
const LONGEST_ADDITION: usize = 80;

/// Plans new files beside one that is listed. `new` says what is added to its name, and the ending.
pub fn plan(library: &Library, original: &Path, new: &[(String, &str)]) -> Result<Vec<Unit>> {
    let tags = if is_text(original) { None } else { tagfile::read(&tagfile::path_for(original))?.text().map(str::to_owned) };
    let tags = tags.filter(|t| !tagfile::split(t).is_empty());
    let mut taken = HashSet::new();
    let mut free = |path: &Path| {
        // One with the same name and another ending would share its tag file.
        let own = !path.exists() && !tagfile::path_for(path).exists() && library.sharing(path).is_empty();
        own && taken.insert(key_of(path))
    };
    let units = new.iter().map(|(more, extension)| {
        let first = named(original, more, extension);
        let path = if free(&first) { first } else { (2..).map(|n| numbered(&first, n)).find(|p| free(p)).unwrap_or(first) };
        let mut steps = vec![Step::Create { path: path.clone(), stamp: None }];
        if let Some(after) = tags.clone() {
            steps.push(Step::Write { path: tagfile::path_for(&path), before: None, after });
        }
        Unit { steps, made: Some((original.to_owned(), path)), ..Default::default() }
    });
    Ok(units.collect())
}

/// `summer.psd` -> `summer - Moon.png`
fn named(original: &Path, more: &str, extension: &str) -> PathBuf {
    let more = format!(" - {}", clean(more));
    let length = if cfg!(windows) { more.encode_utf16().count() } else { more.len() };
    let room = LONGEST_NAME - length - ".".len() - extension.len().max("txt".len());
    let (stem, _) = split_name(original.file_name().unwrap_or_default().as_encoded_bytes());
    let mut name: OsString = match std::str::from_utf8(stem) {
        Ok(stem) => shortened(stem, room).into(),
        Err(_) => name_from_bytes(stem),
    };
    name.push(format!("{more}.{extension}"));
    original.with_file_name(name)
}

/// Names of layers can have any characters, and more of them than a file.
fn clean(text: &str) -> String {
    let allowed = text.chars().filter_map(|c| match c {
        '/' | '\\' | ':' | '|' => Some('-'),
        '"' | '*' | '?' | '<' | '>' => None,
        c if c.is_control() => Some(' '),
        c => Some(c),
    });
    let words = allowed.collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
    match shortened(&words, LONGEST_ADDITION).trim_end_matches(['.', ' ']) {
        "" => "copy".into(),
        name => name.into(),
    }
}

/// Makes the files one after another. `write` puts the content of one into a file that is there already. `note` keeps
/// what identifies it, before it gets its name, so that even after a crash it can be told from other files.
pub fn run(
    units: &mut [Unit],
    cancel: &AtomicBool,
    write: impl Fn(usize, &Path) -> Result<()>,
    note: impl Fn(usize, &Step) -> Result<()>,
) -> Outcome {
    let mut failed = vec![];
    for (at, unit) in units.iter_mut().enumerate() {
        let made = if cancel.load(Relaxed) { Err(anyhow!("")) } else { make(unit, |to| write(at, to), |step| note(at, step)) };
        if let Err(e) = made {
            failed.push((at, if cancel.load(Relaxed) { "cancelled".into() } else { format!("{e:#}") }));
        }
    }
    Outcome { done: units.len() - failed.len(), failed, cancelled: cancel.load(Relaxed) }
}

fn make(unit: &mut Unit, write: impl FnOnce(&Path) -> Result<()>, note: impl FnOnce(&Step) -> Result<()>) -> Result<()> {
    let Some((created, others)) = unit.steps.split_first_mut() else { bail!("There is nothing to save.") };
    let Step::Create { path, stamp } = created else { bail!("There is nothing to save.") };
    let (path, name) = (path.clone(), file_name(path));
    let draft = Draft::beside(&path).with_context(|| format!("Could not save {name}"))?;
    write(draft.path()).with_context(|| format!("Could not save {name}"))?;
    *stamp = Some(Stamp::of(draft.path())?);
    note(created)?;
    draft.finish(&path).with_context(|| format!("Could not save {name}"))?;
    if let Err(e) = forward(others) {
        created.revert()?;
        return Err(e);
    }
    Ok(())
}
