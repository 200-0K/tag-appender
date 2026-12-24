//! Brings over tag lists and workspaces from version 2. The old files are only read.

use crate::store::{Store, Workspace};
use crate::tagfile;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Deserialize, Default)]
struct OldList {
    #[serde(default)]
    tags: Vec<OldTag>,
    #[serde(default)]
    groups: Vec<OldGroup>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OldTag {
    Name(String),
    #[serde(rename_all = "camelCase")]
    Full {
        name: String,
        #[serde(default)]
        group_id: Option<serde_json::Value>,
        #[serde(default)]
        locked: Option<bool>,
    },
}

#[derive(Deserialize)]
struct OldGroup {
    id: serde_json::Value,
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OldConfig {
    #[serde(default)]
    workspaces: Vec<OldWorkspace>,
    active_workspace_id: Option<String>,
    /// Before workspaces existed.
    prefs: Option<OldWorkspace>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OldWorkspace {
    id: Option<String>,
    name: Option<String>,
    dir: Option<String>,
    current_profile: Option<String>,
    move_location: Option<String>,
    autotag_script: Option<String>,
    current_media_path: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    pub workspaces: usize,
    pub lists: usize,
    /// Files that could not be read, with the reason.
    pub problems: Vec<String>,
}

/// Imports the old `config.json` and every `.ta` list it mentions or that lies in `folders`.
pub fn from_version_2(store: &mut Store, config: &Path, folders: &[PathBuf]) -> Result<Imported> {
    let mut result = Imported::default();
    let old: Option<OldConfig> = match fs::read_to_string(config) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| result.problems.push(format!("{}: {e}", config.display()))).ok(),
        Err(_) => None,
    };
    let (active, mut workspaces, prefs) = old.map_or((None, vec![], None), |o| (o.active_workspace_id, o.workspaces, o.prefs));
    if workspaces.is_empty() {
        workspaces.extend(prefs);
    }

