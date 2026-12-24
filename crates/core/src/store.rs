//! The database: one SQLite file. Events are only ever added (the database itself refuses to change or
//! delete one); how things are is worked out from them when the file is opened.
//!
//! Opening compares the file's schema with this program's: the same, go on; older, copy the file to
//! `backups/` and bring it up to date; newer, refuse (an older labtrack must not write to it).
//! To change the schema, add a step to `MIGRATIONS`; never change one that was released.

use crate::event::{Action, Draft, Event};
use crate::library::{Library, TrackKind};
use crate::{Result, error::refuse, state::Track, tables};
use chrono::{Local, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use uuid::Uuid;

const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    CREATE TABLE events (
        id TEXT PRIMARY KEY,
        track TEXT NOT NULL,          -- the tracking graph
        date TEXT NOT NULL,           -- the day it happened
        by TEXT NOT NULL,             -- initials
        action TEXT NOT NULL,         -- what it is (event::Action)
        recorded TEXT NOT NULL,
        origin TEXT NOT NULL,         -- the database it was first recorded in
        body TEXT NOT NULL            -- the whole event, as JSON
    );
    CREATE INDEX events_track ON events (track);
    CREATE TRIGGER events_keep BEFORE UPDATE ON events BEGIN SELECT RAISE(ABORT, 'events are never changed'); END;
    CREATE TRIGGER events_stay BEFORE DELETE ON events BEGIN SELECT RAISE(ABORT, 'events are never deleted'); END;
",
    "
    -- 2 (labtrack 0.2): events have times and places, and studies are completed. The table is the same;
    -- the number keeps labtrack 0.1, which can't read them, from opening the file.
    CREATE INDEX events_date ON events (date);
",
    "
    -- 3 (labtrack 0.4): plans, runs, and the graph templates that graphs were started with. The tables made
    -- from the entries (tables.rs) are not here: they are made again whenever they are out of date.
    CREATE TABLE templates (id TEXT NOT NULL, version INTEGER NOT NULL, body TEXT NOT NULL, PRIMARY KEY (id, version));
",
    "
    -- 4 (labtrack 0.5): merged graphs, where a correction can be taken back; and which entries GitHub has.
    CREATE TABLE there (repo TEXT NOT NULL, event TEXT NOT NULL, PRIMARY KEY (repo, event)) WITHOUT ROWID;
",
];

pub struct Store {
    db: Connection,
    path: PathBuf,
    /// This database's own id, on every event recorded here.
    pub origin: Uuid,
    tracks: Vec<Track>,
    templates: Vec<TrackKind>,
}

