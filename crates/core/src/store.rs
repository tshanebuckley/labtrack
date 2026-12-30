//! The database: one SQLite file. Events are only ever added (the database itself refuses to change or
//! delete one); how things are is worked out from them when the file is opened.
//!
//! Opening compares the file's schema with this program's: the same, go on; older, copy the file to
//! `backups/` and bring it up to date; newer, refuse (an older labtrack must not write to it).
//! To change the schema, add a step to `MIGRATIONS`; never change one that was released.

use crate::event::{Action, Draft, Event};
use crate::library::{Library, TrackKind};
use crate::upstream::{Sent, Upstream};
use crate::{Result, error::refuse, state::Track, tables};
use chrono::Offset;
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
    "
    -- 5 (labtrack 0.13): what has been written down here but not yet taken by the lab's server.
    -- An entry is put here before it is sent and taken out once the server has it, so a connection
    -- that dies in the middle of a save loses nothing: the entry is on the disk either way, and
    -- what is left over is exactly what still has to go.
    CREATE TABLE waiting (
        event TEXT PRIMARY KEY,       -- the entry's id
        track TEXT NOT NULL,          -- its graph, so they can go in the order they were made
        body  TEXT NOT NULL,          -- the whole entry, exactly as the server will be given it
        made  TEXT NOT NULL           -- when it was written down here
    ) WITHOUT ROWID;
    CREATE INDEX waiting_track ON waiting (track);
",
];

pub struct Store {
    db: Connection,
    path: PathBuf,
    /// This database's own id, on every event recorded here.
    pub origin: Uuid,
    tracks: Vec<Track>,
    templates: Vec<TrackKind>,
    /// The lab's server, when there is one. Without it labtrack is what it always was.
    upstream: Option<Box<dyn Upstream>>,
    /// How far this machine's clock is from the server's. Nothing, until a server says otherwise.
    skew: chrono::Duration,
    /// Who holds which graph, as last asked, and when it was asked. Asking is a trip to the server,
    /// and this is read while drawing, so it is remembered for a while rather than asked each time.
    holders: std::collections::HashMap<Uuid, (Option<crate::lease::Lease>, std::time::Instant)>,
    /// What this run of labtrack has recorded, oldest first: what undo reaches for.
    ///
    /// Only this session's, on purpose. An undo that silently takes back something from three weeks
    /// ago, because it happened to be the newest entry in a graph somebody else was working in, is
    /// not an undo — it is a trap on a keyboard shortcut.
    mine: Vec<(Uuid, Uuid)>,
}

