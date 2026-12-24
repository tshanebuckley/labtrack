//! Modules: everything labtrack can track, record and work out, each pinned to the commit it came from.
//!
//! A module is a folder. It may hold conditions, vessels, samples and graph templates — what a tracking graph is
//! made of — and an analysis (`plugin.yaml` and `analysis.wasm`). `core` holds what every lab here needs; `qpcr`
//! holds the qPCR plate, its graph template and the analysis that works it out. A lab publishes its own the same
//! way, so a template and the samples it needs travel together and cannot drift apart.
//!
//! **Every module is pinned to one commit** (`pin.yaml`), with git's own hash of each file in it, so a file
//! changed under labtrack's feet is noticed without the network. A branch is never followed. When a repository
//! has moved on, labtrack says so and installs the newer one on a click; what was recorded keeps the pins it was
//! recorded under, for ever.
//!
//! labtrack carries its four modules so that a fresh one needs no network: `core` is installed on first run,
//! because nothing can be tracked without it, and the rest are offered.

use crate::{Result, error::refuse};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

macro_rules! carried {
    ($($id:literal: $($file:literal),+ ;)+) => {
        &[$((
            $id,
            &[$(($file, include_bytes!(concat!("../../../library/modules/", $id, "/", $file)) as &'static [u8]),)+],
        ),)+]
    };
}
/// What labtrack carries: every file of every module it was built with.
type Payload = (&'static str, &'static [(&'static str, &'static [u8])]);
const CARRIED: &[Payload] = carried! {
    "bca": "analysis.wasm", "graphs/bca@1.yaml", "module.yaml", "plugin.yaml", "samples/bca_run.yaml";
    "core": "conditions/agent.json", "conditions/antibody_stain.json", "conditions/cell_line.json", "conditions/cell_type.json", "conditions/medium.json", "conditions/organoid_type.json", "conditions/panel.json", "conditions/section.json", "conditions/treatment.json", "conditions/virus_infection.json", "graphs/culture@1.yaml", "graphs/culture@2.yaml", "graphs/culture@3.yaml", "graphs/organoid@1.yaml", "graphs/organoid@2.yaml", "graphs/organoid@3.yaml", "module.yaml", "samples/cdna.yaml", "samples/coverslip.yaml", "samples/fixed_organoids.yaml", "samples/frozen_vial.yaml", "samples/imaging.yaml", "samples/oct_block.yaml", "samples/protein_lysate.yaml", "samples/rna_lysate.yaml", "samples/slide.yaml", "samples/supernatant.yaml", "vessels/dish_10cm.yaml", "vessels/dish_35mm.yaml", "vessels/dish_6cm.yaml", "vessels/flask_t175.yaml", "vessels/flask_t25.yaml", "vessels/flask_t75.yaml", "vessels/plate_12.yaml", "vessels/plate_24.yaml", "vessels/plate_48.yaml", "vessels/plate_6.yaml";
    "plaque": "analysis.wasm", "graphs/plaque@1.yaml", "module.yaml", "plugin.yaml", "samples/plaque_run.yaml";
    "qpcr": "analysis.wasm", "graphs/qpcr@1.yaml", "module.yaml", "plugin.yaml", "samples/qpcr_run.yaml";
};

/// The module that has to be there: a graph can hold nothing without its vessels and samples.
pub const CORE: &str = "core";
/// The repository labtrack's own modules were taken from.
pub const HOME: &str = "tshanebuckley/labtrack";
/// The commit labtrack was built from; empty where it was built outside a git working copy.
pub const BUILT_AT: &str = env!("LABTRACK_COMMIT");
/// Whether the modules it carries had uncommitted changes when it was built.
pub const BUILT_CHANGED: bool = matches!(env!("LABTRACK_CHANGED").as_bytes(), b"true");

/// Where the modules live under a library folder.
pub const UNDER: &str = "modules";

/// What a module is (`module.yaml`).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Module {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: u32,
    /// Modules it can't do without: taking one of them out is refused while this is in.
    pub needs: Vec<String>,
    #[serde(skip)]
    pub folder: PathBuf,
    #[serde(skip)]
    pub pin: Option<Pin>,
    /// What is in it, by the folder each file is under.
    #[serde(skip)]
    pub holds: BTreeMap<String, Vec<String>>,
}

impl Module {
    /// Whether it carries an analysis as well as library files.
    pub fn analyses(&self) -> bool {
        self.holds.get("").is_some_and(|f| f.iter().any(|n| n == "plugin.yaml"))
    }

    /// What it holds, in a line: "10 conditions, 10 vessels, 10 samples, 6 graph templates, an analysis".
    pub fn in_short(&self) -> String {
        let one = |kind: &str, one: &str, many: &str| {
            let n = self.holds.get(kind).map_or(0, |f| f.len());
            (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }))
        };
        let mut parts: Vec<String> = [
            ("conditions", "condition", "conditions"),
            ("vessels", "vessel", "vessels"),
            ("samples", "sample", "samples"),
            ("graphs", "graph template", "graph templates"),
        ]
        .into_iter()
        .filter_map(|(k, a, b)| one(k, a, b))
        .collect();
        if self.analyses() {
            parts.push("an analysis".into());
        }
        match parts.is_empty() {
            true => "nothing".into(),
            false => parts.join(", "),
        }
    }
}

