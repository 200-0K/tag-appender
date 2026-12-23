//! The app's one database file: workspaces, tag lists, settings, bookmarks and undo history.
//! Tags themselves live in the `.txt` files, so losing this file never loses a tag.

use crate::ops::{Step, Unit};
use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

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
PRAGMA user_version = 1;
";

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
        anyhow::ensure!(version <= 1, "This database was made by a newer version of Tag Appender.");
        if version == 0 {
            db.execute_batch(&format!("BEGIN; {SCHEMA} COMMIT;"))?;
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
            .context("A tag list with this name already exists.")?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn rename_list(&self, id: i64, name: &str) -> Result<()> {
        self.db
            .execute("UPDATE tag_list SET name = ? WHERE id = ?", params![required(name)?, id])
            .context("A tag list with this name already exists.")?;
        Ok(())
    }

    pub fn delete_list(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM tag_list WHERE id = ?", [id])?;
        Ok(())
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
                added += insert.execute(params![list, group, name, at])?;
            }
            Ok(added)
        })
    }

    pub fn delete_tags(&mut self, ids: &[i64]) -> Result<()> {
        self.for_each_tag(ids, "DELETE FROM tag WHERE id = ?1")
    }

    /// Puts deleted tags back exactly where they were in the given order.
    pub fn restore_tags(&mut self, list: i64, tags: &[Tag], order: &[i64]) -> Result<()> {
        self.in_transaction(|tx| {
            for t in tags {
                tx.execute(
                    "INSERT OR IGNORE INTO tag (id, list_id, group_id, name, position, locked) VALUES (?, ?, (SELECT id FROM tag_group WHERE id = ?), ?, 0, ?)",
                    params![t.id, list, t.group, t.name, t.locked],
                )?;
            }
            write_order(tx, "tag", order)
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
        self.db.execute("UPDATE tag SET name = ? WHERE id = ?", params![name, id]).context("This tag is already in the list.")?;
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
            .context("A group with this name already exists.")?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn rename_group(&self, id: i64, name: &str) -> Result<()> {
        self.db
            .execute("UPDATE tag_group SET name = ? WHERE id = ?", params![required(name)?, id])
            .context("A group with this name already exists.")?;
        Ok(())
    }

    /// Its tags stay in the list, without a group.
    pub fn delete_group(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM tag_group WHERE id = ?", [id])?;
        Ok(())
    }

    /// Puts a deleted group back in front of `before`, with those of its tags that are in no other group by now.
    pub fn restore_group(&mut self, list: i64, group: &Group, before: Option<i64>, tags: &[i64]) -> Result<()> {
        self.in_transaction(|tx| {
            tx.execute(
                "INSERT INTO tag_group (id, list_id, name, position) VALUES (?, ?, ?, 0)",
                params![group.id, list, group.name],
            )
            .context("A group with this name already exists.")?;
            for tag in tags {
                tx.execute(
                    "UPDATE tag SET group_id = ? WHERE id = ? AND list_id = ? AND group_id IS NULL",
                    params![group.id, tag, list],
                )?;
            }
            reorder(tx, "tag_group", list, &[group.id], before)
        })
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

    pub fn bookmarks(&self) -> Result<HashSet<String>> {
        let mut query = self.db.prepare("SELECT path FROM bookmark")?;
        let rows = query.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn set_bookmark(&self, path: &str, on: bool) -> Result<()> {
        self.db.execute(
            if on { "INSERT OR IGNORE INTO bookmark VALUES (?)" } else { "DELETE FROM bookmark WHERE path = ?" },
            [path],
        )?;
        Ok(())
    }

    pub fn move_bookmark(&self, from: &str, to: &str) -> Result<()> {
        self.db.execute("UPDATE OR REPLACE bookmark SET path = ? WHERE path = ?", [to, from])?;
        Ok(())
    }

    // Undo history. An operation is written down before the first file is touched.

    pub fn begin_operation(&mut self, label: &str, units: &[Unit]) -> Result<i64> {
        self.in_transaction(|tx| {
            let process = std::process::id();
            tx.execute("INSERT INTO operation (label, state, process) VALUES (?, 'running', ?)", params![label, process])?;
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
            tx.execute("DELETE FROM operation WHERE id <= (SELECT max(id) FROM operation) - ?", [HISTORY_KEPT])?;
            Ok(())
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

    /// Where a file was before it was last moved, if that is still in the history.
    pub fn moved_from(&self, path: &str) -> Result<Option<String>> {
        Ok(self
            .db
            .query_row(
                "SELECT a FROM step JOIN operation o ON o.id = operation_id WHERE kind = 'move' AND b = ? AND state <> 'running' ORDER BY operation_id DESC, seq DESC LIMIT 1",
                [path],
                |r| r.get(0),
            )
            .optional()?)
    }
}

fn required(name: &str) -> Result<&str> {
    let name = name.trim();
    anyhow::ensure!(!name.is_empty(), "The name cannot be empty.");
    Ok(name)
}

fn reorder(tx: &Transaction, table: &str, list: i64, moving: &[i64], before: Option<i64>) -> Result<()> {
    let mut query = tx.prepare(&format!("SELECT id FROM {table} WHERE list_id = ? ORDER BY position, id"))?;
    let ids: Vec<i64> = query.query_map([list], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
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

        let (gone, order): (Vec<Tag>, Vec<i64>) =
            (vec![full.tags[0].clone(), full.tags[3].clone()], full.tags.iter().map(|t| t.id).collect());
        s.delete_tags(&gone.iter().map(|t| t.id).collect::<Vec<_>>()).unwrap();
        assert_eq!(names(&s.list(list).unwrap()), ["a", "b"]);
        s.restore_tags(list, &gone, &order).unwrap();
        assert_eq!(s.list(list).unwrap(), full);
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
        s.delete_group(two).unwrap();
        s.restore_group(list, &full.groups[1], None, &[id[2], id[3]]).unwrap();
        assert_eq!(s.list(list).unwrap(), full);
        s.move_group(list, two, Some(one)).unwrap();
        let full = s.list(list).unwrap();
        s.delete_group(two).unwrap();
        s.move_tags(list, &[id[2]], Some(one), Some(id[0])).unwrap();
        s.restore_group(list, &full.groups[0], Some(one), &[id[2], id[3]]).unwrap();
        let l = s.list(list).unwrap();
        assert_eq!((&l.groups, l.tags[0].group, l.tags[1].group), (&full.groups, Some(two), Some(one)));
        s.delete_group(two).unwrap();
        let other = s.add_group(list, "Two").unwrap();
        assert!(s.restore_group(list, &full.groups[0], None, &[]).is_err());
        assert_eq!(s.list(list).unwrap().groups.last().unwrap().id, other);
        s.delete_group(other).unwrap();
        s.restore_group(list, &full.groups[0], Some(one), &[id[3]]).unwrap();
        s.delete_group(one).unwrap();
        assert_eq!(s.list(list).unwrap().groups, [Group { id: two, name: "Two".into() }]);
        s.delete_group(two).unwrap();
        assert!(s.list(list).unwrap().tags.iter().all(|t| t.group.is_none()));
        assert!(s.rename_tag(id[0], "b").is_err() && s.rename_tag(id[0], "x,y").is_err());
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