/// One instant, as it reads where that offset applies.
///
/// Its own function so the awkward case can be tested without waiting for an evening: an instant
/// just after midnight in UTC is still yesterday for anybody west of it, and that is the day the
/// entry belongs to.
fn here(instant: chrono::DateTime<Utc>, offset: chrono::FixedOffset) -> chrono::DateTime<chrono::FixedOffset> {
    instant.with_timezone(&offset)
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
        let store = Store {
            db,
            path: path.into(),
            origin,
            tracks,
            templates,
            upstream: None,
            skew: chrono::Duration::zero(),
            holders: Default::default(),
            mine: vec![],
        };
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
                // Counting something again makes another node under the same code on purpose: the
                // dish has not changed and its label is still right. Two of those are one sample,
                // told apart by when each was made, so they are not the clash this looks for —
                // which is two computers giving one code to two different samples.
                let a_recount = n.from.iter().any(|s| t.node(s.target.node).is_some_and(|was| was.code == n.code));
                if !a_recount {
                    by_code.entry(&n.code).or_default().push((t.id, n.id));
                }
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
    /// Forget one, so whatever answers it next does so from further down.
    pub fn forget(&self, key: &str) -> Result<()> {
        self.db.execute("DELETE FROM meta WHERE key = ?1", [key])?;
        Ok(())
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

    /// What the lab fills in by default, kept from the last time the server was reachable.
    ///
    /// Kept rather than asked for each time, so that a laptop away from the lab goes on filling in
    /// the same fields it did yesterday. A field is a question, and the answer to "which
    /// microscope" does not change because the network did.
    pub fn group_defaults(&self) -> std::collections::BTreeMap<String, String> {
        self.get("group_defaults").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Set one of the lab's defaults, for everybody, and keep the new answer here too.
    ///
    /// An empty value takes it away, so a field goes back to whatever the module file suggests.
    pub fn set_group_default(&mut self, condition: &str, field: &str, value: &str) -> Result<bool> {
        let key = format!("{condition}.{field}");
        let Some(up) = self.upstream.as_mut() else { return Ok(false) };
        if !up.set_default(&key, value.trim()) {
            return Ok(false);
        }
        self.learn_defaults()
    }

    /// Ask the server what the lab fills in, and keep the answer. Quiet when it cannot be reached.
    pub fn learn_defaults(&mut self) -> Result<bool> {
        let Some(up) = self.upstream.as_mut() else { return Ok(false) };
        let Some(theirs) = up.defaults() else { return Ok(false) };
        self.set("group_defaults", &serde_json::to_string(&theirs)?)?;
        Ok(true)
    }

    /// What a field should start as: this person's own answer, else the lab's, else nothing.
    ///
    /// What labtrack itself suggests is not here. That lives in the module file beside the field it
    /// belongs to, and is the last thing tried, by whoever draws the form.
    pub fn default_for(&self, condition: &str, field: &str) -> Option<String> {
        let key = format!("{condition}.{field}");
        self.get(&format!("default.{key}")).or_else(|| self.group_defaults().get(&key).cloned()).filter(|v| !v.is_empty())
    }

    /// Keep this person's own answer to one field, or drop it to fall back to the lab's.
    pub fn keep_default(&mut self, condition: &str, field: &str, value: &str) -> Result<()> {
        let key = format!("default.{condition}.{field}");
        match value.trim().is_empty() {
            true => self.forget(&key),
            false => self.set(&key, value.trim()),
        }
    }

    /// Record one entry, or refuse it with nothing changed.
    pub fn record(&mut self, draft: Draft) -> Result<Uuid> {
        if draft.by.trim().is_empty() {
            refuse!("Initials are missing");
        }
        if draft.at > self.now() {
            refuse!("{} is in the future", draft.at.format("%Y-%m-%d %H:%M"));
        }
        let event = Event {
            id: Uuid::now_v7(),
            track: draft.track,
            date: draft.at.date_naive(),
            at: Some(draft.at),
            by: crate::event::initials(&draft.by),
            // Taken from the settings here rather than carried through every form: there is one
            // person at this laptop, and threading it through each dialog would mean the one
            // dialog nobody updated writes entries with no name on them.
            by_name: self.get("name").unwrap_or_default().trim().into(),
            note: draft.note.trim().into(),
            recorded: self.now(),
            origin: self.origin,
            plan: draft.plan,
            action: draft.action,
        };
        let id = event.id;
        let takeable = !matches!(event.action, Action::Voided { .. });
        let track = event.track;
        self.add(track, vec![event])?;
        // A correction is not itself something to take back: undoing an undo is redo, which is a
        // different thing and is not this.
        if takeable {
            self.mine.push((track, id));
        }
        Ok(id)
    }

    /// The newest thing this session recorded that can still be taken back.
    ///
    /// Walks back past anything already corrected, so pressing undo twice takes back two entries
    /// rather than meeting the same refusal twice.
    pub fn last_of_mine(&self) -> Option<(Uuid, Uuid)> {
        self.mine.iter().rev().copied().find(|(track, event)| match self.track(*track) {
            Some(t) => match t.events.iter().find(|e| e.id == *event) {
                // Starting a graph is not something undo offers to take back: it is refused, and a
                // button that is there to be refused is worse than no button.
                Some(e) => !t.voided.contains_key(event) && !matches!(e.action, Action::TrackStarted { .. }),
                None => false,
            },
            None => false,
        })
    }

    /// Take back the newest thing this session recorded.
    ///
    /// The reason is written for them. Everywhere else a correction has to say why, because
    /// somebody reading the record in a year needs to know; here the answer is that it was taken
    /// back moments after it was made, and saying so is more honest than an empty box.
    pub fn take_back(&mut self, by: &str) -> Result<Option<Uuid>> {
        let Some((track, event)) = self.last_of_mine() else { return Ok(None) };
        self.void(track, event, by, "Taken back")?;
        self.mine.retain(|(_, e)| *e != event);
        Ok(Some(event))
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
        let draft = Draft { track, at: self.now_here(), by: by.into(), note: why.into(), plan: None, action: Action::Voided { event } };
        self.record(draft)
            .map_err(|e| crate::Error::Rule(format!("It can't be taken back: {e}. If later entries depend on it, take those back first.")))
    }

    /// Add events to one graph: all or none.
    pub(crate) fn add(&mut self, track: Uuid, new: Vec<Event>) -> Result<()> {
        self.write(track, new, true)
    }

    /// `tell_server` is false only when the server is already known to have these: finishing a save
    /// it took but never got to acknowledge. Sending them again would do no harm, since an entry
    /// carries its own id, but it would be work done twice for nothing.
    fn write(&mut self, track: Uuid, new: Vec<Event>, tell_server: bool) -> Result<()> {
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
        // Written down as waiting before it is sent, so that a save cut in half by a closing lid
        // leaves the entry on the disk and the work still to do plain to see.
        // A graph being started here is checked out here: there was nothing to check out before.
        // Starting a graph here holds it; writing to one holds it again, further out, so it does
        // not lapse under the person doing the work.
        let until = self.quiet().until(self.now().fixed_offset(), &step_of(&new)).to_utc();
        if let Some(up) = self.upstream.as_mut().filter(|_| tell_server)
            && let Sent::Refused(why) = up.hold(track, until)
        {
            refuse!("{why}");
        }
        if tell_server && self.upstream.is_some() {
            let tx = self.db.transaction()?;
            for e in &new {
                wait(&tx, e)?;
            }
            tx.commit()?;
        }
        let sent = match (&mut self.upstream, tell_server) {
            (Some(up), true) => up.append(&new),
            _ => Sent::Taken,
        };
        if let Sent::Refused(why) = sent {
            // The server understood and said no. Then this is not written down here either: a
            // record of something the person was not allowed to do is worse than no record.
            let tx = self.db.transaction()?;
            for e in &new {
                tx.execute("DELETE FROM waiting WHERE event = ?1", [e.id.to_string()])?;
            }
            tx.commit()?;
            refuse!("{why}");
        }
        let tx = self.db.transaction()?;
        for e in &new {
            insert(&tx, e)?;
            if sent == Sent::Taken {
                tx.execute("DELETE FROM waiting WHERE event = ?1", [e.id.to_string()])?;
            }
        }
        tables::write(&tx, &replayed, &self.templates)?;
        tx.commit()?;
        self.keep(replayed);
        Ok(())
    }

    /// Entries written here that the server has not taken yet, oldest first.
    pub fn waiting(&self) -> Result<Vec<Event>> {
        let mut q = self.db.prepare("SELECT body FROM waiting ORDER BY made, event")?;
        let rows = q.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|b| Ok(serde_json::from_str(&b?)?)).collect()
    }

    /// Hand the server everything still waiting.
    ///
    /// This is what finishes a save that the network interrupted, and what a laptop does when it
    /// comes back from the tissue culture room. An entry the server already has is taken again
    /// without complaint, so a save that got through and was never acknowledged settles itself.
    pub fn push(&mut self) -> Result<usize> {
        let waiting = self.waiting()?;
        if waiting.is_empty() || self.upstream.is_none() {
            return Ok(0);
        }
        let mut done = 0;
        for event in waiting {
            // A graph the server has never heard of is checked out by the act of sending it up,
            // exactly as starting one here checks it out.
            let until = self.quiet().until(self.now().fixed_offset(), &step_of(std::slice::from_ref(&event))).to_utc();
            if let Some(up) = &mut self.upstream
                && let Sent::Refused(why) = up.hold(event.track, until)
            {
                refuse!("{why}");
            }
            let sent = match &mut self.upstream {
                Some(up) => up.append(std::slice::from_ref(&event)),
                None => break,
            };
            match sent {
                Sent::Taken => {
                    // It may never have been written down here, if the lid shut between the two.
                    if self.track(event.track).is_none_or(|t| !t.events.iter().any(|e| e.id == event.id)) {
                        self.write(event.track, vec![event.clone()], false)?;
                    }
                    self.db.execute("DELETE FROM waiting WHERE event = ?1", [event.id.to_string()])?;
                    done += 1;
                }
                // No use trying the rest: they are all going to the same place.
                Sent::OutOfReach(_) => break,
                Sent::Refused(why) => refuse!("{why}"),
            }
        }
        Ok(done)
    }

    /// Put every entry already here on the list of what the server is owed.
    ///
    /// For a lab that worked on its own and has now got a server: those graphs are real work, and
    /// the server has never heard of them. Pushing afterwards sends them up, oldest first, so the
    /// graphs arrive in the order they were made and each is checked out to whoever is sending.
    pub fn send_everything(&mut self) -> Result<usize> {
        let all: Vec<Event> = self.tracks.iter().flat_map(|t| t.events.iter().cloned()).collect();
        let tx = self.db.transaction()?;
        for e in &all {
            wait(&tx, e)?;
        }
        tx.commit()?;
        Ok(all.len())
    }

    /// Give the store a server to write to, or take it away.
    ///
    /// The server is asked the time as it arrives, and how far out this machine is kept, so that
    /// every entry afterwards is stamped by the lab's clock rather than this one's. A laptop whose
    /// clock is a day out would otherwise file a day's work on the wrong day, and nothing in the
    /// record would say so.
    pub fn serves(&mut self, upstream: Option<Box<dyn Upstream>>) {
        self.upstream = upstream;
        self.holders.clear();
        self.skew = match self.upstream.as_mut().and_then(|up| up.now()) {
            Some(theirs) => theirs - Utc::now(),
            None => chrono::Duration::zero(),
        };
    }

    /// How long a lease lasts untouched, by step: the lab's own times where it has set them.
    pub fn quiet(&self) -> crate::lease::Quiet {
        self.get("quiet").and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    /// Hold a graph a while longer, because somebody is working on it without writing anything
    /// down yet: counting a plate by eye takes an hour and makes no entry until the end.
    pub fn hold(&mut self, track: Uuid, step: &str) -> Result<()> {
        let until = self.quiet().until(self.now().fixed_offset(), step).to_utc();
        match self.upstream.as_mut().map(|up| up.hold(track, until)) {
            Some(Sent::Refused(why)) => refuse!("{why}"),
            _ => Ok(()),
        }
    }

    /// Who holds a graph, as the server last said. Asked again at most every half minute, because
    /// this is read while the window is drawing.
    pub fn held_by(&mut self, track: Uuid) -> Option<crate::lease::Lease> {
        self.upstream.as_ref()?;
        let fresh = self.holders.get(&track).is_some_and(|(_, when)| when.elapsed() < std::time::Duration::from_secs(30));
        if !fresh {
            let asked = self.upstream.as_mut().and_then(|up| up.held_by(track));
            self.holders.insert(track, (asked, std::time::Instant::now()));
        }
        self.holders.get(&track).and_then(|(who, _)| who.clone())
    }

    /// Forget who held what, so the next asking is a real one.
    pub fn forget_holders(&mut self) {
        self.holders.clear();
    }

    /// The time, in UTC, by the lab's clock where there is one.
    pub fn now(&self) -> chrono::DateTime<Utc> {
        Utc::now() + self.skew
    }

    /// Now, written the way somebody standing here would write it.
    ///
    /// `now()` is the lab's instant in UTC, and calling `.fixed_offset()` on it does not convert
    /// anything: it keeps +00:00. An entry's day is taken from whatever offset its time carries, so
    /// a correction made at ten in the evening in New York was being filed on tomorrow's date while
    /// the entry it corrected sat on today's. Found by taking back a note and reading the dates.
    pub fn now_here(&self) -> chrono::DateTime<chrono::FixedOffset> {
        here(self.now(), chrono::Local::now().offset().fix())
    }

    /// How far this machine's clock is from the lab's, for saying so where it matters.
    pub fn clock_is_out_by(&self) -> chrono::Duration {
        self.skew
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

/// Write an entry down as still owed to the server. Twice is no error: a save tried again is the
/// ordinary case, not a mistake.
/// Which step a batch of entries is about, for how long its lease should last. The first that
/// names one wins; most batches are about one thing.
fn step_of(events: &[Event]) -> String {
    events
        .iter()
        .find_map(|e| match &e.action {
            Action::Derived { nodes, .. } => nodes.first().map(|n| n.kind.clone()),
            Action::TrackStarted { kind, .. } => Some(kind.clone()),
            Action::Analysed { .. } => Some("qpcr".into()),
            _ => None,
        })
        .unwrap_or_default()
}

fn wait(db: &Connection, e: &Event) -> Result<()> {
    db.execute(
        "INSERT OR IGNORE INTO waiting (event, track, body, made) VALUES (?1, ?2, ?3, ?4)",
        params![e.id.to_string(), e.track.to_string(), serde_json::to_string(e)?, Utc::now().to_rfc3339()],
    )?;
    Ok(())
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

#[cfg(test)]
mod handing_over {
    use super::*;
    use crate::library::Library;
    use crate::make::{self, Entry, NewVessel, Start};
    use std::sync::{Arc, Mutex};

    /// A server that takes, is away, or says no, as the test asks, and remembers what reached it.
    #[derive(Clone)]
    struct Stand {
        how: Arc<Mutex<Sent>>,
        got: Arc<Mutex<Vec<Uuid>>>,
        /// What the server says the time is, if it is asked.
        clock: Arc<Mutex<Option<chrono::DateTime<Utc>>>>,
        /// When the graph it holds would lapse, as last asked.
        held: Arc<Mutex<Option<chrono::DateTime<Utc>>>>,
        /// What the lab fills in by default.
        defaults: Arc<Mutex<std::collections::BTreeMap<String, String>>>,
    }
    impl Stand {
        fn new() -> Self {
            Self {
                how: Arc::new(Mutex::new(Sent::Taken)),
                got: Arc::new(Mutex::new(vec![])),
                clock: Arc::new(Mutex::new(None)),
                held: Arc::new(Mutex::new(None)),
                defaults: Arc::new(Mutex::new(Default::default())),
            }
        }
        fn set(&self, how: Sent) {
            *self.how.lock().unwrap() = how;
        }
        fn got(&self) -> Vec<Uuid> {
            self.got.lock().unwrap().clone()
        }
        fn fills_in(&self, key: &str, value: &str) {
            self.defaults.lock().unwrap().insert(key.into(), value.into());
        }
    }
    impl Upstream for Stand {
        fn now(&mut self) -> Option<chrono::DateTime<Utc>> {
            *self.clock.lock().unwrap()
        }
        fn held_by(&mut self, track: Uuid) -> Option<crate::lease::Lease> {
            self.held.lock().unwrap().map(|until| crate::lease::Lease {
                track,
                holder: "SB".into(),
                computer: "bench-1".into(),
                taken: until.fixed_offset(),
                until: until.fixed_offset(),
            })
        }
        fn defaults(&mut self) -> Option<std::collections::BTreeMap<String, String>> {
            Some(self.defaults.lock().unwrap().clone())
        }

        fn set_default(&mut self, key: &str, value: &str) -> bool {
            self.defaults.lock().unwrap().insert(key.into(), value.into());
            true
        }

        fn hold(&mut self, _track: Uuid, until: chrono::DateTime<Utc>) -> Sent {
            *self.held.lock().unwrap() = Some(until);
            self.how.lock().unwrap().clone()
        }
        fn append(&mut self, events: &[Event]) -> Sent {
            let how = self.how.lock().unwrap().clone();
            if how == Sent::Taken {
                let mut got = self.got.lock().unwrap();
                for id in events.iter().map(|e| e.id) {
                    if !got.contains(&id) {
                        got.push(id);
                    }
                }
            }
            how
        }
    }

    fn lab() -> (tempfile::TempDir, Store, Library, Stand) {
        let tmp = tempfile::tempdir().unwrap();
        let mut store = Store::open(&tmp.path().join("t.db")).unwrap();
        let stand = Stand::new();
        store.serves(Some(Box::new(stand.clone())));
        (tmp, store, Library::built_in(), stand)
    }
    fn entry() -> Entry {
        // Now, not a time of day: a fixed one is in the future wherever the clock has not reached it,
        // and the store rightly refuses entries from the future.
        Entry { at: chrono::Local::now().fixed_offset(), by: "SB".into(), ..Default::default() }
    }
    fn a_graph(s: &mut Store, lib: &Library) -> Uuid {
        let about = [("cell_line".to_string(), serde_json::json!({"value": "H9"}).as_object().unwrap().clone())].into();
        let flask = NewVessel { vessel: "flask_t75".into(), count: Some(1), ..Default::default() };
        make::start(s, lib, entry(), Start { kind: "culture".into(), name: "C".into(), day: None, about, vessels: vec![flask] }).unwrap()
    }

    /// An entry carries who wrote it, in full, taken from the settings as it is recorded.
    #[test]
    fn an_entry_says_who_wrote_it() {
        let (_tmp, mut s, lib, _stand) = lab();
        s.set("name", "Shane Buckley").unwrap();
        let t = a_graph(&mut s, &lib);
        let draft = Draft {
            track: t,
            at: chrono::Local::now().fixed_offset(),
            by: "sb".into(),
            note: String::new(),
            plan: None,
            action: Action::Noted { targets: vec![] },
        };
        let id = s.record(draft).unwrap();
        let wrote = s.track(t).unwrap().events.iter().find(|e| e.id == id).unwrap().clone();
        assert_eq!((wrote.by.as_str(), wrote.by_name.as_str()), ("SB", "Shane Buckley"));
    }

    /// An action with a name of its own and the person's name both survive a round trip.
    ///
    /// The action is flattened into the same object as the entry, so a field called `name` on both
    /// would share one key: the condition's name would come back as the person's, or the entry
    /// would refuse to load. This is why the person's is `by_name`.
    #[test]
    fn a_condition_s_name_and_the_person_s_name_do_not_collide() {
        let event = Event {
            id: Uuid::now_v7(),
            track: Uuid::now_v7(),
            date: chrono::Local::now().date_naive(),
            at: None,
            by: "SB".into(),
            by_name: "Shane Buckley".into(),
            note: String::new(),
            recorded: Utc::now(),
            origin: Uuid::now_v7(),
            plan: None,
            action: Action::Applied {
                condition: "medium".into(),
                name: "DMEM + 10% FBS".into(),
                record: Default::default(),
                text: String::new(),
                detail: String::new(),
                replaces: true,
                stain: false,
                targets: vec![],
            },
        };
        let written = serde_json::to_string(&event).unwrap();
        let read: Event = serde_json::from_str(&written).expect("it reads back");
        assert_eq!(read.by_name, "Shane Buckley", "the person's name is the person's");
        match read.action {
            Action::Applied { name, .. } => assert_eq!(name, "DMEM + 10% FBS", "and the medium's is the medium's"),
            other => panic!("came back as something else: {other:?}"),
        }
    }

    /// An entry written before names existed still loads.
    ///
    /// Adding a field without a default is how the store was once made unreadable — "not readable:
    /// missing field" on every graph, from one line. Every lab's entries predate this field, so
    /// this is the test that says so rather than a comment hoping somebody reads it.
    #[test]
    fn entries_written_before_names_existed_still_load() {
        // The shape as it is actually written to disk: the action is flattened and tagged, so its
        // own keys sit beside the entry's. Taken from what the serialiser produces, not written by
        // hand — guessing it is how the first version of this test failed.
        let old = r#"{
            "id": "0193d1e0-0000-7000-8000-000000000001",
            "track": "0193d1e0-0000-7000-8000-000000000002",
            "date": "2026-06-01",
            "by": "SB",
            "recorded": "2026-06-01T09:00:00Z",
            "origin": "0193d1e0-0000-7000-8000-000000000003",
            "action": "noted",
            "targets": []
        }"#;
        let event: Event = serde_json::from_str(old).expect("an entry from before this field still reads");
        assert_eq!(event.by, "SB");
        assert_eq!(event.by_name, "", "with no name, rather than refusing to load");
    }

    /// A person's own answer wins over the lab's, and the lab's outlasts the network.
    #[test]
    fn what_a_field_starts_as() {
        let (_tmp, mut s, _lib, stand) = lab();
        stand.fills_in("imaging.microscope", "Zeiss LSM 980");
        stand.fills_in("imaging.files", "\\\\store\\imaging");

        assert!(s.learn_defaults().unwrap(), "the lab's answers come down when the server is there");
        assert_eq!(s.default_for("imaging", "microscope").as_deref(), Some("Zeiss LSM 980"));

        // Somebody who uses the other microscope says so, for themselves only.
        s.keep_default("imaging", "microscope", "Leica SP8").unwrap();
        assert_eq!(s.default_for("imaging", "microscope").as_deref(), Some("Leica SP8"), "their own answer wins");
        assert_eq!(s.default_for("imaging", "files").as_deref(), Some("\\\\store\\imaging"), "the rest is still the lab's");

        // The network goes. What the lab fills in is still known, because a microscope does not
        // move when a cable does.
        s.serves(None);
        assert!(!s.learn_defaults().unwrap(), "nothing to ask");
        assert_eq!(s.default_for("imaging", "files").as_deref(), Some("\\\\store\\imaging"));

        // And a person can go back to whatever the lab says.
        s.keep_default("imaging", "microscope", "  ").unwrap();
        assert_eq!(s.default_for("imaging", "microscope").as_deref(), Some("Zeiss LSM 980"));
        assert_eq!(s.default_for("imaging", "nothing_set_here"), None);
    }

    /// An entry belongs to the day it was made where it was made, not the day it was in UTC.
    ///
    /// Taking a note back at ten in the evening in New York filed the correction on tomorrow's
    /// date while the note itself sat on today's, because the correction's time carried +00:00 and
    /// an entry's day comes from whatever offset its time has. Tested at an instant rather than at
    /// whatever time the suite happens to run, so it fails wherever it is run from.
    #[test]
    fn an_entry_belongs_to_the_day_it_was_made_in() {
        let just_after_midnight_utc = "2026-12-30T01:25:00Z".parse::<chrono::DateTime<Utc>>().unwrap();
        let new_york = chrono::FixedOffset::west_opt(5 * 3600).unwrap();

        let written = here(just_after_midnight_utc, new_york);
        assert_eq!(written.date_naive().to_string(), "2026-12-29", "still the 29th for whoever wrote it");
        assert_eq!(written.format("%H:%M").to_string(), "20:25");
        assert_eq!(written.to_utc(), just_after_midnight_utc, "the same moment, said differently");

        // What the bug did: keeping UTC's own offset puts it on the next day.
        assert_eq!(just_after_midnight_utc.fixed_offset().date_naive().to_string(), "2026-12-30");
    }

    /// Counting again makes a node of its own, at the moment it was counted.
    ///
    /// The code stays the same, because the dish on the bench does. The one counted before is over
    /// without being discarded: nothing was thrown away, it was looked at again. And two of them
    /// under one code are not the clash the duplicate check looks for, which is two computers
    /// giving one code to two different samples.
    #[test]
    fn counting_again_makes_a_node_at_that_moment() {
        let (_tmp, mut s, lib, _stand) = lab();
        // An organoid graph, because counting is what those do: a flask culture counts nothing, so
        // there would be nothing to count again.
        let about = [
            ("organoid_type".to_string(), serde_json::json!({"value": "Cortical"}).as_object().unwrap().clone()),
            ("cell_line".to_string(), serde_json::json!({"value": "H9"}).as_object().unwrap().clone()),
        ]
        .into();
        let dish = NewVessel { vessel: "dish_10cm".into(), count: Some(24), ..Default::default() };
        let t = make::start(
            &mut s,
            &lib,
            entry(),
            Start { kind: "organoid".into(), name: "O".into(), day: Some(55), about, vessels: vec![dish] },
        )
        .unwrap();
        let was = s.track(t).unwrap().nodes.first().unwrap().clone();
        let target = crate::event::Target { node: was.id, well: None };

        make::count_again(&mut s, t, entry(), &target, 17).unwrap();

        let track = s.track(t).unwrap();
        let now: Vec<_> = track.nodes.iter().filter(|n| n.code == was.code).collect();
        assert_eq!(now.len(), 2, "the one counted, and what it is now");
        let newest = now.iter().max_by_key(|n| n.created).unwrap();
        assert_eq!(newest.spot(None).and_then(|s| s.count), Some(17), "carrying the number counted");
        assert!(newest.id != was.id, "a node of its own");
        assert_eq!(newest.code, was.code, "under the same code, because the dish has not changed");

        let before = track.node(was.id).unwrap();
        assert!(!before.active(), "what was counted before is over");
        let how = before.spot(None).and_then(|s| s.ended.clone());
        assert!(how.is_some_and(|e| !e.discarded), "over, not thrown away");

        assert!(s.duplicates().is_empty(), "two of them under one code is not a clash");
    }

    /// Undo takes back the last thing this session recorded, and then the one before.
    #[test]
    fn the_last_thing_recorded_can_be_taken_back() {
        let (_tmp, mut s, lib, _stand) = lab();
        let t = a_graph(&mut s, &lib);
        let note = |s: &mut Store, what: &str| {
            s.record(Draft {
                track: t,
                at: chrono::Local::now().fixed_offset(),
                by: "SB".into(),
                note: what.into(),
                plan: None,
                action: Action::Noted { targets: vec![] },
            })
            .unwrap()
        };
        let first = note(&mut s, "one");
        let second = note(&mut s, "two");

        assert_eq!(s.take_back("SB").unwrap(), Some(second), "the newest goes first");
        assert!(s.track(t).unwrap().voided.contains_key(&second));
        assert_eq!(s.take_back("SB").unwrap(), Some(first), "then the one before it");

        // Starting the graph was recorded by this session too, but undo does not offer to take
        // that back: it would be refused, and a button that exists to be refused is worse than
        // no button.
        assert_eq!(s.take_back("SB").unwrap(), None, "undo stops at the start of the graph");
    }

    /// Undoing is not itself undone by pressing undo again.
    ///
    /// A correction is an entry like any other, so without care the second press would take back
    /// the first press and the two would cancel each other for ever.
    #[test]
    fn an_undo_is_not_something_undo_takes_back() {
        let (_tmp, mut s, lib, _stand) = lab();
        let t = a_graph(&mut s, &lib);
        let only = s
            .record(Draft {
                track: t,
                at: chrono::Local::now().fixed_offset(),
                by: "SB".into(),
                note: "one".into(),
                plan: None,
                action: Action::Noted { targets: vec![] },
            })
            .unwrap();
        assert_eq!(s.take_back("SB").unwrap(), Some(only));
        assert_eq!(s.take_back("SB").unwrap(), None, "the correction itself is not on the pile");
    }

    /// Initials are kept in capitals however they were typed.
    ///
    /// Through the one place an entry becomes an event, so this covers every form and every
    /// correction rather than the one dialog somebody remembered to change.
    #[test]
    fn initials_are_kept_in_capitals() {
        let (_tmp, mut s, lib, _stand) = lab();
        let t = a_graph(&mut s, &lib);
        let draft = Draft {
            track: t,
            at: chrono::Local::now().fixed_offset(),
            by: "  sb ".into(),
            note: String::new(),
            plan: None,
            action: Action::Noted { targets: vec![] },
        };
        let id = s.record(draft).unwrap();
        let kept = s.track(t).unwrap().events.iter().find(|e| e.id == id).unwrap().by.clone();
        assert_eq!(kept, "SB", "typed in lower case, kept in capitals and trimmed");
    }

    /// A laptop whose clock is wrong would otherwise file a day's work on the wrong day, and
    /// nothing in the record would say so.
    #[test]
    fn entries_are_stamped_by_the_lab_s_clock_not_this_one_s() {
        let (_tmp, mut s, lib, stand) = lab();
        // This machine is an hour and a half behind the lab.
        let ahead = Utc::now() + chrono::Duration::minutes(90);
        *stand.clock.lock().unwrap() = Some(ahead);
        s.serves(Some(Box::new(stand.clone())));

        let out_by = s.clock_is_out_by().num_minutes();
        assert!((89..=91).contains(&out_by), "it noticed how far out this machine is: {out_by} minutes");

        let t = a_graph(&mut s, &lib);
        let stamped = s.track(t).unwrap().events[0].recorded;
        assert!(stamped > Utc::now() + chrono::Duration::minutes(85), "the entry is stamped by the lab's clock: {stamped}");

        // And with no server there is nothing better than this machine's own clock.
        s.serves(None);
        assert_eq!(s.clock_is_out_by(), chrono::Duration::zero());
    }

    #[test]
    fn an_entry_the_server_takes_leaves_nothing_waiting() {
        let (_tmp, mut s, lib, stand) = lab();
        let t = a_graph(&mut s, &lib);
        assert_eq!(s.waiting().unwrap().len(), 0, "the server took it, so nothing is owed");
        assert_eq!(stand.got().len(), s.track(t).unwrap().events.len(), "and it got every entry");
    }

    #[test]
    fn a_server_out_of_reach_keeps_the_work_and_the_entry() {
        let (_tmp, mut s, lib, stand) = lab();
        stand.set(Sent::OutOfReach("no network".into()));
        let t = a_graph(&mut s, &lib);
        // The person carries on: the entry is here, and what is owed is plain.
        assert!(s.track(t).is_some(), "the graph was started even with the server away");
        assert_eq!(s.waiting().unwrap().len(), s.track(t).unwrap().events.len(), "all of it is still owed");
        assert!(stand.got().is_empty());

        // Back in range, and it settles itself.
        stand.set(Sent::Taken);
        let sent = s.push().unwrap();
        assert_eq!(sent, s.track(t).unwrap().events.len());
        assert!(s.waiting().unwrap().is_empty(), "nothing is owed now");
        assert_eq!(stand.got().len(), sent);
    }

    #[test]
    fn what_the_server_refuses_is_not_written_down_here_either() {
        let (_tmp, mut s, lib, _stand) = lab();
        let t = a_graph(&mut s, &lib);
        let was = s.track(t).unwrap().events.len();
        _stand.set(Sent::Refused("LD has this experiment checked out until 16:20".into()));

        let note = Entry { note: "Looked at it".into(), ..entry() };
        let e = make::other(&mut s, t, note, Action::Noted { targets: vec![] }).unwrap_err().to_string();
        assert!(e.contains("LD has this experiment checked out"), "{e}");
        assert_eq!(s.track(t).unwrap().events.len(), was, "the graph is as it was");
        assert!(s.waiting().unwrap().is_empty(), "and nothing is owed: it was never ours to write");
    }

    #[test]
    fn a_lab_that_worked_alone_can_hand_everything_to_a_new_server() {
        // Worked alone first: no server at all, so nothing was ever owed to one.
        let tmp = tempfile::tempdir().unwrap();
        let mut s = Store::open(&tmp.path().join("t.db")).unwrap();
        let lib = Library::built_in();
        let t = a_graph(&mut s, &lib);
        let made = s.track(t).unwrap().events.len();
        assert!(s.waiting().unwrap().is_empty(), "nothing is owed when there is nobody to owe it to");

        // A server arrives, and the lab's own work goes up, graphs and all.
        let stand = Stand::new();
        s.serves(Some(Box::new(stand.clone())));
        assert_eq!(s.send_everything().unwrap(), made);
        assert_eq!(s.push().unwrap(), made);
        assert!(s.waiting().unwrap().is_empty(), "and nothing is left owed");
        assert_eq!(stand.got().len(), made, "the server has all of it");
        assert_eq!(s.track(t).unwrap().events.len(), made, "and the graph is unchanged");
    }

    #[test]
    fn a_save_cut_in_half_is_finished_by_the_next_push() {
        let (_tmp, mut s, lib, stand) = lab();
        let t = a_graph(&mut s, &lib);
        let was = s.track(t).unwrap().events.len();

        // The lid shut between writing the entry down as owed and writing it into the graph: this
        // is the state the disk is left in, and all that is known about it.
        let lost = Event {
            id: Uuid::now_v7(),
            track: t,
            date: chrono::Local::now().date_naive(),
            at: Some(entry().at),
            by: "SB".into(),
            by_name: String::new(),
            note: String::new(),
            recorded: Utc::now(),
            origin: s.origin,
            plan: None,
            action: Action::Noted { targets: vec![] },
        };
        wait(s.db(), &lost).unwrap();
        assert_eq!(s.waiting().unwrap().len(), 1);
        assert!(!s.track(t).unwrap().events.iter().any(|e| e.id == lost.id), "it never reached the graph");

        assert_eq!(s.push().unwrap(), 1);
        assert!(s.track(t).unwrap().events.iter().any(|e| e.id == lost.id), "now it is in the graph");
        assert!(s.waiting().unwrap().is_empty());
        assert!(stand.got().contains(&lost.id), "and the server has it");
        assert_eq!(s.track(t).unwrap().events.len(), was + 1);
    }
}
