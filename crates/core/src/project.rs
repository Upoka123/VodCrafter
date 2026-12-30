//! Projects: a named timeline with persistent undo history.

use crate::app::App;
use crate::db::{json, now};
use crate::error::{Error, Result};
use crate::timeline::history::{pack, unpack};
use crate::timeline::ops::{self, Context, Op};
use crate::timeline::*;
use rusqlite::{OptionalExtension, Row, Transaction};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};

const KEEP_HISTORY: i64 = 200;

#[derive(Debug, Clone, Serialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub media_id: Option<String>,
    pub concept_id: Option<String>,
    pub revision: i64,
    pub can_undo: bool,
    pub can_redo: bool,
    pub last_export: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
    pub timeline: Timeline,
}

#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub id: String,
    pub name: String,
    pub media_id: Option<String>,
    pub concept_id: Option<String>,
    pub revision: i64,
    pub duration: Us,
    pub clips: usize,
    pub width: u32,
    pub height: u32,
    /// Media and timestamp for the card thumbnail.
    pub poster: Option<(String, Us)>,
    pub last_export: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Edit {
    pub revision: i64,
    pub created: Vec<String>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub label: String,
    pub timeline: Timeline,
}

const SELECT: &str = "SELECT p.*, p.cursor > (SELECT min(seq) FROM history h WHERE h.project_id=p.id) AS can_undo,
  p.cursor < (SELECT max(seq) FROM history h WHERE h.project_id=p.id) AS can_redo FROM projects p";

fn row(r: &Row) -> rusqlite::Result<Project> {
    Ok(Project {
        id: r.get("id")?,
        name: r.get("name")?,
        media_id: r.get("media_id")?,
        concept_id: r.get("concept_id")?,
        revision: r.get("revision")?,
        can_undo: r.get::<_, Option<bool>>("can_undo")?.unwrap_or(false),
        can_redo: r.get::<_, Option<bool>>("can_redo")?.unwrap_or(false),
        last_export: r.get("last_export")?,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
        timeline: json(r, "timeline")?,
    })
}

/// Media facts looked up lazily while applying operations.
pub struct LibraryContext<'a> {
    app: &'a App,
    cache: RefCell<HashMap<String, Option<(Us, bool, bool)>>>,
}

impl<'a> LibraryContext<'a> {
    /// Loads everything up front so the database lock is free while operations run.
    pub fn new(app: &'a App) -> Result<Self> {
        let all = crate::media::list(app, None)?;
        let cache = all.into_iter().map(|m| (m.id.clone(), Some((m.duration, m.has_audio(), m.has_video())))).collect();
        Ok(LibraryContext { app, cache: RefCell::new(cache) })
    }
    fn info(&self, id: &str) -> Option<(Us, bool, bool)> {
        self.cache.borrow().get(id).copied().flatten()
    }
}

impl Context for LibraryContext<'_> {
    fn media_duration(&self, id: &str) -> Option<Us> {
        self.info(id).map(|i| i.0)
    }
    fn has_audio(&self, id: &str) -> bool {
        self.info(id).is_some_and(|i| i.1)
    }
    fn has_video(&self, id: &str) -> bool {
        self.info(id).is_some_and(|i| i.2)
    }
    fn check_effect(&self, kind: &str, transition: bool, params: &BTreeMap<String, Value>) -> Result<()> {
        self.app.effects.check(kind, transition, params)
    }
}

pub fn create(app: &App, name: &str, timeline: Timeline, media: Option<&str>, concept: Option<&str>) -> Result<Project> {
    ops::validate(&timeline, &LibraryContext::new(app)?)?;
    let id = new_id();
    let name = if name.trim().is_empty() { "Untitled video" } else { name.trim() };
    app.db.tx(|tx| {
        tx.execute(
            "INSERT INTO projects(id,name,media_id,concept_id,timeline,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
            (&id, name, media, concept, serde_json::to_string(&timeline)?, now()),
        )?;
        tx.execute("INSERT INTO history VALUES(?1,0,'Created','system',?2,?3)", (&id, pack(&timeline)?, now()))?;
        Ok(())
    })?;
    app.db.notify("project", &id);
    get(app, &id)
}

pub fn get(app: &App, id: &str) -> Result<Project> {
    app.db.one(&format!("{SELECT} WHERE p.id=?1"), [id], row)?.ok_or_else(|| Error::NotFound(format!("project {id}")))
}

pub fn list(app: &App) -> Result<Vec<Summary>> {
    let all = app.db.all(&format!("{SELECT} ORDER BY p.updated_at DESC"), [], row)?;
    Ok(all
        .into_iter()
        .map(|p| Summary {
            duration: p.timeline.duration(),
            clips: p.timeline.tracks.iter().map(|t| t.clips.len()).sum(),
            width: p.timeline.width,
            height: p.timeline.height,
            poster: p.timeline.tracks.iter().filter(|t| t.kind == TrackKind::Video).flat_map(|t| &t.clips).find_map(|c| match &c.source {
                Source::Media { media, in_us, .. } => Some((media.clone(), in_us + c.duration / 2)),
                _ => None,
            }),
            id: p.id,
            name: p.name,
            media_id: p.media_id,
            concept_id: p.concept_id,
            revision: p.revision,
            last_export: p.last_export,
            updated_at: p.updated_at,
        })
        .collect())
}