/// Tracking graphs as a file: whole histories, to bring into another labtrack or a server.
#[derive(Debug, Serialize, Deserialize)]
pub struct Bundle {
    pub labtrack_graphs: u32,
    pub exported: chrono::DateTime<Utc>,
    pub graphs: Vec<Graph>,
    /// The templates they were started with (since 3).
    #[serde(default)]
    pub templates: Vec<TrackKind>,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct Graph {
    pub id: Uuid,
    pub name: String,
    pub events: Vec<Event>,
}
/// 2 (labtrack 0.2): times, places, completed studies. 3 (0.4): plans, runs, templates. 4 (0.5): merged graphs.
/// Older files are read too.
const BUNDLE: u32 = 4;

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut db = Connection::open(path)?;
        // One labtrack at a time: what is on screen is what is in the file.
        db.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        if db.execute_batch("BEGIN EXCLUSIVE; COMMIT").is_err() {
            refuse!("{} is open in another labtrack window (or can't be written to)", path.display());
        }
        migrate(&mut db, path, MIGRATIONS)?;
        let origin: Option<String> = db.query_row("SELECT value FROM meta WHERE key = 'origin'", [], |r| r.get(0)).optional()?;
        let origin = match origin.and_then(|o| o.parse().ok()) {
            Some(o) => o,
            None => {
                let new = Uuid::now_v7();
                db.execute("INSERT INTO meta VALUES ('origin', ?1)", [new.to_string()])?;
                new
            }
        };
        let mut by_track: HashMap<String, Vec<Event>> = HashMap::new();
        {
            let mut all = db.prepare("SELECT track, body FROM events")?;
            for row in all.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                let (track, body) = row?;
                by_track.entry(track).or_default().push(serde_json::from_str(&body)?);
            }
        }
        let mut tracks = by_track.values().map(|e| Track::replay(e)).collect::<Result<Vec<_>>>()?;
        sort(&mut tracks);
        let mut templates = vec![];
        {
            let mut all = db.prepare("SELECT body FROM templates ORDER BY id, version")?;
            for body in all.query_map([], |r| r.get::<_, String>(0))? {
                templates.push(serde_json::from_str(&body?)?);
            }
        }
        let store = Store { db, path: path.into(), origin, tracks, templates };
        tables::bring_up_to_date(&store.db, &store.tracks, &store.templates)?;
        Ok(store)
    }

    /// Keep the templates the graphs here use, and give the library those it no longer has (or has changed).
    /// To be called once the library is read.
    pub fn settle(&mut self, lib: &mut Library) -> Result<()> {
        let mut used: Vec<(String, u32)> = self.tracks.iter().map(|t| (t.kind.clone(), t.template)).collect();
        used.sort();
        used.dedup();
        for (kind, version) in used {
            if let Some(t) = lib.template(&kind, version) {
                self.keep_template(t)?;
            }
        }
        lib.adopt(self.templates.clone());
        Ok(())
    }

    /// Remember a template as it is now. The first one with a number stays.
    pub fn keep_template(&mut self, t: &TrackKind) -> Result<()> {
        if self.templates.iter().any(|k| k.id == t.id && k.version == t.version) {
            return Ok(());
        }
        let tx = self.db.transaction()?;
        tx.execute("INSERT INTO templates VALUES (?1, ?2, ?3)", params![t.id, t.version, serde_json::to_string(t)?])?;
        self.templates.push(t.clone());
        tables::add_steps(&tx, &self.templates)?;
        for track in self.tracks.iter().filter(|g| g.kind == t.id) {
            tables::write(&tx, track, &self.templates)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// For questions in SQL about the tables made from the entries (see tables.rs).
    pub(crate) fn db(&self) -> &Connection {
        &self.db
    }

    /// The templates graphs here were started with.
    pub fn templates(&self) -> &[TrackKind] {
        &self.templates
    }

    /// Codes that two samples have (made on two computers before either had a tag): code, and where.
    pub fn duplicates(&self) -> Vec<(String, Vec<(Uuid, Uuid)>)> {
        let mut by_code: std::collections::BTreeMap<&str, Vec<(Uuid, Uuid)>> = Default::default();
        for t in &self.tracks {
            for n in &t.nodes {
                by_code.entry(&n.code).or_default().push((t.id, n.id));
            }
        }
        by_code.into_iter().filter(|(_, l)| l.len() > 1).map(|(c, l)| (c.to_string(), l)).collect()
    }

    /// The runs a sample went into (or is planned for).
    pub fn runs_of(&self, node: Uuid) -> Vec<&Track> {
        self.tracks.iter().filter(|t| t.nodes.iter().any(|n| n.inputs.iter().any(|l| l.node == node))).collect()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Every tracking graph, the latest first.
    pub fn tracks(&self) -> &[Track] {
        &self.tracks
    }
    pub fn track(&self, id: Uuid) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }
    pub fn get(&self, key: &str) -> Option<String> {
        self.db.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)).optional().ok().flatten()
    }
    pub fn set(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute("INSERT INTO meta VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2", [key, value])?;
        Ok(())
    }

    /// This computer's part of its codes ("A": SL-A0004), so that two computers don't give the same one. Empty: it
    /// has never been connected to a repository.
    pub fn tag(&self) -> String {
        self.get("tag").unwrap_or_default()
    }

    /// The next `n` codes with a prefix ("D": D-0001...). A code is never given twice, even when the
    /// entry that made it was corrected.
    pub fn next_codes(&self, prefix: &str, n: usize) -> Vec<String> {
        let tag = self.tag();
        let number = |code: &str| {
            let rest = code.strip_prefix(prefix)?.strip_prefix('-')?;
            // (It counts on from the codes of before it had a tag.)
            rest.strip_prefix(tag.as_str()).unwrap_or(rest).parse::<u32>().ok()
        };
        let used = self.tracks.iter().flat_map(|t| &t.events).flat_map(|e| e.action.new_nodes()).filter_map(|n| number(&n.code));
        let last = used.max().unwrap_or(0) as usize;
        (1..=n).map(|i| format!("{prefix}-{tag}{:04}", last + i)).collect()
    }

    /// Record one entry, or refuse it with nothing changed.
    pub fn record(&mut self, draft: Draft) -> Result<Uuid> {
        if draft.by.trim().is_empty() {
            refuse!("Initials are missing");
        }
        if draft.at > Local::now() {
            refuse!("{} is in the future", draft.at.format("%Y-%m-%d %H:%M"));
        }
        let event = Event {
            id: Uuid::now_v7(),
            track: draft.track,
            date: draft.at.date_naive(),
            at: Some(draft.at),
            by: draft.by.trim().into(),
            note: draft.note.trim().into(),
            recorded: Utc::now(),
            origin: self.origin,
            plan: draft.plan,
            action: draft.action,
        };
        let id = event.id;
        self.add(event.track, vec![event])?;
        Ok(id)
    }

    /// Put an entry right: it stays readable, and no longer counts. Refused if later entries need it.
    pub fn void(&mut self, track: Uuid, event: Uuid, by: &str, why: &str) -> Result<Uuid> {
        if why.trim().is_empty() {
            refuse!("Say why (it is kept with the entry)");
        }
        if let Some(t) = self.track(track) {
            if t.voided.contains_key(&event) {
                refuse!("This entry was corrected already");
            }
            if t.events.iter().any(|e| e.id == event && matches!(e.action, Action::Voided { .. })) {
                refuse!("A correction can't be corrected; record it again instead");
            }
        }
        let draft =
            Draft { track, at: Local::now().fixed_offset(), by: by.into(), note: why.into(), plan: None, action: Action::Voided { event } };
        self.record(draft)
            .map_err(|e| crate::Error::Rule(format!("It can't be taken back: {e}. If later entries depend on it, take those back first.")))
    }

    /// Add events to one graph: all or none.
    pub(crate) fn add(&mut self, track: Uuid, new: Vec<Event>) -> Result<()> {
        let mut events = self.track(track).map(|t| t.events.clone()).unwrap_or_default();
        events.extend(new.iter().cloned());
        let replayed = Track::replay(&events)?;
        // A plan made here that can't be done is refused; one that can't be any more, after something else, is kept and says why.
        if let Some(problem) = replayed
            .plans
            .iter()
            .filter(|p| new.iter().any(|e| e.id == p.event && e.origin == self.origin))
            .find_map(|p| p.problem.as_ref())
        {
            refuse!("{problem}");
        }
        let tx = self.db.transaction()?;
        for e in &new {
            insert(&tx, e)?;
        }
        tables::write(&tx, &replayed, &self.templates)?;
        tx.commit()?;
        self.keep(replayed);
        Ok(())
    }

    fn keep(&mut self, track: Track) {
        self.tracks.retain(|t| t.id != track.id);
        self.tracks.push(track);
        sort(&mut self.tracks);
    }

    /// Some or all graphs (None), whole.
    pub fn bundle(&self, ids: Option<&[Uuid]>) -> Bundle {
        let wanted = self.tracks.iter().filter(|t| ids.is_none_or(|ids| ids.contains(&t.id)));
        let used = |k: &&TrackKind| wanted.clone().any(|t| t.kind == k.id && t.template == k.version);
        let templates = self.templates.iter().filter(used).cloned().collect();
        let graphs = wanted.map(|t| Graph { id: t.id, name: t.name.clone(), events: t.events.clone() }).collect();
        Bundle { labtrack_graphs: BUNDLE, exported: Utc::now(), graphs, templates }
    }

    /// Bring graphs in. What is here already is skipped, so the same file, or a later one of the same
    /// graph, can be brought in again. All or nothing; returns how many entries were new.
    pub fn bring_in(&mut self, bundle: Bundle) -> Result<usize> {
        if !(1..=BUNDLE).contains(&bundle.labtrack_graphs) {
            refuse!("this file is of version {}; this labtrack reads 1 to {BUNDLE}: update it", bundle.labtrack_graphs);
        }
        let mut added = vec![];
        let mut replayed = vec![];
        for g in bundle.graphs {
            let mut events = self.track(g.id).map(|t| t.events.clone()).unwrap_or_default();
            let before = events.len();
            for e in g.events {
                if e.track != g.id {
                    refuse!("the file is damaged: an entry of {:?} belongs to another graph", g.name);
                }
                match events.iter().find(|x| x.id == e.id) {
                    Some(same) if *same == e => {}
                    Some(_) => refuse!("an entry of {:?} differs from the one here with the same id; nothing was brought in", g.name),
                    None => events.push(e),
                }
            }
            if events.len() > before {
                replayed.push(Track::replay(&events)?);
                added.extend(events.drain(before..));
            }
        }
        for t in &bundle.templates {
            self.keep_template(t)?;
        }
        let tx = self.db.transaction()?;
        for e in &added {
            insert(&tx, e)?;
        }
        for t in &replayed {
            tables::write(&tx, t, &self.templates)?;
        }
        tx.commit()?;
        replayed.into_iter().for_each(|t| self.keep(t));
        Ok(added.len())
    }
}

