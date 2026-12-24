//! Analyses: what an analysis asks for, and running it.
//!
//! An analysis is a folder with `plugin.yaml` (what it is, what a person marks on the plate, its settings) and
//! `analysis.wasm` (the arithmetic). The ones that come with labtrack are built into it; the lab's own go in
//! `library/plugins/<id>/`. A new analysis needs no new labtrack.
//!
//! The module runs in WebAssembly with nothing but the job it is given: no files, no network, no clock, and it is
//! stopped if it runs too long. So an analysis from elsewhere can be read, and run, without trusting it.

use crate::{Result, error::refuse};
/// `Was`: a condition a sample was under, as an analysis is given it (labtrack's own `Condition` is the definition).
pub use labtrack_plugin_api::{Bar, Chart, Condition as Was, Curve, Dot, Figure, Input, Job, Mark, Outcome, Point, Table};
use serde::{Deserialize, Serialize};
use std::path::Path;

macro_rules! built_in {
    ($($id:literal),+) => {
        &[$((
            $id,
            include_str!(concat!("../../../library/plugins/", $id, "/plugin.yaml")),
            include_bytes!(concat!("../../../library/plugins/", $id, "/analysis.wasm")),
        ),)+]
    };
}
type BuiltIn = (&'static str, &'static str, &'static [u8]);
const BUILT_IN: &[BuiltIn] = built_in!["qpcr", "bca", "plaque"];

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
    /// Where it came from: empty for the ones built in.
    #[serde(skip)]
    pub folder: String,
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

    /// The built-in analyses, and the lab's own from `<library>/plugins`. One of the lab's with a built-in's id
    /// takes its place.
    pub fn load(library: &Path) -> Plugins {
        let mut out = Plugins::default();
        for (id, yaml, wasm) in BUILT_IN {
            match read(yaml, wasm.to_vec(), String::new()) {
                Ok(p) => out.all.push(p),
                Err(e) => panic!("built-in analysis {id}: {e}"),
            }
        }
        let folder = library.join("plugins");
        let Ok(entries) = std::fs::read_dir(&folder) else { return out };
        let mut folders: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        folders.sort();
        for dir in folders {
            let name = dir.file_name().unwrap_or_default().to_string_lossy().to_string();
            let read_both = || -> std::result::Result<Plugin, String> {
                let yaml = std::fs::read_to_string(dir.join("plugin.yaml")).map_err(|e| e.to_string())?;
                let wasm = std::fs::read(dir.join("analysis.wasm")).map_err(|e| e.to_string())?;
                read(&yaml, wasm, dir.to_string_lossy().to_string())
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