pub fn using_media(app: &App, media: &str) -> Result<Vec<String>> {
    let all = app.db.all(&format!("{SELECT} WHERE p.timeline LIKE '%' || ?1 || '%'"), [media], row)?;
    Ok(all.into_iter().filter(|p| p.timeline.media_ids().contains(media)).map(|p| p.name).collect())
}

pub fn rename(app: &App, id: &str, name: &str) -> Result<()> {
    if name.trim().is_empty() {
        return Err(Error::invalid("the name cannot be empty"));
    }
    if app.db.exec("UPDATE projects SET name=?2, updated_at=?3 WHERE id=?1", (id, name.trim(), now()))? == 0 {
        return Err(Error::NotFound(format!("project {id}")));
    }
    app.db.notify("project", id);
    Ok(())
}

pub fn delete(app: &App, id: &str) -> Result<()> {
    app.db.exec("UPDATE concepts SET project_id=NULL, status='proposed' WHERE project_id=?1", [id])?;
    app.db.exec("DELETE FROM projects WHERE id=?1", [id])?;
    app.db.notify("project", id);
    Ok(())
}

pub fn duplicate(app: &App, id: &str) -> Result<Project> {
    let p = get(app, id)?;
    create(app, &format!("{} (copy)", p.name), p.timeline, p.media_id.as_deref(), p.concept_id.as_deref())
}

fn store(tx: &Transaction, id: &str, tl: &Timeline, cursor: i64) -> Result<()> {
    tx.execute(
        "UPDATE projects SET timeline=?2, cursor=?3, revision=revision+1, updated_at=?4 WHERE id=?1",
        (id, serde_json::to_string(tl)?, cursor, now()),
    )?;
    Ok(())
}

fn done(app: &App, id: &str, label: String, created: Vec<String>) -> Result<Edit> {
    app.db.notify("project", id);
    let p = get(app, id)?;
    Ok(Edit { revision: p.revision, created, can_undo: p.can_undo, can_redo: p.can_redo, label, timeline: p.timeline })
}

/// Applies operations as one undoable step.
pub fn edit(app: &App, id: &str, label: &str, author: &str, operations: &[Op]) -> Result<Edit> {
    change(app, id, label, author, |tl, ctx| ops::apply(tl, operations, ctx))
}

/// Read-modify-write under a database transaction, so edits from other processes never get lost.
pub fn change(app: &App, id: &str, label: &str, author: &str, f: impl FnOnce(&mut Timeline, &dyn Context) -> Result<Vec<String>>) -> Result<Edit> {
    let ctx = LibraryContext::new(app)?;
    let created = app.db.tx(|tx| {
        let (json, cursor): (String, i64) = tx
            .query_row("SELECT timeline, cursor FROM projects WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("project {id}")))?;
        let mut tl: Timeline = serde_json::from_str(&json)?;
        let before = tl.clone();
        let created = f(&mut tl, &ctx)?;
        if tl == before {
            return Ok(created);
        }
        tx.execute("DELETE FROM history WHERE project_id=?1 AND seq>?2", (id, cursor))?;
        tx.execute("INSERT INTO history VALUES(?1,?2,?3,?4,?5,?6)", (id, cursor + 1, label, author, pack(&tl)?, now()))?;
        tx.execute("DELETE FROM history WHERE project_id=?1 AND seq<=?2", (id, cursor + 1 - KEEP_HISTORY))?;
        store(tx, id, &tl, cursor + 1)?;
        Ok(created)
    })?;
    done(app, id, label.into(), created)
}

pub fn undo(app: &App, id: &str, redo: bool) -> Result<Edit> {
    let label = app.db.tx(|tx| {
        let cursor: i64 = tx.query_row("SELECT cursor FROM projects WHERE id=?1", [id], |r| r.get(0)).optional()?.ok_or_else(|| Error::NotFound(format!("project {id}")))?;
        let to = if redo { cursor + 1 } else { cursor - 1 };
        let get = |seq: i64| {
            tx.query_row("SELECT data, label FROM history WHERE project_id=?1 AND seq=?2", (id, seq), |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?))).optional()
        };
        let Some((data, label)) = get(to)? else { return Err(Error::Conflict(format!("nothing to {}", if redo { "redo" } else { "undo" }))) };
        // The label shown is the edit being undone, not the one returned to.
        let label = if redo { label } else { get(cursor)?.map(|x| x.1).unwrap_or(label) };
        store(tx, id, &unpack(&data)?, to)?;
        Ok(label)
    })?;
    done(app, id, label, vec![])
}

#[derive(Debug, Serialize)]
pub struct HistoryEntry {
    pub seq: i64,
    pub label: String,
    pub author: String,
    pub at: i64,
    pub current: bool,
}

pub fn history(app: &App, id: &str) -> Result<Vec<HistoryEntry>> {
    app.db.all(
        "SELECT h.seq, h.label, h.author, h.at, h.seq=p.cursor FROM history h JOIN projects p ON p.id=h.project_id WHERE p.id=?1 ORDER BY h.seq DESC",
        [id],
        |r| Ok(HistoryEntry { seq: r.get(0)?, label: r.get(1)?, author: r.get(2)?, at: r.get(3)?, current: r.get(4)? }),
    )
}