fn sort(tracks: &mut [Track]) {
    tracks.sort_by_key(|t| std::cmp::Reverse((t.started, t.id)));
}

fn insert(db: &Connection, e: &Event) -> Result<()> {
    let body = serde_json::to_value(e)?;
    let action = body["action"].as_str().unwrap_or_default().to_string();
    db.execute(
        "INSERT INTO events (id, track, date, by, action, recorded, origin, body) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            e.id.to_string(),
            e.track.to_string(),
            e.date.to_string(),
            e.by,
            action,
            e.recorded.to_rfc3339(),
            e.origin.to_string(),
            body.to_string()
        ],
    )?;
    Ok(())
}

fn migrate(db: &mut Connection, path: &Path, steps: &[&str]) -> Result<()> {
    let at: usize = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if at > steps.len() {
        refuse!("{} was written by a newer labtrack: update this one to open it", path.display());
    }
    if at == steps.len() {
        return Ok(());
    }
    if at > 0 {
        let dir = path.with_file_name("backups");
        std::fs::create_dir_all(&dir)?;
        let copy = dir.join(format!("labtrack_schema{at}_{}.db", Local::now().format("%Y-%m-%d_%H%M%S")));
        db.backup("main", &copy, None)?;
    }
    let tx = db.transaction()?;
    for step in &steps[at..] {
        tx.execute_batch(step)?;
    }
    tx.pragma_update(None, "user_version", steps.len())?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_file_is_copied_then_upgraded_and_a_newer_one_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("t.db");
        let mut db = Connection::open(&path).unwrap();
        let v1 = ["CREATE TABLE a (x)"];
        let v2 = ["CREATE TABLE a (x)", "ALTER TABLE a ADD y"];
        migrate(&mut db, &path, &v1).unwrap();
        assert!(!tmp.path().join("backups").exists());
        db.execute("INSERT INTO a VALUES (7)", []).unwrap();
        migrate(&mut db, &path, &v2).unwrap();
        db.execute("INSERT INTO a (x, y) VALUES (1, 2)", []).unwrap();
        let copy = std::fs::read_dir(tmp.path().join("backups")).unwrap().next().unwrap().unwrap().path();
        let old: i64 = Connection::open(copy).unwrap().query_row("SELECT x FROM a", [], |r| r.get(0)).unwrap();
        assert_eq!(old, 7);
        assert!(migrate(&mut db, &path, &v1).unwrap_err().to_string().contains("newer labtrack"));
    }
}
