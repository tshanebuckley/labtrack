//! Analyses: what an analysis asks for, and running it.
//!
//! An analysis is a folder with `plugin.yaml` (what it is, what a person marks on the plate, its settings),
//! `analysis.wasm` (the arithmetic) and `pin.yaml` (where it came from). They live in `library/plugins/<id>/`,
//! and only what is there is run: nothing is built into labtrack as a live analysis. A new analysis needs no new
//! labtrack.
//!
//! **Every analysis is pinned to one commit.** A pin names a repository, a commit and the folder in it, and
//! carries git's own hash of the module, so a file that changed under labtrack's feet is noticed without the
//! network. A branch is never followed: a branch moves, and a number in a paper must not. When the repository
//! has moved on, labtrack says so and installs the newer one on a click; what was worked out before keeps the
//! pin it was worked out with, for ever.
//!
//! The three analyses labtrack is built with are carried as an installer\'s payload, not as live analyses: they
//! are offered on first use, each can be left out, and installing one writes it into the library with a pin to
//! the labtrack commit it was built from.
//!
//! The module runs in WebAssembly with nothing but the job it is given: no files, no network, no clock, and it is
//! stopped if it runs too long. So an analysis from elsewhere can be read, and run, without trusting it.

use crate::{Result, error::refuse};
/// `Was`: a condition a sample was under, as an analysis is given it (labtrack's own `Condition` is the definition).
pub use labtrack_plugin_api::{Bar, Chart, Condition as Was, Curve, Dot, Figure, Input, Job, Mark, Outcome, Point, Table};
use serde::{Deserialize, Serialize};
use std::path::Path;

macro_rules! carried {
    ($($id:literal),+) => {
        &[$((
            $id,
            include_str!(concat!("../../../library/plugins/", $id, "/plugin.yaml")),
            include_bytes!(concat!("../../../library/plugins/", $id, "/analysis.wasm")),
        ),)+]
    };
}
type Carried = (&'static str, &'static str, &'static [u8]);
/// What the installer can put in, in the order it offers them. None of these is live until it is installed.
const CARRIED: &[Carried] = carried!["qpcr", "bca", "plaque"];

/// The repository the analyses labtrack carries were taken from.
pub const HOME: &str = "tshanebuckley/labtrack";
/// The commit labtrack was built from; empty where it was built outside a git working copy.
pub const BUILT_AT: &str = env!("LABTRACK_COMMIT");
/// Whether the analyses it carries had uncommitted changes when it was built.
pub const BUILT_CHANGED: bool = matches!(env!("LABTRACK_CHANGED").as_bytes(), b"true");

/// How long an analysis may run, in steps of WebAssembly (about a second on a slow computer).
const STEPS: u64 = 400_000_000;
/// It is a mistake, not a plugin, beyond this.
const MOST_WASM: usize = 16 * 1024 * 1024;

/// What an analysis is and asks for (`plugin.yaml`).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Plugin {
    pub id: String,
    pub version: u32,
    pub name: String,
    pub description: String,
    /// The kinds of sample it analyses ("qpcr_run").
    #[serde(rename = "for")]
    pub for_kinds: Vec<String>,
    /// What one cell of the plate holds.
    pub measures: String,
    /// What a person can mark a cell as.
    pub roles: Vec<Role>,
    /// Asked once for the whole analysis.
    pub settings: Vec<Field>,
    #[serde(skip)]
    pub wasm: Vec<u8>,
    /// The folder it was read from.
    #[serde(skip)]
    pub folder: String,
    /// Which one this is: the commit it was taken at. None only for one put there by hand.
    #[serde(skip)]
    pub pin: Option<Pin>,
}

