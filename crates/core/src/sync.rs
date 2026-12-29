//! Graphs, modules and templates exchanged with repositories on GitHub (labdomain's `github`, `data`, `files`).
//!
//! What goes over the network (`labdomain::data::fetch` and `push`) is apart from what changes the store
//! (here), so that the app can do the first in the background:
//!
//! 1. `fetch` the repository; 2. `take_in` what is missing here; 3. `outgoing`: what is missing there; 4. `push`,
//!    and when someone else pushed in between (`Error::Moved`), again from 1.
//!
//! **Merging.** A graph is a set of entries, so merging is putting both sets together and replaying them in order
//! of time. Mostly that is all. When the story no longer holds (both computers used up the same well), nothing is
//! taken in: a `Clash` says which entries don't go together, and a person chooses whose stay. The others
//! are taken back by corrections, which are entries too: they reach every computer, and all of them end up with
//! the same graph.

use crate::event::{Action, Event};
use crate::library::{Library, TrackKind};
use crate::state::Track;
use crate::store::Store;
use crate::{Result, error::refuse, share};
use chrono::{Local, Utc};
use labdomain::data::{Computer, Data, Entry, Push, free_tag};
use labdomain::files::{Files, Last};
use labdomain::github::{Info, Role, Snapshot};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;
use uuid::Uuid;

/// A repository this computer knows. Its token isn't here: the app keeps it in the system's keychain.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Known {
    /// "owner/name"
    pub name: String,
    pub role: Role,
    pub private: bool,
    /// There is a token to save with.
    pub saves: bool,
}

pub fn repos(store: &Store) -> Vec<Known> {
    store.get("repos").and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_default()
}
pub fn data_repos(store: &Store) -> Vec<Known> {
    repos(store).into_iter().filter(|r| r.role == Role::Data).collect()
}
fn set_repos(store: &Store, all: &[Known]) -> Result<()> {
    store.set("repos", &serde_json::to_string(all)?)
}

/// Add a repository, or change what is known of it.
pub fn remember(store: &Store, info: &Info, saves: bool) -> Result<Known> {
    let Some(role) = info.role else { refuse!("{} doesn't say what it holds", info.name) };
    if role == Role::Labels {
        refuse!("{} holds LabelForge's label pages; labtrack has no use for it", info.name);
    }
    let new = Known { name: info.name.clone(), role, private: info.private, saves };
    let mut all = repos(store);
    all.retain(|r| !r.name.eq_ignore_ascii_case(&new.name));
    all.push(new.clone());
    all.sort_by_key(|r| (r.role.name(), r.name.to_lowercase()));
    set_repos(store, &all)?;
    Ok(new)
}

/// Forget a repository. What came from it stays; what it has stays there.
pub fn forget(store: &mut Store, name: &str) -> Result<()> {
    let mut all = repos(store);
    all.retain(|r| r.name != name);
    set_repos(store, &all)?;
    let mut shared = shares(store);
    shared.retain(|_, s| s.repo != name);
    set_shares(store, &shared)?;
    store.db().execute("DELETE FROM there WHERE repo = ?1", [name])?;
    Ok(())
}

/// Where a graph is pushed to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Share {
    pub repo: String,
    /// By itself, after each entry; otherwise when someone presses Push now.
    pub automatic: bool,
}

pub fn shares(store: &Store) -> BTreeMap<Uuid, Share> {
    store.get("shares").and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_default()
}
fn set_shares(store: &Store, all: &BTreeMap<Uuid, Share>) -> Result<()> {
    store.set("shares", &serde_json::to_string(all)?)
}
/// Share a graph with a repository, or (none) no longer. What was pushed stays there.
pub fn share(store: &Store, track: Uuid, to: Option<Share>) -> Result<()> {
    let mut all = shares(store);
    match to {
        Some(s) => all.insert(track, s),
        None => all.remove(&track),
    };
    set_shares(store, &all)
}

/// How many entries of a graph the repository doesn't have yet, as far as is known here.
pub fn waiting(store: &Store, repo: &str, track: Uuid) -> usize {
    let there: i64 = store
        .db()
        .query_row(
            "SELECT count(*) FROM events e JOIN there t ON t.event = e.id AND t.repo = ?1 WHERE e.track = ?2",
            [repo, &track.to_string()],
            |r| r.get(0),
        )
        .unwrap_or(0);
    store.track(track).map_or(0, |t| t.events.len()).saturating_sub(there as usize)
}

