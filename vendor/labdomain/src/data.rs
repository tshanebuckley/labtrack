//! What was recorded, in a repository that holds data.
//!
//! ```text
//! graphs/<graph>/<computer>.jsonl   its entries, one per line, by the computer they were first recorded on
//! templates/<kind>@<version>.json   the graph templates they were started with
//! samples/SL/SL-A0004.json          what each sample is now, by the code on its label
//! computers/<computer>.json         each computer's tag
//! ```
//!
//! Entries are only ever added, and each has an id. So nothing is synced: what one side has and the other
//! hasn't is worked out from the ids, and only that is pulled or pushed. An entry that is there with the same id
//! but says something else was tampered with, and is refused.

use crate::github::{said, Error, Repo, Result, Snapshot};
use crate::Item;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// An entry of a graph. This library reads only its `id` and `origin` (the computer it was recorded on).
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub origin: String,
    pub body: Value,
}
impl Entry {
    pub fn of(body: Value) -> Option<Self> {
        let word = |k: &str| body[k].as_str().filter(|s| is_id(s)).map(String::from);
        Some(Self { id: word("id")?, origin: word("origin")?, body })
    }
}
/// Ids are parts of paths here: letters, digits and dashes only.
fn is_id(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Computer {
    /// In its codes: SL-A0004.
    pub tag: String,
    #[serde(default)]
    pub name: String,
}

/// What a code stands for. Two computers can have given the same one: then there are several.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Known {
    pub graph: String,
    pub node: String,
    pub study: String,
    pub item: Item,
}

/// All there is in a data repository, as it was at one moment.
#[derive(Debug, Clone, Default)]
pub struct Data {
    pub snapshot: Snapshot,
    /// By graph.
    pub entries: BTreeMap<String, Vec<Entry>>,
    /// By computer.
    pub computers: BTreeMap<String, Computer>,
    /// The graph templates, as JSON, by "kind@version".
    pub templates: BTreeMap<String, Value>,
}

/// Read it. Only files that changed since the last time are really read (with `Repo::cached`).
pub fn fetch(repo: &Repo) -> Result<Data> {
    let snapshot = repo.snapshot()?;
    let mut out = Data::default();
    for (path, sha) in &snapshot.files {
        let parts: Vec<&str> = path.split('/').collect();
        let damaged = || Error::Said(format!("{}: {path} is damaged", repo.name));
        match parts.as_slice() {
            ["graphs", graph, file] if is_id(graph) && file.ends_with(".jsonl") => {
                let list = out.entries.entry(graph.to_string()).or_default();
                for line in repo.read(sha)?.lines().filter(|l| !l.trim().is_empty()) {
                    let entry = serde_json::from_str(line).ok().and_then(Entry::of).ok_or_else(damaged)?;
                    list.push(entry);
                }
            }
            ["computers", file] => {
                if let Some(id) = file.strip_suffix(".json") {
                    out.computers.insert(id.into(), serde_json::from_str(&repo.read(sha)?).map_err(|_| damaged())?);
                }
            }
            ["templates", file] => {
                if let Some(id) = file.strip_suffix(".json") {
                    out.templates.insert(id.into(), serde_json::from_str(&repo.read(sha)?).map_err(|_| damaged())?);
                }
            }
            _ => {}
        }
    }
    out.snapshot = snapshot;
    Ok(out)
}

/// What to push.
#[derive(Debug, Clone, Default)]
pub struct Push {
    /// Whole graphs: what is there already is left out.
    pub graphs: BTreeMap<String, Vec<Entry>>,
    pub templates: BTreeMap<String, Value>,
    /// By code, each sample as it is now; no item: it no longer counts (its entry was taken back).
    pub samples: Vec<(String, String, String, String, Option<Item>)>,
    pub computer: Option<(String, Computer)>,
}
impl Push {
    /// (code, graph, node, study, what it is)
    pub fn sample(&mut self, code: &str, graph: &str, node: &str, study: &str, item: Option<Item>) {
        self.samples.push((code.into(), graph.into(), node.into(), study.into(), item));
    }
}

/// Where a code's file is: "samples/SL/SL-A0004.json".
pub fn sample_path(code: &str) -> Option<String> {
    let code = code.trim().to_uppercase();
    let (prefix, rest) = code.split_once('-')?;
    let ok = |s: &str| (1..=20).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric());
    (ok(prefix) && ok(rest)).then(|| format!("samples/{prefix}/{code}.json"))
}