/// Where a module came from, and exactly which one it is (`pin.yaml`).
///
/// It is recorded with every graph that is started and every analysis that is run, so what was done can be
/// traced to what it was done under.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pin {
    /// "owner/name" on GitHub.
    pub repo: String,
    /// The commit it was taken at. Never a branch.
    pub commit: String,
    /// The folder in that repository.
    pub path: String,
    /// Git's hash of each file in it, by name: the same hash GitHub gives the same file.
    pub files: BTreeMap<String, String>,
    /// The version in its `module.yaml` when it was installed.
    pub version: u32,
    /// When it was installed here.
    pub installed: String,
    /// Set where it was installed from what labtrack carries, rather than fetched.
    pub carried: bool,
    /// labtrack was built with changes that were not committed, so the commit names a tree these files are not
    /// in. They still work; they just can't be traced to the commit.
    pub changed: bool,
}

impl Pin {
    /// Short enough to read, long enough to find: the first seven of the commit, as git writes it.
    pub fn short(&self) -> String {
        self.commit.chars().take(7).collect()
    }

    /// What to say it is, in a line.
    pub fn in_short(&self) -> String {
        match (self.commit.is_empty(), self.carried) {
            (true, true) => "came with labtrack, which was built outside a git working copy".into(),
            (true, false) => "put there by hand".into(),
            (false, true) if self.changed => format!("{} · {} with changes · came with labtrack", self.repo, self.short()),
            (false, true) => format!("{} · {} · came with labtrack", self.repo, self.short()),
            (false, false) => format!("{} · {}", self.repo, self.short()),
        }
    }
}

/// The modules installed in a library folder, and what is wrong with any that isn't right.
#[derive(Debug, Clone, Default)]
pub struct Modules {
    pub all: Vec<Module>,
    pub problems: Vec<String>,
}

/// The folders a module's library files live in, and what they are read as.
pub const KINDS: [&str; 4] = ["conditions", "vessels", "samples", "graphs"];

impl Modules {
    pub fn get(&self, id: &str) -> Option<&Module> {
        self.all.iter().find(|m| m.id == id)
    }