/// Where an analysis came from, and exactly which one it is (`pin.yaml`).
///
/// It is recorded with every analysis that is run, so a result says what worked it out, down to the commit.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pin {
    /// "owner/name" on GitHub.
    pub repo: String,
    /// The commit it was taken at. Never a branch.
    pub commit: String,
    /// The folder in that repository.
    pub path: String,
    /// Git\'s hash of `analysis.wasm`, which is the hash GitHub gives the same file.
    pub hash: String,
    /// The version in its `plugin.yaml` when it was installed.
    pub version: u32,
    /// When it was installed here.
    pub installed: String,
    /// Set where it was installed from what labtrack carries, rather than fetched.
    pub carried: bool,
    /// The analyses had changes that were not committed when labtrack was built, so the commit names a tree the
    /// module doesn't match. It still runs; it just can't be traced to the commit.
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

/// What a marked cell is: a Ct, a standard, a blank.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Role {
    pub id: String,
    pub name: String,
    pub description: String,
    /// Which of labtrack's group colours marked cells get (0 to 7).
    pub color: usize,
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldKind {
    #[default]
    Text,
    Number,
    /// One of `options`.
    Choice,
    /// Yes or no.
    Bool,
    /// One of the samples that went into the run (a cDNA, a lysate).
    Input,
    /// Text, with the conditions of those samples offered.
    Condition,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Field {
    pub key: String,
    pub label: String,
    pub help: String,
    pub kind: FieldKind,
    pub options: Vec<Choice>,
    pub default: String,
    pub required: bool,
    pub unit: String,
    /// Marking several cells at once numbers them 1, 2, 3 (the technical replicates).
    pub sequence: bool,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choice {
    pub value: String,
    pub name: String,
}

impl Field {
    pub fn title(&self) -> &str {
        if self.label.is_empty() { &self.key } else { &self.label }
    }
}

impl Plugin {
    pub fn role(&self, id: &str) -> Option<&Role> {
        self.roles.iter().find(|r| r.id == id)
    }
    pub fn setting(&self, key: &str) -> Option<&Field> {
        self.settings.iter().find(|f| f.key == key)
    }
    /// Whether it analyses this kind of sample.
    pub fn analyses(&self, kind: &str) -> bool {
        self.for_kinds.iter().any(|k| k == kind)
    }
    fn check(&self) -> std::result::Result<(), String> {
        if self.id.is_empty() || self.name.is_empty() {
            return Err("it needs an id and a name".into());
        }
        if self.version == 0 {
            return Err("version: 1 or more".into());
        }
        if self.roles.is_empty() {
            return Err("it has no roles, so nothing can be marked on the plate".into());
        }
        for r in &self.roles {
            if r.id.is_empty() {
                return Err("a role has no id".into());
            }
            for f in r.fields.iter().chain(&self.settings) {
                if f.key.is_empty() {
                    return Err(format!("a field of {} has no key", r.id));
                }
            }
        }
        Ok(())
    }
}

/// The analyses there are, and files that couldn't be used.
#[derive(Debug, Clone, Default)]
pub struct Plugins {
    pub all: Vec<Plugin>,
    pub problems: Vec<String>,
}

impl Plugins {
    pub fn get(&self, id: &str) -> Option<&Plugin> {
        self.all.iter().find(|p| p.id == id)
    }
    /// Those that analyse this kind of sample.
    pub fn for_kind(&self, kind: &str) -> Vec<&Plugin> {
        self.all.iter().filter(|p| p.analyses(kind)).collect()
    }

    /// What is installed, from `<library>/plugins`. Nothing else is run: an analysis labtrack carries is live
    /// only once it has been installed, which is what gives it a pin.
    pub fn load(library: &Path) -> Plugins {
        let mut out = Plugins::default();
        let folder = library.join("plugins");
        let Ok(entries) = std::fs::read_dir(&folder) else { return out };
        let mut folders: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        folders.sort();
        for dir in folders {
            let name = dir.file_name().unwrap_or_default().to_string_lossy().to_string();
            let read_both = || -> std::result::Result<Plugin, String> {
                let yaml = std::fs::read_to_string(dir.join("plugin.yaml")).map_err(|e| e.to_string())?;
                let wasm = std::fs::read(dir.join("analysis.wasm")).map_err(|e| e.to_string())?;
                let mut p = read(&yaml, wasm, dir.to_string_lossy().to_string())?;
                p.pin = std::fs::read_to_string(dir.join("pin.yaml")).ok().and_then(|t| serde_saphyr::from_str(&t).ok());
                // A module that isn't the one the pin was made for: someone changed the file under labtrack.
                if let Some(pin) = &p.pin
                    && !pin.hash.is_empty()
                    && pin.hash != labdomain::github::hash_bytes(&p.wasm)
                {
                    return Err("analysis.wasm is not the one it is pinned to; install it again".into());
                }
                Ok(p)
            };
            match read_both() {
                Ok(p) => {
                    out.all.retain(|o| o.id != p.id);
                    out.all.push(p);
                }
                // A folder without the two files isn't an analysis; one with a damaged file is worth saying.
                Err(e) if !dir.join("plugin.yaml").exists() => {
                    out.problems.push(format!("plugins/{name}: no plugin.yaml ({e})"));
                }
                Err(e) => out.problems.push(format!("plugins/{name}: {e}")),
            }
        }
        out.all.sort_by_key(|p| p.name.to_lowercase());
        out
    }
}

fn read(yaml: &str, wasm: Vec<u8>, folder: String) -> std::result::Result<Plugin, String> {
    let mut p: Plugin = serde_saphyr::from_str(yaml.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    p.check()?;
    if wasm.len() > MOST_WASM {
        return Err("analysis.wasm is far too large to be one".into());
    }
    if !wasm.starts_with(b"\0asm") {
        return Err("analysis.wasm isn't a WebAssembly module".into());
    }
    (p.wasm, p.folder) = (wasm, folder);
    Ok(p)
}

/// Run an analysis over a job. Anything the module does wrong is an error here, never a crash.
pub fn run(plugin: &Plugin, job: &Job) -> Result<Outcome> {
    let text = serde_json::to_vec(job)?;
    let mut config = wasmi::Config::default();
    config.consume_fuel(true);
    let engine = wasmi::Engine::new(&config);
    let module = wasmi::Module::new(&engine, &plugin.wasm[..]).map_err(|e| broken(plugin, e))?;
    let mut store = wasmi::Store::new(&engine, ());
    store.set_fuel(STEPS).map_err(|e| broken(plugin, e))?;
    // Nothing is given to it: a module that asks for anything from outside can't even be started.
    let linker = wasmi::Linker::<()>::new(&engine);
    let instance = linker.instantiate_and_start(&mut store, &module).map_err(|e| broken(plugin, e))?;
    let memory = match instance.get_export(&store, "memory") {
        Some(wasmi::Extern::Memory(m)) => m,
        _ => return Err(broken(plugin, "it has no memory")),
    };
    let alloc = instance.get_typed_func::<i32, i32>(&store, "labtrack_alloc").map_err(|e| broken(plugin, e))?;
    let run = instance.get_typed_func::<(i32, i32), i32>(&store, "labtrack_run").map_err(|e| broken(plugin, e))?;

    let at = alloc.call(&mut store, text.len() as i32).map_err(|e| stopped(plugin, e))?;
    memory.write(&mut store, at as usize, &text).map_err(|e| broken(plugin, e))?;
    let answer = run.call(&mut store, (at, text.len() as i32)).map_err(|e| stopped(plugin, e))?;

    let data = memory.data(&store);
    let at = answer.max(0) as usize;
    let Some(header) = data.get(at..at + 4) else { return Err(broken(plugin, "its answer is nowhere")) };
    let len = u32::from_le_bytes(header.try_into().unwrap_or_default()) as usize;
    let Some(bytes) = data.get(at + 4..at + 4 + len) else { return Err(broken(plugin, "its answer is cut off")) };
    serde_json::from_slice(bytes).map_err(|e| broken(plugin, format!("labtrack can't read its answer: {e}")))
}

fn broken(plugin: &Plugin, why: impl std::fmt::Display) -> crate::Error {
    crate::Error::Rule(format!("The analysis {} is damaged or made for a newer labtrack: {why}", plugin.name))
}
fn stopped(plugin: &Plugin, e: wasmi::Error) -> crate::Error {
    let text = e.to_string();
    if text.contains("fuel") || text.contains("resource") {
        return crate::Error::Rule(format!("{} took too long and was stopped.", plugin.name));
    }
    crate::Error::Rule(format!("{} stopped: {text}", plugin.name))
}

/// Read a plugin from a folder, to add it to the lab's library.
pub fn read_folder(dir: &Path) -> Result<Plugin> {
    let yaml = std::fs::read_to_string(dir.join("plugin.yaml"))?;
    let wasm = std::fs::read(dir.join("analysis.wasm"))?;
    match read(&yaml, wasm, dir.to_string_lossy().to_string()) {
        Ok(p) => Ok(p),
        Err(e) => refuse!("{}: {e}", dir.display()),
    }
}

/// One of the analyses labtrack carries, as the installer offers it.
#[derive(Debug, Clone, PartialEq)]
pub struct Offered {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: u32,
    /// Installed here already, and whether it is the same one labtrack carries.
    pub installed: Option<Pin>,
}

/// What labtrack carries, in the order to offer it, saying which are installed already.
pub fn carried(library: &Path) -> Vec<Offered> {
    let have = Plugins::load(library);
    CARRIED
        .iter()
        .filter_map(|(id, yaml, wasm)| {
            let p = read(yaml, wasm.to_vec(), String::new()).ok()?;
            Some(Offered {
                id: (*id).into(),
                name: p.name,
                description: p.description,
                version: p.version,
                installed: have.get(id).map(|o| o.pin.clone().unwrap_or_default()),
            })
        })
        .collect()
}

/// Put one of the analyses labtrack carries into the library, pinned to the commit labtrack was built from.
pub fn install_carried(library: &Path, id: &str, day: &str) -> Result<Plugin> {
    let Some((_, yaml, wasm)) = CARRIED.iter().find(|(c, _, _)| *c == id) else {
        refuse!("labtrack doesn't carry an analysis called {id}");
    };
    let pin = Pin {
        repo: HOME.into(),
        commit: BUILT_AT.into(),
        path: format!("library/plugins/{id}"),
        hash: labdomain::github::hash_bytes(wasm),
        version: 0,
        installed: day.into(),
        carried: true,
        changed: BUILT_CHANGED,
    };
    install(library, id, yaml, wasm, pin)
}

/// Write an analysis into the library with its pin, replacing whatever was there under that id.
///
/// It is read back before it is kept, so a module that isn't one never becomes an installed analysis.
pub fn install(library: &Path, id: &str, yaml: &str, wasm: &[u8], pin: Pin) -> Result<Plugin> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        refuse!("{id:?} isn't a name an analysis can have");
    }
    let mut plugin = read(yaml, wasm.to_vec(), String::new()).map_err(|e| crate::Error::Rule(format!("{id}: {e}")))?;
    if plugin.id != id {
        refuse!("that folder holds {}, not {id}", plugin.id);
    }
    let mut pin = Pin { hash: labdomain::github::hash_bytes(wasm), version: plugin.version, ..pin };
    if pin.repo.is_empty() {
        pin.commit = String::new();
    }
    let dir = library.join("plugins").join(id);
    std::fs::create_dir_all(&dir)?;
    std::fs::write(dir.join("plugin.yaml"), yaml)?;
    std::fs::write(dir.join("analysis.wasm"), wasm)?;
    std::fs::write(dir.join("pin.yaml"), serde_saphyr::to_string(&pin).map_err(|e| crate::Error::Rule(e.to_string()))?)?;
    (plugin.folder, plugin.pin) = (dir.to_string_lossy().to_string(), Some(pin));
    Ok(plugin)
}

/// Take an analysis out of the library. What it worked out stays recorded, pin and all.
pub fn remove(library: &Path, id: &str) -> Result<()> {
    let dir = library.join("plugins").join(id);
    if !dir.join("plugin.yaml").exists() {
        refuse!("{id} isn't installed");
    }
    for file in ["plugin.yaml", "analysis.wasm", "pin.yaml"] {
        let _ = std::fs::remove_file(dir.join(file));
    }
    // Only if nothing else of the lab's is in there.
    let _ = std::fs::remove_dir(&dir);
    Ok(())
}

/// An analysis in a repository, at one commit: its declaration and its module.
pub fn fetch(repo: &labdomain::github::Repo, path: &str, commit: &str) -> Result<(String, Vec<u8>)> {
    let said = |e: labdomain::github::Error| crate::Error::Rule(e.to_string());
    let path = path.trim_matches('/');
    let Some(yaml) = repo.file_at(&format!("{path}/plugin.yaml"), commit).map_err(said)? else {
        refuse!("{}/{path} has no plugin.yaml at {}", repo.name, short(commit));
    };
    let Some(wasm) = repo.file_at(&format!("{path}/analysis.wasm"), commit).map_err(said)? else {
        refuse!("{}/{path} has no analysis.wasm at {}", repo.name, short(commit));
    };
    let Ok(yaml) = String::from_utf8(yaml) else { refuse!("{path}/plugin.yaml isn't text") };
    Ok((yaml, wasm))
}

/// The newest commit that changed an analysis's folder in a repository.
pub fn newest(repo: &labdomain::github::Repo, path: &str) -> Result<Option<String>> {
    repo.latest(path.trim_matches('/')).map_err(|e| crate::Error::Rule(e.to_string()))
}

/// Install an analysis from a repository, at the commit asked for, or at the newest where none is.
pub fn install_from(library: &Path, repo: &labdomain::github::Repo, path: &str, commit: Option<&str>, day: &str) -> Result<Plugin> {
    let commit = match commit {
        Some(c) if !c.trim().is_empty() => c.trim().to_string(),
        _ => match newest(repo, path)? {
            Some(c) => c,
            None => refuse!("{} has nothing in {}", repo.name, path),
        },
    };
    let (yaml, wasm) = fetch(repo, path, &commit)?;
    let id = serde_saphyr::from_str::<Plugin>(yaml.trim_start_matches('\u{feff}'))
        .map_err(|e| crate::Error::Rule(format!("{path}/plugin.yaml: {e}")))?
        .id;
    let pin = Pin { repo: repo.name.clone(), commit, path: path.trim_matches('/').into(), installed: day.into(), ..Default::default() };
    install(library, &id, &yaml, &wasm, pin)
}

/// What is newer than what is installed: the analysis, the commit it is pinned to, and the one in the repository.
#[derive(Debug, Clone, PartialEq)]
pub struct Newer {
    pub id: String,
    pub name: String,
    pub pin: Pin,
    pub commit: String,
}

/// Ask a repository whether any of the analyses pinned to it have moved on. Reads only.
pub fn look_for_newer(plugins: &Plugins, repo: &labdomain::github::Repo) -> (Vec<Newer>, Vec<String>) {
    let (mut newer, mut problems) = (vec![], vec![]);
    for p in &plugins.all {
        let Some(pin) = p.pin.clone().filter(|pin| pin.repo.eq_ignore_ascii_case(&repo.name) && !pin.path.is_empty()) else {
            continue;
        };
        match newest(repo, &pin.path) {
            Ok(Some(commit)) if commit != pin.commit => {
                newer.push(Newer { id: p.id.clone(), name: p.name.clone(), pin, commit });
            }
            Ok(_) => {}
            Err(e) => problems.push(format!("{}: {e}", p.name)),
        }
    }
    (newer, problems)
}

fn short(commit: &str) -> String {
    commit.chars().take(7).collect()
}