/// Entries of `mine` that aren't among `theirs`. An entry that differs under the same id is refused.
pub fn missing<'a>(mine: &'a [Entry], theirs: &[Entry]) -> Result<Vec<&'a Entry>> {
    let there: BTreeMap<&str, &Entry> = theirs.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut out = vec![];
    for e in mine {
        match there.get(e.id.as_str()) {
            Some(t) if t.body == e.body => {}
            Some(_) => {
                return said(format!(
                    "Entry {} is not the same here and on GitHub. Entries are never changed: someone edited the file",
                    e.id
                ))
            }
            None => out.push(e),
        }
    }
    Ok(out)
}

/// Push what isn't there, in one commit on top of `data`. Returns how many entries were new, and what is there then.
/// `Error::Moved`: someone else pushed since `fetch`: fetch, take that in, and push again.
pub fn push(repo: &Repo, data: &Data, push: &Push, message: &str) -> Result<(usize, Data)> {
    let mut changes: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut after = data.clone();
    let mut pushed = 0;
    for (graph, mine) in &push.graphs {
        if !is_id(graph) {
            return said("A graph's id is damaged");
        }
        let theirs = after.entries.entry(graph.clone()).or_default();
        let new: Vec<Entry> = missing(mine, theirs)?.into_iter().cloned().collect();
        let origins: BTreeSet<&str> = new.iter().map(|e| e.origin.as_str()).collect();
        for origin in origins {
            // Added at the end; what is there stays as it is, to the letter.
            let path = format!("graphs/{graph}/{origin}.jsonl");
            let mut text = match data.snapshot.files.get(&path) {
                Some(sha) => repo.read(sha)?,
                None => String::new(),
            };
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            for e in new.iter().filter(|e| e.origin == origin) {
                text += &e.body.to_string();
                text.push('\n');
            }
            changes.insert(path, Some(text));
        }
        pushed += new.len();
        theirs.extend(new);
    }
    for (id, template) in &push.templates {
        if !after.templates.contains_key(id) {
            changes.insert(format!("templates/{id}.json"), Some(pretty(template)));
            after.templates.insert(id.clone(), template.clone());
        }
    }
    let mut files: BTreeMap<String, Vec<Known>> = BTreeMap::new();
    for (code, graph, node, study, item) in &push.samples {
        let Some(path) = sample_path(code) else { continue };
        if !files.contains_key(&path) {
            let there = match data.snapshot.files.get(&path) {
                Some(sha) => serde_json::from_str(&repo.read(sha)?).unwrap_or_default(),
                None => vec![],
            };
            files.insert(path.clone(), there);
        }
        let list = files.get_mut(&path).expect("just added");
        let at = list.iter().position(|k| k.node == *node);
        let known = item.clone().map(|item| Known { graph: graph.clone(), node: node.clone(), study: study.clone(), item });
        match (at, known) {
            (Some(i), Some(k)) => list[i] = k,
            (Some(i), None) => drop(list.remove(i)),
            (None, Some(k)) => list.push(k),
            (None, None) => {}
        }
    }
    for (path, list) in files {
        let text = if list.is_empty() { None } else { Some(pretty(&serde_json::to_value(&list).unwrap_or_default())) };
        changes.insert(path, text);
    }
    if let Some((id, computer)) = push.computer.as_ref().filter(|(id, _)| is_id(id)) {
        changes.insert(format!("computers/{id}.json"), Some(pretty(&serde_json::to_value(computer).unwrap_or_default())));
        after.computers.insert(id.clone(), computer.clone());
    }
    after.snapshot = repo.commit(&data.snapshot, &changes, message)?;
    Ok((pushed, after))
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default() + "\n"
}

/// What a code stands for, read from one small file. Empty: nobody pushed it.
pub fn look_up(repo: &Repo, code: &str) -> Result<Vec<Known>> {
    let Some(path) = sample_path(code) else { return said(format!("{:?} isn't a code (such as SL-0004)", code.trim())) };
    match repo.file(&path)? {
        Some(text) => serde_json::from_str(&text).map_err(|_| Error::Said(format!("{path} is damaged"))),
        None => Ok(vec![]),
    }
}

/// The first tag no other computer has: A to Z, then AA…
pub fn free_tag(taken: &BTreeSet<String>) -> String {
    let letter = |n: u32| char::from(b'A' + n as u8).to_string();
    let one = (0..26).map(letter);
    let two = (0..26 * 26).map(|n| letter(n / 26) + &letter(n % 26));
    one.chain(two).find(|t| !taken.contains(t)).unwrap_or_default()
}