    /// What is installed, read from `<library>/modules`.
    pub fn load(library: &Path) -> Modules {
        let mut out = Modules::default();
        let Ok(entries) = std::fs::read_dir(library.join(UNDER)) else { return out };
        let mut folders: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        folders.sort();
        for dir in folders {
            let name = dir.file_name().unwrap_or_default().to_string_lossy().to_string();
            match read_module(&dir) {
                Ok(m) => out.all.push(m),
                Err(e) if !dir.join("module.yaml").exists() => {
                    out.problems.push(format!("{UNDER}/{name}: no module.yaml ({e})"));
                }
                Err(e) => out.problems.push(format!("{UNDER}/{name}: {e}")),
            }
        }
        // Say what is missing rather than letting a graph template look for a sample that isn't there.
        let have: Vec<String> = out.all.iter().map(|m| m.id.clone()).collect();
        for m in &out.all {
            for needed in m.needs.iter().filter(|n| !have.contains(n)) {
                out.problems.push(format!("{}: it needs {needed}, which isn't installed", m.name));
            }
        }
        out.all.sort_by_key(|m| (m.id != CORE, m.name.to_lowercase()));
        out
    }

    /// The pins of what is installed, by module: what a graph started now is being made under.
    pub fn pins(&self) -> BTreeMap<String, String> {
        self.all
            .iter()
            .filter_map(|m| Some((m.id.clone(), m.pin.as_ref()?.commit.clone())))
            .filter(|(_, commit)| !commit.is_empty())
            .collect()
    }
}

fn read_module(dir: &Path) -> std::result::Result<Module, String> {
    let yaml = std::fs::read_to_string(dir.join("module.yaml")).map_err(|e| e.to_string())?;
    let mut m: Module = serde_saphyr::from_str(yaml.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    if m.id.is_empty() {
        return Err("module.yaml says no id".into());
    }
    if m.name.is_empty() {
        m.name = m.id.clone();
    }
    for kind in KINDS {
        let Ok(files) = std::fs::read_dir(dir.join(kind)) else { continue };
        let mut names: Vec<String> = files
            .flatten()
            .map(|f| f.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".json") || n.ends_with(".yaml") || n.ends_with(".yml"))
            .collect();
        names.sort();
        if !names.is_empty() {
            m.holds.insert(kind.to_string(), names);
        }
    }
    let mut top: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|f| f.path().is_file())
        .map(|f| f.file_name().to_string_lossy().to_string())
        .collect();
    top.sort();
    m.holds.insert(String::new(), top);
    m.pin = std::fs::read_to_string(dir.join("pin.yaml")).ok().and_then(|t| serde_saphyr::from_str(&t).ok());
    // Files changed under labtrack's feet: the pin is what says which module this is.
    if let Some(pin) = &m.pin {
        for (name, hash) in &pin.files {
            let now = std::fs::read(dir.join(name)).map(|b| labdomain::github::hash_bytes(&b)).unwrap_or_default();
            if now != *hash {
                return Err(format!("{name} is not the one it is pinned to; install it again"));
            }
        }
    }
    m.folder = dir.to_path_buf();
    Ok(m)
}

/// One of the modules labtrack carries, as the installer offers it.
#[derive(Debug, Clone, PartialEq)]
pub struct Offered {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: u32,
    pub holds: String,
    /// What is installed under that id already.
    pub installed: Option<Pin>,
}

/// What labtrack carries, `core` first, saying which are installed already.
pub fn carried(library: &Path) -> Vec<Offered> {
    let have = Modules::load(library);
    let mut out: Vec<Offered> = CARRIED
        .iter()
        .filter_map(|(id, files)| {
            let yaml = files.iter().find(|(f, _)| *f == "module.yaml")?.1;
            let m: Module = serde_saphyr::from_str(std::str::from_utf8(yaml).ok()?).ok()?;
            let mut holds: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for (path, _) in files.iter() {
                match path.split_once('/') {
                    Some((kind, name)) => holds.entry(kind.to_string()).or_default().push(name.to_string()),
                    None => holds.entry(String::new()).or_default().push((*path).to_string()),
                }
            }
            let folder = library.join(UNDER).join(id);
            let said = Module { holds, folder, ..m.clone() }.in_short();
            Some(Offered {
                id: (*id).into(),
                name: m.name,
                description: m.description,
                version: m.version,
                holds: said,
                installed: have.get(id).map(|o| o.pin.clone().unwrap_or_default()),
            })
        })
        .collect();
    out.sort_by_key(|o| (o.id != CORE, o.name.to_lowercase()));
    out
}

