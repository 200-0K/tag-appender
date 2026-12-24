//! The app's one database file: workspaces, tag lists, settings, bookmarks, viewed files and undo history.
//! Tags themselves live in the `.txt` files, so losing this file never loses a tag.

use crate::library::{mark, Library};
use crate::ops::{Journey, Step, Unit};
use anyhow::{Context, Result};
use rayon::prelude::*;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const HISTORY_KEPT: i64 = 200;

const SCHEMA: &str = "
CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE tag_list (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
CREATE TABLE tag_group (
  id INTEGER PRIMARY KEY, list_id INTEGER NOT NULL REFERENCES tag_list ON DELETE CASCADE,
  name TEXT NOT NULL, position INTEGER NOT NULL, UNIQUE (list_id, name));
CREATE TABLE tag (
  id INTEGER PRIMARY KEY, list_id INTEGER NOT NULL REFERENCES tag_list ON DELETE CASCADE,
  group_id INTEGER REFERENCES tag_group ON DELETE SET NULL,
  name TEXT NOT NULL, position INTEGER NOT NULL, locked INTEGER NOT NULL DEFAULT 0, UNIQUE (list_id, name));
CREATE INDEX tag_by_group ON tag (group_id);
CREATE TABLE workspace (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, folder TEXT, subfolders INTEGER NOT NULL DEFAULT 0, current TEXT,
  move_to TEXT, move_on INTEGER NOT NULL DEFAULT 0, list_id INTEGER REFERENCES tag_list ON DELETE SET NULL,
  auto_tag TEXT NOT NULL DEFAULT '');
CREATE TABLE bookmark (path TEXT PRIMARY KEY) WITHOUT ROWID;
CREATE TABLE operation (id INTEGER PRIMARY KEY AUTOINCREMENT, label TEXT NOT NULL, state TEXT NOT NULL, process INTEGER NOT NULL);
CREATE TABLE step (
  operation_id INTEGER NOT NULL REFERENCES operation ON DELETE CASCADE, unit INTEGER NOT NULL, seq INTEGER NOT NULL,
  kind TEXT NOT NULL, a TEXT NOT NULL, b TEXT, PRIMARY KEY (operation_id, unit, seq)) WITHOUT ROWID;
CREATE INDEX step_by_target ON step (b) WHERE kind = 'move';
";

/// What later versions added, in order. Things from before have no time, so only clearing everything clears them.
const CHANGES: [&str; 2] = [
    "
CREATE TABLE viewed (path TEXT PRIMARY KEY, time INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE moved (path TEXT PRIMARY KEY, origin TEXT NOT NULL, time INTEGER NOT NULL) WITHOUT ROWID;
DROP INDEX step_by_target;
ALTER TABLE bookmark ADD COLUMN time INTEGER NOT NULL DEFAULT 0;
ALTER TABLE operation ADD COLUMN time INTEGER NOT NULL DEFAULT 0;
",
    // Ids are never given twice, so that something deleted can always come back with its own.
    "
CREATE TABLE new_group (
  id INTEGER PRIMARY KEY AUTOINCREMENT, list_id INTEGER NOT NULL REFERENCES tag_list ON DELETE CASCADE,
  name TEXT NOT NULL, position INTEGER NOT NULL, UNIQUE (list_id, name));
CREATE TABLE new_tag (
  id INTEGER PRIMARY KEY AUTOINCREMENT, list_id INTEGER NOT NULL REFERENCES tag_list ON DELETE CASCADE,
  group_id INTEGER REFERENCES new_group ON DELETE SET NULL,
  name TEXT NOT NULL, position INTEGER NOT NULL, locked INTEGER NOT NULL DEFAULT 0, UNIQUE (list_id, name));
INSERT INTO new_group SELECT id, list_id, name, position FROM tag_group;
INSERT INTO new_tag SELECT id, list_id, group_id, name, position, locked FROM tag;
DROP TABLE tag;
DROP TABLE tag_group;
ALTER TABLE new_group RENAME TO tag_group;
ALTER TABLE new_tag RENAME TO tag;
CREATE INDEX tag_by_group ON tag (group_id);
CREATE TABLE deletion (
  operation_id INTEGER PRIMARY KEY REFERENCES operation ON DELETE CASCADE,
  list_id INTEGER NOT NULL REFERENCES tag_list ON DELETE CASCADE, deleted TEXT NOT NULL);
",
];

pub struct Store {
    db: Connection,
    pub created: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    pub id: i64,
    pub name: String,
    pub folder: Option<String>,
    pub subfolders: bool,
    pub current: Option<String>,
    pub move_to: Option<String>,
    pub move_on: bool,
    pub list_id: Option<i64>,
    pub auto_tag: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TagList {
    pub id: i64,
    pub name: String,
    pub groups: Vec<Group>,
    pub tags: Vec<Tag>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub group: Option<i64>,
    pub locked: bool,
}

/// What was deleted from a tag list, with all it takes to put it back.
#[derive(Serialize, Deserialize)]
enum Deleted {
    /// Each with the one it followed.
    Tags {
        tags: Vec<(Tag, Option<i64>)>,
    },
    Group {
        group: Group,
        before: Option<i64>,
        tags: Vec<i64>,
    },
}

#[derive(Debug, Serialize)]
pub struct HistoryItem {
    pub id: i64,
    pub label: String,
    /// Whether undoing this failed in part before.
    pub tried: bool,
}

/// An operation that was cut short, for example by a power failure.
pub struct Interrupted {
    pub id: i64,
    pub label: String,
    /// The process that worked on it.
    pub process: u32,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::prepare(Connection::open(path).with_context(|| format!("opening {}", path.display()))?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(db: Connection) -> Result<Self> {
        db.execute_batch(
            "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 3000;",
        )?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let newest = CHANGES.len() as i64 + 1;
        anyhow::ensure!(version <= newest, "This database was made by a newer version of Tag Appender.");
        if version < newest {
            let missing = [SCHEMA].iter().chain(&CHANGES).skip(version as usize).copied().collect::<String>();
            db.execute_batch(&format!("BEGIN; {missing} PRAGMA user_version = {newest}; COMMIT;"))?;
        }
        Ok(Store { db, created: version == 0 })
    }

    // Settings

    pub fn settings(&self) -> Result<BTreeMap<String, serde_json::Value>> {
        let mut query = self.db.prepare("SELECT key, value FROM setting")?;
        let rows = query.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        rows.map(|row| row.map(|(k, v)| (k, serde_json::from_str(&v).unwrap_or_default())).map_err(Into::into)).collect()
    }

    pub fn set_setting(&self, key: &str, value: &serde_json::Value) -> Result<()> {
        self.db.execute("INSERT OR REPLACE INTO setting VALUES (?, ?)", params![key, value.to_string()])?;
        Ok(())
    }

    // Workspaces

    pub fn workspaces(&self) -> Result<Vec<Workspace>> {
        let mut query = self.db.prepare(
            "SELECT id, name, folder, subfolders, current, move_to, move_on, list_id, auto_tag FROM workspace ORDER BY id",
        )?;
        let rows = query.query_map([], |r| {
            Ok(Workspace {
                id: r.get(0)?,
                name: r.get(1)?,
                folder: r.get(2)?,
                subfolders: r.get(3)?,
                current: r.get(4)?,
                move_to: r.get(5)?,
                move_on: r.get(6)?,
                list_id: r.get(7)?,
                auto_tag: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn add_workspace(&self, name: &str) -> Result<i64> {
        let name = required(name)?;
        self.db.execute("INSERT INTO workspace (name, list_id) VALUES (?, (SELECT min(id) FROM tag_list))", [name])?;
        Ok(self.db.last_insert_rowid())
    }

    /// Saves everything but the current file, which belongs to the folder and is forgotten when that changes.
    pub fn save_workspace(&self, w: &Workspace) -> Result<()> {
        self.db.execute(
            "UPDATE workspace SET name = ?1, current = CASE WHEN folder IS ?2 THEN current END, folder = ?2, subfolders = ?3,
             move_to = ?4, move_on = ?5, list_id = ?6, auto_tag = ?7 WHERE id = ?8",
            params![required(&w.name)?, w.folder, w.subfolders, w.move_to, w.move_on, w.list_id, w.auto_tag, w.id],
        )?;
        Ok(())
    }

    /// Remembers which file a workspace was left at.
    pub fn set_current(&self, workspace: i64, path: &str) -> Result<()> {
        self.db.prepare_cached("UPDATE workspace SET current = ? WHERE id = ?")?.execute(params![path, workspace])?;
        Ok(())
    }

    pub fn delete_workspace(&self, id: i64) -> Result<()> {
        let deleted = self.db.execute("DELETE FROM workspace WHERE id = ? AND (SELECT count(*) FROM workspace) > 1", [id])?;
        anyhow::ensure!(deleted == 1, "The last workspace cannot be deleted.");
        Ok(())
    }

    // Tag lists

    pub fn lists(&self) -> Result<Vec<Group>> {
        let mut query = self.db.prepare("SELECT id, name FROM tag_list ORDER BY name COLLATE NOCASE")?;
        let rows = query.query_map([], |r| Ok(Group { id: r.get(0)?, name: r.get(1)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn list(&self, id: i64) -> Result<TagList> {
        let name = self
            .db
            .query_row("SELECT name FROM tag_list WHERE id = ?", [id], |r| r.get(0))
            .context("This tag list no longer exists.")?;
        let mut groups = self.db.prepare_cached("SELECT id, name FROM tag_group WHERE list_id = ? ORDER BY position, id")?;
        let mut tags =
            self.db.prepare_cached("SELECT id, name, group_id, locked FROM tag WHERE list_id = ? ORDER BY position, id")?;
        let groups =
            groups.query_map([id], |r| Ok(Group { id: r.get(0)?, name: r.get(1)? }))?.collect::<rusqlite::Result<_>>()?;
        let tags = tags
            .query_map([id], |r| Ok(Tag { id: r.get(0)?, name: r.get(1)?, group: r.get(2)?, locked: r.get(3)? }))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(TagList { id, name, groups, tags })
    }

    pub fn add_list(&self, name: &str) -> Result<i64> {
        self.db
            .execute("INSERT INTO tag_list (name) VALUES (?)", [required(name)?])
            .map_err(taken("A tag list with this name already exists."))?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn rename_list(&self, id: i64, name: &str) -> Result<()> {
        self.db
            .execute("UPDATE tag_list SET name = ? WHERE id = ?", params![required(name)?, id])
            .map_err(taken("A tag list with this name already exists."))?;
        Ok(())
    }

    pub fn delete_list(&mut self, id: i64) -> Result<()> {
        self.in_transaction(|tx| {
            tx.execute("DELETE FROM operation WHERE id IN (SELECT operation_id FROM deletion WHERE list_id = ?)", [id])?;
            tx.execute("DELETE FROM tag_list WHERE id = ?", [id])?;
            Ok(())
        })
    }

    /// Adds many tags at once, skipping those already in the list. Returns how many were new.
    pub fn add_tags(&mut self, list: i64, group: Option<i64>, names: &[String]) -> Result<usize> {
        self.in_transaction(|tx| {
            let mut at: i64 =
                tx.query_row("SELECT coalesce(max(position), 0) FROM tag WHERE list_id = ?", [list], |r| r.get(0))?;
            let mut insert = tx.prepare("INSERT OR IGNORE INTO tag (list_id, group_id, name, position) VALUES (?, ?, ?, ?)")?;
            let mut added = 0;
            for name in names {
                at += 1;
                added += insert.execute(params![list, group, crate::text::unified(name), at])?;
            }
            Ok(added)
        })
    }

    /// Undoing puts them back behind those they followed, whatever has happened to the list since.
    pub fn delete_tags(&mut self, list: i64, ids: &[i64], label: &str) -> Result<()> {
        let all = self.list(list)?.tags;
        let gone: HashSet<i64> = ids.iter().copied().collect();
        let behind = std::iter::once(None).chain(all.iter().map(|t| Some(t.id)));
        let tags = all.iter().cloned().zip(behind).filter(|(t, _)| gone.contains(&t.id)).collect();
        self.in_transaction(|tx| {
            let mut delete = tx.prepare("DELETE FROM tag WHERE id = ? AND list_id = ?")?;
            for id in ids {
                delete.execute([*id, list])?;
            }
            note_deletion(tx, list, label, &Deleted::Tags { tags })
        })
    }

    pub fn lock_tags(&mut self, ids: &[i64], locked: bool) -> Result<()> {
        self.for_each_tag(
            ids,
            if locked { "UPDATE tag SET locked = 1 WHERE id = ?1" } else { "UPDATE tag SET locked = 0 WHERE id = ?1" },
        )
    }

    pub fn rename_tag(&self, id: i64, name: &str) -> Result<()> {
        let name = required(name)?;
        anyhow::ensure!(!name.contains([',', '\n', '\r']), "A tag cannot contain a comma, because commas separate tags.");
        self.db
            .execute("UPDATE tag SET name = ? WHERE id = ?", params![name, id])
            .map_err(taken("This tag is already in the list."))?;
        Ok(())
    }

    /// Moves tags into a group, in front of `before` or at the end of the list.
    pub fn move_tags(&mut self, list: i64, ids: &[i64], group: Option<i64>, before: Option<i64>) -> Result<()> {
        self.in_transaction(|tx| {
            for id in ids {
                tx.execute("UPDATE tag SET group_id = ? WHERE id = ? AND list_id = ?", params![group, id, list])?;
            }
            reorder(tx, "tag", list, ids, before)
        })
    }

    pub fn add_group(&self, list: i64, name: &str) -> Result<i64> {
        self.db
            .execute(
                "INSERT INTO tag_group (list_id, name, position) VALUES (?1, ?2, (SELECT coalesce(max(position), 0) + 1 FROM tag_group WHERE list_id = ?1))",
                params![list, required(name)?],
            )
            .map_err(taken("A group with this name already exists."))?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn rename_group(&self, id: i64, name: &str) -> Result<()> {
        self.db
            .execute("UPDATE tag_group SET name = ? WHERE id = ?", params![required(name)?, id])
            .map_err(taken("A group with this name already exists."))?;
        Ok(())
    }

    /// Its tags stay in the list, without a group. Undoing puts those back into it that are in no other by then.
    pub fn delete_group(&mut self, list: i64, id: i64, label: &str) -> Result<()> {
        let TagList { groups, tags, .. } = self.list(list)?;
        let at = groups.iter().position(|g| g.id == id).context("This group no longer exists.")?;
        let deleted = Deleted::Group {
            group: groups[at].clone(),
            before: groups.get(at + 1).map(|g| g.id),
            tags: tags.iter().filter(|t| t.group == Some(id)).map(|t| t.id).collect(),
        };
        self.in_transaction(|tx| {
            tx.execute("DELETE FROM tag_group WHERE id = ?", [id])?;
            note_deletion(tx, list, label, &deleted)
        })
    }

    /// Takes a deletion back if that is what this change was, and returns the list.
    pub fn undo_deletion(&mut self, item: &HistoryItem) -> Result<Option<i64>> {
        let found = self
            .db
            .query_row("SELECT list_id, deleted FROM deletion WHERE operation_id = ?", [item.id], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })
            .optional()?;
        let Some((list, deleted)) = found else { return Ok(None) };
        let deleted = serde_json::from_str(&deleted)?;
        let done = self.in_transaction(|tx| restore(tx, list, &deleted));
        if done.is_ok() || item.tried {
            self.forget_operation(item.id)?;
        } else {
            self.db.execute("UPDATE operation SET state = 'tried' WHERE id = ?", [item.id])?;
        }
        done.map(|()| Some(list))
    }

    pub fn move_group(&mut self, list: i64, id: i64, before: Option<i64>) -> Result<()> {
        self.in_transaction(|tx| reorder(tx, "tag_group", list, &[id], before))
    }

    fn for_each_tag(&mut self, ids: &[i64], sql: &str) -> Result<()> {
        self.in_transaction(|tx| {
            let mut statement = tx.prepare(sql)?;
            for id in ids {
                statement.execute([id])?;
            }
            Ok(())
        })
    }

    fn in_transaction<T>(&mut self, work: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let tx = self.db.transaction()?;
        let result = work(&tx)?;
        tx.commit()?;
        Ok(result)
    }

    // Bookmarks

    pub fn bookmarks(&self) -> Result<Vec<String>> {
        let mut query = self.db.prepare("SELECT path FROM bookmark")?;
        let rows = query.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_bookmark(&self, path: &str, on: bool) -> Result<()> {
        match on {
            true => self.db.execute("INSERT OR IGNORE INTO bookmark VALUES (?, ?)", params![path, now()])?,
            false => self.db.execute("DELETE FROM bookmark WHERE path = ?", [path])?,
        };
        Ok(())
    }

    // What was viewed, and clearing the history

    pub fn add_viewed(&self, path: &str) -> Result<()> {
        self.db.prepare_cached("INSERT OR REPLACE INTO viewed VALUES (?, ?)")?.execute(params![path, now()])?;
        Ok(())
    }

    /// Marks the bookmarked, viewed and moved files in a list.
    pub fn mark(&self, library: &mut Library) -> Result<()> {
        for (table, mark) in [("bookmark", mark::BOOKMARKED), ("viewed", mark::SEEN), ("moved", mark::MOVED)] {
            library.clear(mark);
            for folder in library.folders() {
                let paths = self.inside(&folder, table)?;
                let ids: Vec<_> = paths.par_iter().filter_map(|p| library.find(p.as_ref())).collect();
                ids.into_iter().for_each(|id| library.set(id, mark, true));
            }
        }
        Ok(())
    }

    /// Updates the marks of files that went somewhere.
    pub fn mark_moved(&self, library: &mut Library, journeys: &[Journey]) -> Result<()> {
        for to in journeys.iter().map(|j| &j.to) {
            if let Some(id) = library.find(to) {
                library.set(id, mark::MOVED, self.moved_from(&to.to_string_lossy())?.is_some());
            }
        }
        Ok(())
    }

    /// Where a file was before it was last moved.
    pub fn moved_from(&self, path: &str) -> Result<Option<String>> {
        let mut query = self.db.prepare_cached("SELECT origin FROM moved WHERE path = ?")?;
        Ok(query.query_row([path], |r| r.get(0)).optional()?)
    }

    /// What a table has about a folder and the folders in it.
    fn inside(&self, folder: &Path, table: &str) -> Result<Vec<String>> {
        // An empty name adds the separator, unless there is one already.
        let start = folder.join("").to_string_lossy().into_owned();
        let mut query =
            self.db.prepare_cached(&format!("SELECT path FROM {table} WHERE path >= ?1 AND path < ?1 || char(0x10ffff)"))?;
        let rows = query.query_map([start], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Bookmarks and history stay with their files.
    pub fn follow(&mut self, journeys: &[Journey]) -> Result<()> {
        self.in_transaction(|tx| {
            let tables = ["bookmark", "viewed", "moved"];
            let prepare = |sql: &str| tables.map(|t| tx.prepare(&sql.replace("TABLE", t)));
            let mut vacate = prepare("DELETE FROM TABLE WHERE path = ?").into_iter().collect::<rusqlite::Result<Vec<_>>>()?;
            let mut follow =
                prepare("UPDATE TABLE SET path = ? WHERE path = ?").into_iter().collect::<rusqlite::Result<Vec<_>>>()?;
            let mut moved = tx.prepare("INSERT OR REPLACE INTO moved VALUES (?, ?, ?)")?;
            let mut home = tx.prepare("DELETE FROM moved WHERE path = ?1 AND origin = ?1")?;
            for j in journeys.iter().filter(|j| j.from != j.to) {
                let (from, to) = (j.from.to_string_lossy(), j.to.to_string_lossy());
                // Nothing is ever overwritten, so what was known about this place is about a file that is gone.
                for table in &mut vacate {
                    table.execute([&to])?;
                }
                for table in &mut follow {
                    table.execute([&to, &from])?;
                }
                match j.moved {
                    true => moved.execute(params![to, from, now()])?,
                    false => home.execute([&to])?,
                };
            }
            Ok(())
        })
    }

    /// How much there is from the last `minutes`, or from all time.
    pub fn history(&self, minutes: Option<u32>) -> Result<History<u32>> {
        let count =
            |kind: &str| self.db.query_row(&format!("SELECT count(*) FROM {kind}"), [since(minutes)], |r| r.get::<_, u32>(0));
        let [viewed, moved, changes, bookmarks] = KINDS;
        Ok(History { viewed: count(viewed)?, moved: count(moved)?, changes: count(changes)?, bookmarks: count(bookmarks)? })
    }

    pub fn clear_history(&mut self, what: &History<bool>, minutes: Option<u32>) -> Result<()> {
        let wanted = [what.viewed, what.moved, what.changes, what.bookmarks];
        self.in_transaction(|tx| {
            for (kind, _) in KINDS.iter().zip(wanted).filter(|(_, wanted)| *wanted) {
                tx.execute(&format!("DELETE FROM {kind}"), [since(minutes)])?;
            }
            Ok(())
        })?;
        // Deleted rows would otherwise stay readable in the file until their place is needed.
        self.db.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    // Undo history. An operation is written down before the first file is touched.

    pub fn begin_operation(&mut self, label: &str, units: &[Unit]) -> Result<i64> {
        self.in_transaction(|tx| {
            let process = std::process::id();
            tx.execute(
                "INSERT INTO operation (label, state, process, time) VALUES (?, 'running', ?, ?)",
                params![label, process, now()],
            )?;
            let id = tx.last_insert_rowid();
            let mut insert = tx.prepare("INSERT INTO step VALUES (?, ?, ?, ?, ?, ?)")?;
            for (unit, steps) in units.iter().map(|u| &u.steps).enumerate() {
                for (seq, step) in steps.iter().enumerate() {
                    let (kind, a, b) = step.to_row()?;
                    insert.execute(params![id, unit as i64, seq as i64, kind, a, b])?;
                }
            }
            Ok(id)
        })
    }

    /// Forgets what was noted about files that are gone. New ones may get the same names.
    pub fn forget_files(&mut self, paths: &[PathBuf]) -> Result<()> {
        self.in_transaction(|tx| {
            for path in paths.iter().map(|p| p.to_string_lossy()) {
                tx.execute("DELETE FROM viewed WHERE path = ?", [&path])?;
                tx.execute("DELETE FROM bookmark WHERE path = ?", [&path])?;
            }
            Ok(())
        })
    }

    /// Replaces a step of a unit, once more is known about it.
    pub fn note_step(&self, id: i64, unit: usize, at: usize, step: &Step) -> Result<()> {
        let (kind, a, b) = step.to_row()?;
        self.db.execute(
            "UPDATE step SET kind = ?, a = ?, b = ? WHERE operation_id = ? AND unit = ? AND seq = ?",
            params![kind, a, b, id, unit as i64, at as i64],
        )?;
        Ok(())
    }

    /// Forgets the units that did not happen and makes the rest undoable.
    pub fn finish_operation(&mut self, id: i64, failed: &[usize]) -> Result<()> {
        self.in_transaction(|tx| {
            for unit in failed {
                tx.execute("DELETE FROM step WHERE operation_id = ? AND unit = ?", params![id, *unit as i64])?;
            }
            tx.execute("UPDATE operation SET state = 'done' WHERE id = ?", [id])?;
            tx.execute(
                "DELETE FROM operation WHERE id = ? AND NOT EXISTS (SELECT 1 FROM step WHERE operation_id = operation.id)",
                [id],
            )?;
            forget_oldest(tx)
        })
    }

    pub fn relabel_operation(&self, id: i64, label: &str) -> Result<()> {
        self.db.execute("UPDATE operation SET label = ? WHERE id = ?", params![label, id])?;
        Ok(())
    }

    /// Undoing is as interruptible as doing, so it is marked the same way.
    pub fn reopen_operation(&self, id: i64) -> Result<()> {
        self.db.execute("UPDATE operation SET state = 'running', process = ? WHERE id = ?", [std::process::id() as i64, id])?;
        Ok(())
    }

    fn forget_operation(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM operation WHERE id = ?", [id])?;
        Ok(())
    }

    /// Forgets an operation after undoing it. What could not be undone, perhaps because a file was in use,
    /// can be tried again. If that changes nothing, it is dropped too, so that it does not block older ones.
    pub fn finish_undo(&mut self, item: &HistoryItem, all: usize, left: &[Vec<Step>]) -> Result<()> {
        if left.is_empty() || (item.tried && left.len() == all) {
            return self.forget_operation(item.id);
        }
        self.replace_steps(item.id, left)?;
        self.db.execute("UPDATE operation SET state = 'tried' WHERE id = ?", [item.id])?;
        Ok(())
    }

    pub fn last_operation(&self) -> Result<Option<HistoryItem>> {
        let mut query = self.db.prepare_cached(
            "SELECT id, label, state = 'tried' FROM operation WHERE state IN ('done', 'tried') ORDER BY id DESC LIMIT 1",
        )?;
        let item = |r: &rusqlite::Row| Ok(HistoryItem { id: r.get(0)?, label: r.get(1)?, tried: r.get(2)? });
        Ok(query.query_row([], item).optional()?)
    }

    pub fn operation(&self, id: i64) -> Result<Vec<Vec<Step>>> {
        let mut query = self.db.prepare("SELECT unit, kind, a, b FROM step WHERE operation_id = ? ORDER BY unit, seq")?;
        let mut units: BTreeMap<i64, Vec<Step>> = BTreeMap::new();
        let mut rows = query.query([id])?;
        while let Some(r) = rows.next()? {
            units.entry(r.get(0)?).or_default().push(Step::from_row(&r.get::<_, String>(1)?, r.get(2)?, r.get(3)?)?);
        }
        Ok(units.into_values().collect())
    }

    /// Operations cut short by a crash or power loss.
    pub fn interrupted(&self) -> Result<Vec<Interrupted>> {
        let mut query = self.db.prepare("SELECT id, label, process FROM operation WHERE state = 'running' ORDER BY id")?;
        let rows = query.query_map([], |r| Ok(Interrupted { id: r.get(0)?, label: r.get(1)?, process: r.get(2)? }))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn replace_steps(&mut self, id: i64, units: &[Vec<Step>]) -> Result<()> {
        self.in_transaction(|tx| {
            tx.execute("DELETE FROM step WHERE operation_id = ?", [id])?;
            for (unit, steps) in units.iter().enumerate() {
                for (seq, step) in steps.iter().enumerate() {
                    let (kind, a, b) = step.to_row()?;
                    tx.execute("INSERT INTO step VALUES (?, ?, ?, ?, ?, ?)", params![id, unit as i64, seq as i64, kind, a, b])?;
                }
            }
            Ok(())
        })?;
        self.finish_operation(id, &[])
    }
}

/// One value for each kind of history.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct History<T> {
    pub viewed: T,
    /// Where moved files came from.
    pub moved: T,
    /// What can be undone.
    pub changes: T,
    pub bookmarks: T,
}

/// What each kind of history consists of. Whatever was cut short stays, to tidy up at the next start.
const KINDS: [&str; 4] = [
    "viewed WHERE time >= ?",
    "moved WHERE time >= ?",
    "operation WHERE time >= ? AND state <> 'running'",
    "bookmark WHERE time >= ?",
];

/// In seconds.
fn now() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn since(minutes: Option<u32>) -> i64 {
    minutes.map_or(0, |m| now() - 60 * m as i64)
}

fn forget_oldest(tx: &Transaction) -> Result<()> {
    tx.execute("DELETE FROM operation WHERE id <= (SELECT max(id) FROM operation) - ?", [HISTORY_KEPT])?;
    Ok(())
}

fn note_deletion(tx: &Transaction, list: i64, label: &str, deleted: &Deleted) -> Result<()> {
    tx.execute("INSERT INTO operation (label, state, process, time) VALUES (?, 'done', 0, ?)", params![label, now()])?;
    let id = tx.last_insert_rowid();
    tx.execute("INSERT INTO deletion VALUES (?, ?, ?)", params![id, list, serde_json::to_string(deleted)?])?;
    forget_oldest(tx)
}

fn restore(tx: &Transaction, list: i64, deleted: &Deleted) -> Result<()> {
    match deleted {
        Deleted::Tags { tags } => {
            let mut order = in_order(tx, "tag", list)?;
            let mut insert = tx.prepare(
                "INSERT OR IGNORE INTO tag (id, list_id, group_id, name, position, locked) VALUES (?, ?, (SELECT id FROM tag_group WHERE id = ?), ?, 0, ?)",
            )?;
            for (tag, behind) in tags {
                insert.execute(params![tag.id, list, tag.group, tag.name, tag.locked])?;
                let at = behind.map_or(0, |b| order.iter().position(|id| *id == b).map_or(order.len(), |at| at + 1));
                order.insert(at, tag.id);
            }
            write_order(tx, "tag", &order)
        }
        Deleted::Group { group, before, tags } => {
            tx.execute(
                "INSERT INTO tag_group (id, list_id, name, position) VALUES (?, ?, ?, 0)",
                params![group.id, list, group.name],
            )
            .map_err(taken("A group with this name already exists."))?;
            let mut join = tx.prepare("UPDATE tag SET group_id = ? WHERE id = ? AND list_id = ? AND group_id IS NULL")?;
            for tag in tags {
                join.execute([group.id, *tag, list])?;
            }
            reorder(tx, "tag_group", list, &[group.id], *before)
        }
    }
}

/// What to say when a name is there already. Other errors stay as they are.
fn taken(text: &'static str) -> impl Fn(rusqlite::Error) -> anyhow::Error {
    move |e| match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::ConstraintViolation) => anyhow::anyhow!(text),
        _ => e.into(),
    }
}

fn required(name: &str) -> Result<&str> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "The name cannot be empty.");
    Ok(name)
}

fn in_order(tx: &Transaction, table: &str, list: i64) -> Result<Vec<i64>> {
    let mut query = tx.prepare(&format!("SELECT id FROM {table} WHERE list_id = ? ORDER BY position, id"))?;
    let ids = query.query_map([list], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

fn reorder(tx: &Transaction, table: &str, list: i64, moving: &[i64], before: Option<i64>) -> Result<()> {
    let ids = in_order(tx, table, list)?;
    let set: HashSet<i64> = moving.iter().copied().collect();
    let mut order: Vec<i64> = ids.into_iter().filter(|id| !set.contains(id)).collect();
    let at = before.and_then(|b| order.iter().position(|id| *id == b)).unwrap_or(order.len());
    order.splice(at..at, moving.iter().copied());
    write_order(tx, table, &order)
}

fn write_order(tx: &Transaction, table: &str, order: &[i64]) -> Result<()> {
    let mut update = tx.prepare(&format!("UPDATE {table} SET position = ? WHERE id = ?"))?;
    for (at, id) in order.iter().enumerate() {
        update.execute(params![at as i64 + 1, id])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERYTHING: History<bool> = History { viewed: true, moved: true, changes: true, bookmarks: true };

    fn names(l: &TagList) -> Vec<&str> {
        l.tags.iter().map(|t| t.name.as_str()).collect()
    }

    #[test]
    fn adds_deletes_and_restores_tags_in_bulk() {
        let mut s = Store::in_memory().unwrap();
        let list = s.add_list("Main").unwrap();
        let group = s.add_group(list, "Light").unwrap();
        assert_eq!(s.add_tags(list, None, &crate::tagfile::split("c, a\nb,a,,")).unwrap(), 3);
        assert_eq!(s.add_tags(list, Some(group), &crate::tagfile::split("a,dawn")).unwrap(), 1);
        let full = s.list(list).unwrap();
        assert_eq!(names(&full), ["c", "a", "b", "dawn"]);

        s.delete_tags(list, &[full.tags[3].id, full.tags[0].id], "Deleted 2 tags").unwrap();
        assert_eq!(names(&s.list(list).unwrap()), ["a", "b"]);
        assert_eq!(undo(&mut s).unwrap(), "Deleted 2 tags");
        assert_eq!(s.list(list).unwrap(), full);
        assert!(s.last_operation().unwrap().is_none());
    }

    #[test]
    fn moves_tags_and_groups() {
        let mut s = Store::in_memory().unwrap();
        let list = s.add_list("Main").unwrap();
        let (one, two) = (s.add_group(list, "One").unwrap(), s.add_group(list, "Two").unwrap());
        s.add_tags(list, None, &crate::tagfile::split("a,b,c,d")).unwrap();
        let id: Vec<i64> = s.list(list).unwrap().tags.iter().map(|t| t.id).collect();
        s.move_tags(list, &[id[3], id[2]], Some(two), Some(id[0])).unwrap();
        let l = s.list(list).unwrap();
        assert_eq!(names(&l), ["d", "c", "a", "b"]);
        assert_eq!(l.tags[0].group, Some(two));
        let full = s.list(list).unwrap();
        s.delete_group(list, two, "").unwrap();
        undo(&mut s).unwrap();
        assert_eq!(s.list(list).unwrap(), full);
        s.move_group(list, two, Some(one)).unwrap();
        s.delete_group(list, two, "").unwrap();
        s.move_tags(list, &[id[2]], Some(one), Some(id[0])).unwrap();
        undo(&mut s).unwrap();
        let l = s.list(list).unwrap();
        assert_eq!(l.groups.iter().map(|g| g.id).collect::<Vec<_>>(), [two, one]);
        assert_eq!((l.tags[0].group, l.tags[1].group), (Some(two), Some(one)));
        assert!(s.delete_group(list, 99, "").is_err());
        assert!(s.rename_tag(id[0], "b").is_err() && s.rename_tag(id[0], "x,y").is_err());
    }

    /// Takes back the last change, which has to be a deletion.
    fn undo(s: &mut Store) -> Result<String> {
        let last = s.last_operation()?.context("nothing to undo")?;
        s.undo_deletion(&last)?.context("this was no deletion")?;
        Ok(last.label)
    }

    #[test]
    fn deleted_tags_come_back_behind_those_they_followed() {
        let mut s = Store::in_memory().unwrap();
        let list = s.add_list("Main").unwrap();
        let add = |s: &mut Store, tags| s.add_tags(list, None, &crate::tagfile::split(tags)).unwrap();
        add(&mut s, "a,b,c,d");
        let id: Vec<i64> = s.list(list).unwrap().tags.iter().map(|t| t.id).collect();

        // The newest one is gone when others are added, which must not take its place.
        s.delete_tags(list, &[id[1], id[3]], "").unwrap();
        add(&mut s, "e,f");
        s.move_tags(list, &[id[2]], None, Some(id[0])).unwrap();
        undo(&mut s).unwrap();
        assert_eq!(names(&s.list(list).unwrap()), ["c", "d", "a", "b", "e", "f"]);

        let id: Vec<i64> = s.list(list).unwrap().tags.iter().map(|t| t.id).collect();
        s.delete_tags(list, &id[..2], "first").unwrap();
        s.delete_tags(list, &id[2..], "second").unwrap();
        add(&mut s, "x,a");
        assert_eq!(undo(&mut s).unwrap(), "second");
        assert_eq!(undo(&mut s).unwrap(), "first");
        assert_eq!(names(&s.list(list).unwrap()), ["c", "d", "b", "e", "f", "x", "a"], "a was added again already");
    }

    #[test]
    fn deletions_are_part_of_the_history() {
        let mut s = Store::in_memory().unwrap();
        let list = s.add_list("Main").unwrap();
        let group = s.add_group(list, "Light").unwrap();
        s.delete_group(list, group, "Deleted Light").unwrap();
        let write = Step::Write { path: "/a.txt".into(), before: None, after: "sea".into() };
        let id = s.begin_operation("Tagged a", &[Unit { steps: vec![write], ..Default::default() }]).unwrap();
        s.finish_operation(id, &[]).unwrap();
        let last = s.last_operation().unwrap().unwrap();
        assert_eq!((last.label.as_str(), s.undo_deletion(&last).unwrap()), ("Tagged a", None));
        s.finish_undo(&last, 1, &[]).unwrap();

        // What is in the way can be changed, and then it works.
        let other = s.add_group(list, "Light").unwrap();
        let error = undo(&mut s).unwrap_err();
        assert_eq!(format!("{error:#}"), "A group with this name already exists.");
        s.rename_group(other, "Dark").unwrap();
        assert_eq!(undo(&mut s).unwrap(), "Deleted Light");
        // Otherwise it does not block what was before it for long.
        s.delete_group(list, group, "Deleted Light").unwrap();
        s.add_group(list, "Light").unwrap();
        assert!(undo(&mut s).is_err() && undo(&mut s).is_err());
        assert!(s.last_operation().unwrap().is_none());

        s.delete_group(list, other, "Deleted Dark").unwrap();
        assert_eq!(s.history(None).unwrap().changes, 1);
        s.delete_list(list).unwrap();
        assert_eq!(s.history(None).unwrap().changes, 0, "nothing is left to put it back into");
    }

    #[test]
    fn brings_older_databases_up_to_date() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(&format!(
            "{SCHEMA} INSERT INTO bookmark VALUES ('/a.png'); INSERT INTO operation VALUES (3, 'Tagged a.png', 'done', 1);
             INSERT INTO step VALUES (3, 0, 0, 'move', '/a.png', '/done/a.png');
             INSERT INTO tag_list VALUES (1, 'Main'); INSERT INTO tag_group VALUES (4, 1, 'Light', 1);
             INSERT INTO tag VALUES (6, 1, NULL, 'sea', 2, 1), (7, 1, 4, 'dawn', 1, 0); PRAGMA user_version = 1;"
        ))
        .unwrap();
        let mut s = Store::prepare(db).unwrap();
        assert!(!s.created);
        assert_eq!(s.last_operation().unwrap().unwrap().label, "Tagged a.png");
        s.add_viewed("/a.png").unwrap();
        // It is not known when these were made.
        assert_eq!(s.history(Some(60)).unwrap(), History { viewed: 1, ..Default::default() });
        assert_eq!(s.history(None).unwrap(), History { viewed: 1, moved: 0, changes: 1, bookmarks: 1 });
        s.clear_history(&EVERYTHING, None).unwrap();
        assert_eq!(s.history(None).unwrap(), History::default());

        let list = s.list(1).unwrap();
        assert_eq!(list.groups, [Group { id: 4, name: "Light".into() }]);
        let tag = |id, name: &str, group, locked| Tag { id, name: name.into(), group, locked };
        assert_eq!(list.tags, [tag(7, "dawn", Some(4), false), tag(6, "sea", None, true)]);
        s.delete_tags(1, &[7], "").unwrap();
        s.add_tags(1, Some(4), &["dusk".into()]).unwrap();
        assert_eq!(s.list(1).unwrap().tags[1], tag(8, "dusk", Some(4), false));
        s.delete_group(1, 4, "").unwrap();
        assert_eq!(s.list(1).unwrap().tags[1].group, None);
        assert_eq!(s.add_group(1, "Light").unwrap(), 5);
    }

    #[test]
    fn clears_the_history_of_the_chosen_time_and_kind() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.db");
        let mut s = Store::open(&file).unwrap();
        let native = |path: &str| path.replace('/', std::path::MAIN_SEPARATOR_STR);
        for name in ["/x/new.png", "/x/secret name.png", "/x/sub/c.png", "/xy.png"].map(native) {
            let name = name.as_str();
            s.follow(&[Journey { from: Path::new("/from").join(&name[1..]), to: name.into(), moved: true }]).unwrap();
            s.add_viewed(name).unwrap();
            s.set_bookmark(name, true).unwrap();
        }
        let write = |path: &str| Unit {
            steps: vec![Step::Write { path: path.into(), before: None, after: "secret tag".into() }],
            ..Default::default()
        };
        for path in ["/x/new.txt", "/x/secret name.txt", "/x/running.txt"] {
            let id = s.begin_operation(path, &[write(path)]).unwrap();
            if !path.contains("running") {
                s.finish_operation(id, &[]).unwrap();
            }
        }
        for (table, column) in [("viewed", "path"), ("moved", "path"), ("bookmark", "path"), ("operation", "label")] {
            s.db.execute(&format!("UPDATE {table} SET time = time - 7200 WHERE {column} NOT LIKE '%new%'"), []).unwrap();
        }
        let mut inside = s.inside(Path::new(&native("/x")), "viewed").unwrap();
        inside.sort();
        assert_eq!(inside, ["/x/new.png", "/x/secret name.png", "/x/sub/c.png"].map(native));
        assert_eq!(s.inside(Path::new(&native("/")), "viewed").unwrap().len(), 4);

        assert_eq!(s.history(Some(60)).unwrap(), History { viewed: 1, moved: 1, changes: 1, bookmarks: 1 });
        s.clear_history(&History { bookmarks: false, ..EVERYTHING }, Some(60)).unwrap();
        assert_eq!(s.history(None).unwrap(), History { viewed: 3, moved: 3, changes: 1, bookmarks: 4 });
        assert_eq!(s.last_operation().unwrap().unwrap().label, "/x/secret name.txt");

        let stored = || {
            let files = std::fs::read_dir(dir.path()).unwrap().map(|f| std::fs::read(f.unwrap().path()).unwrap());
            files.flat_map(|bytes| String::from_utf8_lossy(&bytes).into_owned().into_bytes()).collect::<Vec<u8>>()
        };
        let has = |all: &[u8], text: &str| all.windows(text.len()).any(|w| w == text.as_bytes());
        assert!(has(&stored(), "secret name"));
        s.clear_history(&EVERYTHING, None).unwrap();
        assert_eq!(s.history(None).unwrap(), History::default());
        assert!(!has(&stored(), "secret name"), "nothing is left in the files either");
        assert_eq!(s.interrupted().unwrap().len(), 1, "needed at the next start");
    }

    #[test]
    fn bookmarks_and_history_follow_their_files() {
        let mut s = Store::in_memory().unwrap();
        let go = |from: &str, to: &str, moved| Journey { from: from.into(), to: to.into(), moved };
        for path in ["/a.png", "/done/a 2.png", "/b.png"] {
            s.add_viewed(path).unwrap();
        }
        s.set_bookmark("/a.png", true).unwrap();
        s.set_bookmark("/old/b.png", true).unwrap();
        // Renamed and moved at once, to where another file was. Then something else takes its place.
        s.follow(&[go("/a.png", "/a 2.png", false), go("/a 2.png", "/done/a 2.png", true), go("/old/b.png", "/a.png", false)])
            .unwrap();
        assert_eq!(s.inside(Path::new("/"), "viewed").unwrap(), ["/b.png", "/done/a 2.png"]);
        assert_eq!(s.bookmarks().unwrap(), ["/a.png", "/done/a 2.png"]);
        assert_eq!(s.inside(Path::new("/"), "moved").unwrap(), ["/done/a 2.png"]);

        s.follow(&[go("/done/a 2.png", "/done/c.png", false)]).unwrap();
        assert_eq!(s.moved_from("/done/c.png").unwrap().unwrap(), "/a 2.png", "a new name does not change that");
        s.follow(&[go("/done/c.png", "/a 2.png", false)]).unwrap();
        assert_eq!(s.inside(Path::new("/"), "moved").unwrap(), [""; 0], "it is back");
    }

    #[test]
    fn keeps_one_workspace() {
        let s = Store::in_memory().unwrap();
        let id = s.add_workspace("Default").unwrap();
        assert!(s.delete_workspace(id).is_err());
        s.add_workspace("Other").unwrap();
        s.delete_workspace(id).unwrap();
        assert_eq!(s.workspaces().unwrap().len(), 1);
    }
}