/// Entries of two computers that don't go together.
#[derive(Debug, Clone)]
pub struct Clash {
    pub track: Uuid,
    pub name: String,
    pub repo: String,
    /// What there is on GitHub and not here.
    new: Vec<Event>,
    /// All of GitHub's.
    there: Vec<Event>,
    /// Their entries that would be taken back to keep ours, in words, and why they don't fit.
    pub theirs_out: Vec<Out>,
    /// Our entries that would be taken back to keep theirs.
    pub mine_out: Vec<Out>,
}
#[derive(Debug, Clone)]
pub struct Out {
    event: Event,
    pub says: String,
    pub why: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    Mine,
    Theirs,
}

/// What was taken in.
#[derive(Debug, Default)]
pub struct Took {
    /// Graphs that weren't here before.
    pub graphs: usize,
    pub entries: usize,
    pub clashes: Vec<Clash>,
    /// Graphs that couldn't be read, and why.
    pub problems: Vec<String>,
}

/// Take in every entry that is there and not here.
pub fn take_in(store: &mut Store, repo: &str, data: &Data) -> Result<Took> {
    for t in data.templates.values() {
        // (One that this labtrack can't read is only missed when a graph needs it.)
        if let Ok(kind) = serde_json::from_value::<TrackKind>(t.clone()) {
            store.keep_template(&kind)?;
        }
    }
    let mut took = Took::default();
    for (graph, entries) in &data.entries {
        if let Err(e) = take_graph(store, repo, graph, entries, &mut took) {
            let name = graph.parse().ok().and_then(|id| store.track(id)).map_or(graph.clone(), |t| t.name.clone());
            took.problems.push(format!("{name}: {e}"));
        }
    }
    Ok(took)
}

fn take_graph(store: &mut Store, repo: &str, graph: &str, entries: &[Entry], took: &mut Took) -> Result<()> {
    let Ok(id) = graph.parse::<Uuid>() else { refuse!("not a graph of labtrack") };
    let mut there: Vec<Event> = vec![];
    for e in entries {
        match serde_json::from_value::<Event>(e.body.clone()) {
            Ok(e) if e.track == id => there.push(e),
            Ok(_) => refuse!("an entry of another graph is among its entries"),
            Err(_) => refuse!("it has an entry this labtrack can't read. Update labtrack"),
        }
    }
    there.sort_by_key(|e| e.id);
    there.dedup();
    let here = store.track(id).map(|t| t.events.clone()).unwrap_or_default();
    let mut new = vec![];
    for e in &there {
        match here.iter().find(|h| h.id == e.id) {
            Some(h) if h == e => {}
            Some(_) => refuse!(
                "an entry of {} ({}) is not the same here and on GitHub. Entries are never changed: someone edited the file",
                e.date,
                e.by
            ),
            None => new.push(e.clone()),
        }
    }
    if !new.is_empty() {
        let all: Vec<Event> = here.iter().chain(&new).cloned().collect();
        if let Err(e) = Track::replay(&all) {
            if here.is_empty() {
                return Err(e);
            }
            took.clashes.push(clash(id, repo, &here, new, there)?);
            return Ok(());
        }
        took.entries += new.len();
        store.add(id, new)?;
        if here.is_empty() {
            took.graphs += 1;
            if !shares(store).contains_key(&id) {
                share(store, id, Some(Share { repo: repo.into(), automatic: false }))?;
            }
        }
    }
    mark(store, repo, there.iter().map(|e| e.id))
}

/// Remember that the repository has these.
fn mark(store: &mut Store, repo: &str, ids: impl Iterator<Item = Uuid>) -> Result<()> {
    let tx = store.db().unchecked_transaction()?;
    for id in ids {
        tx.execute("INSERT OR IGNORE INTO there VALUES (?1, ?2)", params![repo, id.to_string()])?;
    }
    tx.commit()?;
    Ok(())
}

/// Add as many of `more` to a graph that holds as go with it; those that don't, and why.
fn that_do_not_fit(base: &[Event], more: &[Event]) -> Vec<(Event, String)> {
    let mut all = base.to_vec();
    let mut left: Vec<Event> = more.to_vec();
    left.sort_by_key(|e| (e.recorded, e.id));
    loop {
        let mut out = vec![];
        let before = left.len();
        for e in left {
            all.push(e);
            if let Err(why) = Track::replay(&all) {
                out.extend(all.pop().map(|e| (e, why.to_string())));
            }
        }
        // (One that didn't fit may, once another one is there.)
        if out.is_empty() || out.len() == before {
            return out;
        }
        left = out.into_iter().map(|(e, _)| e).collect();
    }
}

