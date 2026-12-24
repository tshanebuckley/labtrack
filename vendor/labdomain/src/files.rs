//! Modules and templates: files that people change. Unlike entries they can be changed on both sides, so each
//! side is compared with what both had the last time: what only one side changed goes to the other; what both
//! changed is for a person to decide.

use crate::github::{hash, Repo, Result, Snapshot};
use std::collections::BTreeMap;

/// Files by path, with their text.
pub type Files = BTreeMap<String, String>;
/// Files by path, with the hash both sides had last.
pub type Last = BTreeMap<String, String>;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Compared {
    /// New or changed there.
    pub pull: Vec<String>,
    /// New or changed here.
    pub push: Vec<String>,
    /// Changed on both sides, each in its own way.
    pub both: Vec<String>,
}

/// `wanted`: which of the repository's paths are looked at.
pub fn compare(here: &Files, there: &Snapshot, last: &Last, wanted: impl Fn(&str) -> bool) -> Compared {
    let mut out = Compared::default();
    let mut paths: Vec<&String> = here.keys().chain(there.files.keys()).filter(|p| wanted(p)).collect();
    paths.sort();
    paths.dedup();
    for p in paths {
        let (mine, theirs, before) = (here.get(p).map(|t| hash(t)), there.files.get(p), last.get(p));
        match (mine.as_ref(), theirs) {
            (Some(m), Some(t)) if m == t => {}
            (Some(_), Some(t)) if Some(t) == before => out.push.push(p.clone()),
            (Some(m), Some(_)) if Some(m) == before => out.pull.push(p.clone()),
            (Some(_), Some(_)) => out.both.push(p.clone()),
            (Some(m), None) if Some(m) != before => out.push.push(p.clone()),
            // Deleted on one side: it stays on the other, and doesn't come back by itself.
            (Some(_), None) => {}
            (None, Some(t)) if Some(t) != before => out.pull.push(p.clone()),
            (None, _) => {}
        }
    }
    out
}

/// The text of these files there.
pub fn read(repo: &Repo, there: &Snapshot, paths: &[String]) -> Result<Files> {
    paths.iter().filter_map(|p| Some((p, there.files.get(p)?))).map(|(p, sha)| Ok((p.clone(), repo.read(sha)?))).collect()
}

/// Save these files there.
pub fn save(repo: &Repo, there: &Snapshot, files: Files, message: &str) -> Result<Snapshot> {
    repo.commit(there, &files.into_iter().map(|(p, t)| (p, Some(t))).collect(), message)
}

/// What to compare with the next time: what both have the same of now, and what was agreed on before.
pub fn agreed(last: &Last, here: &Files, there: &Snapshot) -> Last {
    let same = here.iter().map(|(p, t)| (p.clone(), hash(t))).filter(|(p, h)| there.files.get(p) == Some(h));
    last.clone().into_iter().chain(same).collect()
}