/// Put one of the modules labtrack carries into the library, pinned to the commit labtrack was built from.
pub fn install_carried(library: &Path, id: &str, day: &str) -> Result<Module> {
    let Some((_, files)) = CARRIED.iter().find(|(c, _)| *c == id) else {
        refuse!("labtrack doesn't carry a module called {id}");
    };
    let pin = Pin {
        repo: HOME.into(),
        commit: BUILT_AT.into(),
        path: format!("library/{UNDER}/{id}"),
        installed: day.into(),
        carried: true,
        changed: BUILT_CHANGED,
        ..Default::default()
    };
    let bytes: Vec<(String, Vec<u8>)> = files.iter().map(|(f, b)| ((*f).to_string(), b.to_vec())).collect();
    install(library, id, &bytes, pin)
}

/// Write a module into the library with its pin, replacing whatever was there under that id.
pub fn install(library: &Path, id: &str, files: &[(String, Vec<u8>)], pin: Pin) -> Result<Module> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        refuse!("{id:?} isn't a name a module can have");
    }
    let Some((_, yaml)) = files.iter().find(|(f, _)| f == "module.yaml") else {
        refuse!("{id}: a module needs a module.yaml saying what it is");
    };
    let said: Module = serde_saphyr::from_str(std::str::from_utf8(yaml).unwrap_or_default().trim_start_matches('\u{feff}'))
        .map_err(|e| crate::Error::Rule(format!("{id}/module.yaml: {e}")))?;
    if said.id != id {
        refuse!("that folder holds {}, not {id}", said.id);
    }
    for (name, _) in files {
        if name.contains("..") || name.starts_with('/') || name.starts_with('\\') {
            refuse!("{id}: {name} isn't a name a file in a module can have");
        }
    }
    let dir = library.join(UNDER).join(id);
    // What was there goes, so that a file taken out upstream is taken out here.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let mut pin = Pin { version: said.version, files: BTreeMap::new(), ..pin };
    for (name, bytes) in files {
        let at = dir.join(name);
        if let Some(parent) = at.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&at, bytes)?;
        pin.files.insert(name.clone(), labdomain::github::hash_bytes(bytes));
    }
    if pin.repo.is_empty() {
        pin.commit = String::new();
    }
    std::fs::write(dir.join("pin.yaml"), serde_saphyr::to_string(&pin).map_err(|e| crate::Error::Rule(e.to_string()))?)?;
    read_module(&dir).map_err(|e| crate::Error::Rule(format!("{id}: {e}")))
}

/// Take a module out. What was recorded under it stays recorded, pins and all.
pub fn remove(library: &Path, id: &str) -> Result<()> {
    if id == CORE {
        refuse!("{CORE} can't be taken out: a graph can hold nothing without its vessels and samples");
    }
    let installed = Modules::load(library);
    if installed.get(id).is_none() {
        refuse!("{id} isn't installed");
    }
    if let Some(m) = installed.all.iter().find(|m| m.needs.iter().any(|n| n == id)) {
        refuse!("{} needs {id}; take that out first", m.name);
    }
    std::fs::remove_dir_all(library.join(UNDER).join(id))?;
    Ok(())
}

/// The library files of every module labtrack carries: what a fresh one will hold once they are installed.
pub fn carried_library() -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    for (_, files) in CARRIED {
        for (path, bytes) in files.iter() {
            let Some((kind, _)) = path.split_once('/') else { continue };
            if KINDS.contains(&kind)
                && let Ok(text) = std::str::from_utf8(bytes)
            {
                out.push((kind, text));
            }
        }
    }
    out
}

/// The ids of the modules labtrack carries, `core` first.
pub fn carried_ids() -> Vec<&'static str> {
    let mut ids: Vec<&'static str> = CARRIED.iter().map(|(id, _)| *id).collect();
    ids.sort_by_key(|id| (*id != CORE, *id));
    ids
}