fn clash(track: Uuid, repo: &str, here: &[Event], new: Vec<Event>, there: Vec<Event>) -> Result<Clash> {
    let ids: HashSet<Uuid> = there.iter().map(|e| e.id).collect();
    let only_here: Vec<Event> = here.iter().filter(|e| !ids.contains(&e.id)).cloned().collect();
    let (mine, theirs) = (Track::replay(here)?, Track::replay(&there)?);
    let words = |on: &Track, out: Vec<(Event, String)>| {
        // (Said by the graph it was recorded in, which knows what it is about.)
        out.into_iter().map(|(event, why)| Out { says: crate::report::says(on, &event), event, why }).collect()
    };
    Ok(Clash {
        track,
        name: mine.name.clone(),
        repo: repo.into(),
        theirs_out: words(&theirs, that_do_not_fit(here, &new)),
        mine_out: words(&mine, that_do_not_fit(&there, &only_here)),
        new,
        there,
    })
}

impl Out {
    /// When, who and what.
    pub fn text(&self) -> String {
        format!("{} {}: {}", self.event.when(), self.event.by, self.says)
    }
}

/// Settle a clash: take in what is there, and take back what doesn't go with the side that is kept.
pub fn settle(store: &mut Store, clash: &Clash, keep: Keep, by: &str) -> Result<usize> {
    if by.trim().is_empty() {
        refuse!("Initials are missing");
    }
    let Some(here) = store.track(clash.track).map(|t| t.events.clone()) else { refuse!("This graph isn't here any more") };
    // (Worked out again: something may have been recorded since it was shown.)
    let known: HashSet<Uuid> = here.iter().map(|e| e.id).collect();
    let new: Vec<Event> = clash.new.iter().filter(|e| !known.contains(&e.id)).cloned().collect();
    let ids: HashSet<Uuid> = clash.there.iter().map(|e| e.id).collect();
    let only_here: Vec<Event> = here.iter().filter(|e| !ids.contains(&e.id)).cloned().collect();
    let (out, note) = match keep {
        Keep::Mine => (that_do_not_fit(&here, &new), "Two computers recorded this differently; the other one's entry was kept"),
        Keep::Theirs => {
            (that_do_not_fit(&clash.there, &only_here), "Two computers recorded this differently; the entry on GitHub was kept")
        }
    };
    let now = Local::now().fixed_offset();
    let mut add = new.clone();
    for (event, _) in &out {
        add.push(Event {
            id: Uuid::now_v7(),
            track: clash.track,
            date: now.date_naive(),
            at: Some(now),
            by: crate::event::initials(by),
            // Deciding a clash happens away from the settings this would come from, and the
            // initials are what identifies the decision anyway.
            by_name: String::new(),
            note: note.into(),
            recorded: Utc::now(),
            origin: store.origin,
            plan: None,
            action: Action::Voided { event: event.id },
        });
    }
    store.add(clash.track, add)?;
    mark(store, &clash.repo, clash.there.iter().map(|e| e.id))?;
    Ok(out.len())
}

/// What to push of these graphs. Gives this computer a tag of its own the first time.
pub fn outgoing(store: &mut Store, lib: &Library, data: &Data, tracks: &[Uuid], computer: &str) -> Result<Push> {
    let mut push = Push::default();
    let me = store.origin.to_string();
    let registered = data.computers.get(&me);
    let taken: BTreeSet<String> = data.computers.iter().filter(|(id, _)| **id != me).map(|(_, c)| c.tag.clone()).collect();
    let mut tag = store.tag();
    // (Another one took it before this one came here.)
    if tag.is_empty() || (registered.is_none() && taken.contains(&tag)) {
        tag = free_tag(&taken);
        store.set("tag", &tag)?;
    }
    if registered.is_none_or(|c| c.tag != tag) {
        push.computer = Some((me, Computer { tag, name: computer.into() }));
    }
    for t in tracks.iter().filter_map(|id| store.track(*id)) {
        let id = t.id.to_string();
        let there: HashSet<&str> = data.entries.get(&id).into_iter().flatten().map(|e| e.id.as_str()).collect();
        let mut entries = vec![];
        for e in t.events.iter().filter(|e| !there.contains(e.id.to_string().as_str())) {
            entries.extend(Entry::of(serde_json::to_value(e)?));
        }
        if entries.is_empty() {
            continue;
        }
        entries.sort_by(|a, b| a.id.cmp(&b.id));
        push.graphs.insert(id.clone(), entries);
        if let Some(k) = store.templates().iter().find(|k| k.id == t.kind && k.version == t.template) {
            push.templates.insert(format!("{}@{}", k.id, k.version), serde_json::to_value(k)?);
        }
        // Each sample as it is now; one that no longer counts is taken out.
        for new in t.events.iter().flat_map(|e| e.action.new_nodes()).filter(|n| n.class == crate::event::Class::Sample) {
            let item = t.node(new.id).filter(|n| !n.planned).and_then(|n| share::known(t, n, lib));
            push.sample(&new.code, &id, &new.id.to_string(), &t.name, item);
        }
    }
    Ok(push)
}