    let mut folders = folders.to_vec();
    folders.extend(workspaces.iter().filter_map(|w| Path::new(w.current_profile.as_deref()?).parent().map(Path::to_owned)));
    let mut files: Vec<PathBuf> = folders
        .iter()
        .filter_map(|dir| fs::read_dir(dir).ok())
        .flatten()
        .filter_map(|item| Some(item.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ta")) && p.is_file())
        .collect();
    files.sort();
    files.dedup();

    let mut lists = HashMap::new();
    for file in files {
        match list(store, &file) {
            Ok(id) => {
                lists.insert(file, id);
                result.lists += 1;
            }
            Err(e) => result.problems.push(format!("{}: {e:#}", file.display())),
        }
    }

    for old in workspaces {
        let name = old.name.filter(|n| !n.trim().is_empty()).unwrap_or("Default".into());
        let id = store.add_workspace(&name)?;
        let filled = |s: Option<String>| s.filter(|s| !s.is_empty());
        store.save_workspace(&Workspace {
            id,
            name,
            folder: filled(old.dir),
            current: None,
            // Version 2 moved files whenever a destination was set.
            move_on: old.move_location.as_ref().is_some_and(|m| !m.is_empty()),
            move_to: filled(old.move_location),
            list_id: old.current_profile.and_then(|p| lists.get(Path::new(&p)).copied()),
            auto_tag: old.autotag_script.unwrap_or_default(),
            subfolders: false,
        })?;
        if let Some(path) = filled(old.current_media_path) {
            store.set_current(id, &path)?;
        }
        if old.id.is_some() && old.id == active {
            store.set_setting("workspace", &id.into())?;
        }
        result.workspaces += 1;
    }
    Ok(result)
}

/// Imports one `.ta` or plain text tag list, named after the file.
pub fn list(store: &mut Store, file: &Path) -> Result<i64> {
    let bytes = fs::read(file)?;
    let text = String::from_utf8(bytes).map_err(|_| io::Error::other("this is not a text file"))?;
    let old = match text.trim_start_matches('\u{feff}').trim_start() {
        json if json.starts_with('{') => serde_json::from_str(json).context("the tag list is damaged")?,
        plain => OldList { tags: tagfile::split(plain).into_iter().map(OldTag::Name).collect(), groups: vec![] },
    };

    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let used: Vec<String> = store.lists()?.into_iter().map(|l| l.name).collect();
    let name =
        std::iter::once(stem.clone()).chain((2..).map(|n| format!("{stem} ({n})"))).find(|n| !used.contains(n)).unwrap_or(stem);
    let id = store.add_list(&name)?;
    let mut groups = HashMap::new();
    for group in old.groups {
        if let Ok(new) = store.add_group(id, &group.name) {
            groups.insert(group.id.to_string(), new);
        }
    }
    // Runs of tags in the same group are added together, which keeps the order.
    let mut locked = vec![];
    let mut run: (Option<i64>, Vec<String>) = (None, vec![]);
    for tag in old.tags {
        let (name, group, lock) = match tag {
            OldTag::Name(name) => (name, None, false),
            OldTag::Full { name, group_id, locked } => {
                (name, group_id.and_then(|g| groups.get(&g.to_string()).copied()), locked == Some(true))
            }
        };
        for name in tagfile::split(&name) {
            if group != run.0 {
                store.add_tags(id, run.0, &std::mem::take(&mut run.1))?;
                run.0 = group;
            }
            if lock {
                locked.push(name.clone());
            }
            run.1.push(name);
        }
    }
    store.add_tags(id, run.0, &run.1)?;
    let ids: Vec<i64> = store.list(id)?.tags.iter().filter(|t| locked.contains(&t.name)).map(|t| t.id).collect();
    store.lock_tags(&ids, true)?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brings_over_workspaces_and_lists() {
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        fs::write(at("Photos.ta"), r#"{"tags":[{"name":"dawn","groupId":"g1","locked":true},{"name":"sea"},"old"],"groups":[{"id":"g1","name":"Light"}],"version":2,"description":"","lastModified":"x"}"#).unwrap();
        fs::write(at("legacy.ta"), "b, a,,b").unwrap();
        fs::write(at("broken.ta"), "{oops").unwrap();
        let config = serde_json::json!({
            "workspaces": [
                {"id":"default","name":"Default","dir":"D:\\pics","currentProfile":at("Photos.ta"),"moveLocation":"D:\\done","autotagScript":"tag.exe","currentMediaPath":"D:\\pics\\a.jpg"},
                {"id":"17","name":"Other","dir":null,"currentProfile":null,"moveLocation":null,"autotagScript":null,"currentMediaPath":null}],
            "activeWorkspaceId":"17"});
        fs::write(at("config.json"), config.to_string()).unwrap();

        let mut store = Store::in_memory().unwrap();
        let result = from_version_2(&mut store, &at("config.json"), &[]).unwrap();
        assert_eq!((result.workspaces, result.lists, result.problems.len()), (2, 2, 1));
        let w = store.workspaces().unwrap();
        assert_eq!(
            (w[0].folder.as_deref(), w[0].move_on, w[1].move_on, w[1].name.as_str()),
            (Some("D:\\pics"), true, false, "Other")
        );
        assert_eq!((w[0].current.as_deref(), w[1].current.as_deref()), (Some("D:\\pics\\a.jpg"), None));
        assert_eq!(store.settings().unwrap()["workspace"], w[1].id);
        let l = store.list(w[0].list_id.unwrap()).unwrap();
        assert_eq!(l.name, "Photos");
        assert_eq!(
            l.tags.iter().map(|t| (t.name.as_str(), t.group.is_some(), t.locked)).collect::<Vec<_>>(),
            [("dawn", true, true), ("sea", false, false), ("old", false, false)]
        );
        assert_eq!(list(&mut store, &at("legacy.ta")).map(|id| store.list(id).unwrap().name).unwrap(), "legacy (2)");
    }

    #[test]
    fn starts_empty_when_there_is_nothing_to_import() {
        let mut store = Store::in_memory().unwrap();
        assert_eq!(from_version_2(&mut store, Path::new("/nope/config.json"), &[]).unwrap(), Imported::default());
    }
}