/// A module in a repository, at one commit: every file of it.
pub fn fetch(repo: &labdomain::github::Repo, path: &str, commit: &str) -> Result<Vec<(String, Vec<u8>)>> {
    let said = |e: labdomain::github::Error| crate::Error::Rule(e.to_string());
    let path = path.trim_matches('/');
    let there = repo.snapshot_at(commit).map_err(said)?;
    let under = format!("{path}/");
    let mine: Vec<String> = there.files.keys().filter(|f| f.starts_with(&under)).cloned().collect();
    if !mine.iter().any(|f| f == &format!("{path}/module.yaml")) {
        refuse!("{}/{path} has no module.yaml at {}", repo.name, short(commit));
    }
    if mine.len() > MOST_FILES {
        refuse!("{}/{path} holds {} files, which is too many for a module", repo.name, mine.len());
    }
    let mut out = vec![];
    for file in mine {
        let Some(bytes) = repo.file_at(&file, commit).map_err(said)? else { continue };
        if bytes.len() > MOST_FILE {
            refuse!("{file} is far too large for a module");
        }
        out.push((file.trim_start_matches(&under).to_string(), bytes));
    }
    Ok(out)
}

/// It is a mistake, not a module, beyond these.
const MOST_FILES: usize = 512;
const MOST_FILE: usize = 16 * 1024 * 1024;

/// The newest commit that changed a module's folder in a repository.
pub fn newest(repo: &labdomain::github::Repo, path: &str) -> Result<Option<String>> {
    repo.latest(path.trim_matches('/')).map_err(|e| crate::Error::Rule(e.to_string()))
}

/// Install a module from a repository, at the commit asked for, or at the newest where none is.
pub fn install_from(library: &Path, repo: &labdomain::github::Repo, path: &str, commit: Option<&str>, day: &str) -> Result<Module> {
    let commit = match commit {
        Some(c) if !c.trim().is_empty() => c.trim().to_string(),
        _ => match newest(repo, path)? {
            Some(c) => c,
            None => refuse!("{} has nothing in {}", repo.name, path),
        },
    };
    let files = fetch(repo, path, &commit)?;
    let yaml = files.iter().find(|(f, _)| f == "module.yaml").map(|(_, b)| b.clone()).unwrap_or_default();
    let said: Module = serde_saphyr::from_str(std::str::from_utf8(&yaml).unwrap_or_default().trim_start_matches('\u{feff}'))
        .map_err(|e| crate::Error::Rule(format!("{path}/module.yaml: {e}")))?;
    let pin = Pin { repo: repo.name.clone(), commit, path: path.trim_matches('/').into(), installed: day.into(), ..Default::default() };
    install(library, &said.id, &files, pin)
}

/// What is newer than what is installed: the module, the commit it is pinned to, and the one in the repository.
#[derive(Debug, Clone, PartialEq)]
pub struct Newer {
    pub id: String,
    pub name: String,
    pub pin: Pin,
    pub commit: String,
}

/// Ask a repository whether any of the modules pinned to it have moved on. Reads only.
pub fn look_for_newer(modules: &Modules, repo: &labdomain::github::Repo) -> (Vec<Newer>, Vec<String>) {
    let (mut newer, mut problems) = (vec![], vec![]);
    for m in &modules.all {
        let Some(pin) = m.pin.clone().filter(|p| p.repo.eq_ignore_ascii_case(&repo.name) && !p.path.is_empty()) else {
            continue;
        };
        match newest(repo, &pin.path) {
            Ok(Some(commit)) if commit != pin.commit => {
                newer.push(Newer { id: m.id.clone(), name: m.name.clone(), pin, commit });
            }
            Ok(_) => {}
            Err(e) => problems.push(format!("{}: {e}", m.name)),
        }
    }
    (newer, problems)
}

fn short(commit: &str) -> String {
    commit.chars().take(7).collect()
}