/// What was pushed is there now.
pub fn pushed(store: &mut Store, repo: &str, push: &Push) -> Result<()> {
    let ids: Vec<Uuid> = push.graphs.values().flatten().filter_map(|e| e.id.parse().ok()).collect();
    mark(store, repo, ids.into_iter())
}

/// A line for the repository's history: "SB: 3 entries in NPC antiviral plate".
pub fn message(store: &Store, push: &Push, by: &str) -> String {
    let n: usize = push.graphs.values().map(Vec::len).sum();
    let names: Vec<&str> = push.graphs.keys().filter_map(|id| Some(store.track(id.parse().ok()?)?.name.as_str())).collect();
    match n {
        0 => format!("labtrack: computer {}", store.tag()),
        1 => format!("{by}: 1 entry in {}", names.join(", ")),
        n => format!("{by}: {n} entries in {}", names.join(", ")),
    }
}

// ---- modules and templates

fn folders(role: Role) -> &'static [&'static str] {
    match role {
        Role::Modules => &["conditions", "vessels", "samples"],
        Role::Templates => &["graphs"],
        _ => &[],
    }
}

/// Whether a path of a repository is a file of labtrack's library: "conditions/medium.json", nothing deeper or elsewhere.
pub fn is_ours(role: Role, path: &str) -> bool {
    let Some((dir, file)) = path.split_once('/') else { return false };
    let good = |c: char| c.is_ascii_alphanumeric() || "-_.@ ".contains(c);
    let Some((name, ext)) = file.rsplit_once('.') else { return false };
    folders(role).contains(&dir)
        && !name.is_empty()
        && !file.starts_with('.')
        && file.chars().all(good)
        && ["json", "yaml", "yml"].contains(&ext)
}

/// The lab's own files of a role, from its library folder.
pub fn own_files(library: &Path, role: Role) -> Files {
    let mut out = Files::new();
    for dir in folders(role) {
        for f in std::fs::read_dir(library.join(dir)).into_iter().flatten().flatten() {
            let path = format!("{dir}/{}", f.file_name().to_string_lossy());
            if let Some(text) = std::fs::read_to_string(f.path()).ok().filter(|_| is_ours(role, &path)) {
                out.insert(path, text);
            }
        }
    }
    out
}

/// What both sides had the last time, and which files belong to a repository.
pub fn last(store: &Store, repo: &str) -> Last {
    store.get(&format!("files:{repo}")).and_then(|r| serde_json::from_str(&r).ok()).unwrap_or_default()
}
pub fn set_last(store: &Store, repo: &str, last: &Last) -> Result<()> {
    store.set(&format!("files:{repo}"), &serde_json::to_string(last)?)
}

/// The lab's files that this repository is for: not those that belong to another one.
pub fn files_for(store: &Store, library: &Path, repo: &Known) -> Files {
    let elsewhere: BTreeSet<String> =
        repos(store).iter().filter(|r| r.name != repo.name && r.role == repo.role).flat_map(|r| last(store, &r.name).into_keys()).collect();
    let mine = last(store, &repo.name);
    own_files(library, repo.role).into_iter().filter(|(p, _)| mine.contains_key(p) || !elsewhere.contains(p)).collect()
}

/// Put files from a repository into the lab's library. One that can't be used stops all of them.
pub fn take_files(library: &Path, role: Role, files: &Files) -> Result<()> {
    for (path, text) in files {
        let dir = path.split('/').next().unwrap_or_default();
        if !is_ours(role, path) {
            refuse!("{path} isn't a file of the library");
        }
        if let Err(e) = Library::check_file(dir, text) {
            refuse!("{path}: {e}. Nothing was changed");
        }
    }
    for (path, text) in files {
        let file = library.join(path);
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(file, text)?;
    }
    Ok(())
}

pub fn compare(files: &Files, there: &Snapshot, last: &Last, role: Role) -> labdomain::files::Compared {
    labdomain::files::compare(files, there, last, |p| is_ours(role, p))
}
