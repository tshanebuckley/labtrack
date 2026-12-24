//! The library: what labtrack can track and record. Built-in JSON files, and the lab's own in its
//! `library` folder: a file there with a built-in's id takes its place, any other adds to them.

use crate::condition::{Condition, Field, FieldKind};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::Path;

/// "tracks" is what "graphs" was called before 0.4. A lab's loose files go in these, beside the modules.
const FOLDERS: [&str; 6] = ["conditions", "vessels", "samples", "graphs", "tracks", "storage"];
const RECAP: &str = include_str!("../../../library/recap.json");

/// A graph template (`graphs/*.yaml`): what is tracked, and the steps it can take. It has versions: a graph
/// keeps the one it was started with until someone moves it to another.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackKind {
    pub id: String,
    pub name: String,
    #[serde(default = "one")]
    pub version: u32,
    /// Things are counted (organoids in a dish): what is moved or fixed is taken off what remains.
    pub counted: bool,
    /// It has an age in days ("Day" on the worksheet).
    pub age: bool,
    pub passages: bool,
    /// Conditions asked for once, at the start (cell line, organoid type).
    pub about: Vec<String>,
    /// The vessel offered first.
    pub vessel: String,
    /// What can be taken: names of `samples` files ("cdna@1"; without a number, the latest), or whole definitions.
    /// None listed: every sample that fits.
    pub steps: Vec<Step>,
    /// The sample it starts with, where it isn't a culture (a qPCR run).
    pub starts: Option<String>,
    /// Samples of other graphs that go into it.
    pub inputs: Vec<String>,
    pub order: i64,
}
fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Step {
    Named(String),
    Whole(Box<Sample>),
}

impl TrackKind {
    /// Its steps, once the library has looked them up.
    pub fn samples(&self) -> impl Iterator<Item = &Sample> {
        self.steps.iter().filter_map(|s| match s {
            Step::Whole(s) => Some(s.as_ref()),
            Step::Named(_) => None,
        })
    }
    pub fn sample(&self, id: &str) -> Option<&Sample> {
        self.samples().find(|s| s.id == id)
    }
    /// What can be taken from a vessel (`from`: "vessel") or a sample (its id).
    pub fn samples_from(&self, from: &str) -> Vec<&Sample> {
        self.samples().filter(|s| s.from.iter().any(|f| f == from)).collect()
    }
    /// What makes it another template: all but how it is described and listed.
    fn essence(&self) -> serde_json::Value {
        let mut v = serde_json::to_value(self).unwrap_or_default();
        let plain = |v: &mut serde_json::Value| {
            for key in ["description", "order"] {
                v.as_object_mut().map(|o| o.remove(key));
            }
        };
        plain(&mut v);
        v["steps"].as_array_mut().into_iter().flatten().for_each(plain);
        v
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    #[default]
    Dish,
    Flask,
    Plate,
}

/// What cultures grow in (`vessels/*.yaml`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Vessel {
    pub id: String,
    pub name: String,
    pub prefix: String,
    pub form: Form,
    pub rows: usize,
    pub cols: usize,
    /// Track kinds it is for; empty: all.
    #[serde(rename = "for")]
    pub for_tracks: Vec<String>,
    pub order: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Takes {
    /// Nothing: the source goes on as it was (imaging, sections off a block).
    #[default]
    None,
    /// A number of organoids where they are counted; elsewhere the whole well or vessel.
    Count,
    /// The whole well or vessel.
    All,
}

/// What can be taken from a culture or another sample (`samples/*.yaml`). A change to what is asked is a new version.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sample {
    pub id: String,
    #[serde(default = "one")]
    pub version: u32,
    pub name: String,
    pub description: String,
    pub prefix: String,
    /// How it is drawn: tube, block, slide, coverslip, image, run.
    pub form: String,
    /// What it is taken from: "vessel" or sample ids.
    pub from: Vec<String>,
    #[serde(rename = "for")]
    pub for_tracks: Vec<String>,
    pub takes: Takes,
    /// Several can be made at once (slides from a block, vials from a flask).
    pub copies: bool,
    /// Several wells may go into one.
    pub pool: bool,
    /// Taking it is the fixation (gives the "date fixed").
    pub fixes: bool,
    /// Only from wells with a coverslip.
    pub coverslip: bool,
    /// Is kept frozen: which unit and box it is in has to be said.
    pub frozen: bool,
    /// Can be put back into culture (a frozen vial).
    pub seeds: bool,
    /// Is a thing kept somewhere (an image is not).
    #[serde(default = "yes")]
    pub stored: bool,
    /// The condition that says how it is stained; none: it isn't.
    pub stain: Option<String>,
    /// Parts of it that are stained apart (a slide's left, middle, right).
    pub regions: Vec<String>,
    pub fields: Vec<Field>,
    pub order: i64,
}
fn yes() -> bool {
    true
}

/// A freezer, fridge or tank (`storage/*.json`). A lab has its own, so none is built in.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StorageUnit {
    /// What is written on it: "FRZ-2".
    pub id: String,
    pub name: String,
    /// In °C.
    pub temperature: f64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

impl StorageUnit {
    /// "FRZ-2 · Hall freezer (-80 °C)"
    pub fn title(&self) -> String {
        let name = if self.name.is_empty() { String::new() } else { format!(" · {}", self.name) };
        format!("{}{name} ({} °C)", self.id, self.temperature)
    }
    fn file(&self) -> String {
        format!("unit_{}.json", self.id.to_lowercase())
    }
}

/// One of recap's metadata fields, and where it comes from (`recap.json`).
#[derive(Debug, Clone, Deserialize)]
pub struct RecapField {
    pub field: String,
    pub from: String,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub dpi: bool,
    /// Hours from that condition to fixation, from the entries' times.
    #[serde(default)]
    pub hours: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Library {
    pub conditions: Vec<Condition>,
    pub vessels: Vec<Vessel>,
    /// The latest version of each, and all there are.
    pub samples: Vec<Sample>,
    all_samples: Vec<Sample>,
    /// Graph templates, their steps looked up: the latest version of each, and all there are.
    pub tracks: Vec<TrackKind>,
    all_tracks: Vec<TrackKind>,
    pub storage: Vec<StorageUnit>,
    pub recap: Vec<RecapField>,
    /// Files that could not be used, and why. The rest of the library still works.
    pub problems: Vec<String>,
    /// The modules it was read from, each with what it is pinned to.
    pub modules: crate::module::Modules,
}

trait Entry: DeserializeOwned {
    fn id(&self) -> &str;
    fn version(&self) -> u32 {
        1
    }
    fn check(&self) -> Result<(), String> {
        Ok(())
    }
}
impl Entry for Condition {
    fn id(&self) -> &str {
        &self.id
    }
}
impl Entry for Vessel {
    fn id(&self) -> &str {
        &self.id
    }
    fn check(&self) -> Result<(), String> {
        check_prefix(&self.prefix)?;
        match self.form == Form::Plate && !((1..=26).contains(&self.rows) && (1..=48).contains(&self.cols)) {
            true => Err("a plate needs rows (1 to 26) and cols (1 to 48)".into()),
            false => Ok(()),
        }
    }
}
impl Entry for Sample {
    fn id(&self) -> &str {
        &self.id
    }
    fn version(&self) -> u32 {
        self.version
    }
    fn check(&self) -> Result<(), String> {
        check_prefix(&self.prefix)
    }
}
impl Entry for TrackKind {
    fn id(&self) -> &str {
        &self.id
    }
    fn version(&self) -> u32 {
        self.version
    }
    fn check(&self) -> Result<(), String> {
        for step in &self.steps {
            if let Step::Whole(s) = step {
                s.check()?;
            }
        }
        Ok(())
    }
}
impl Entry for StorageUnit {
    fn id(&self) -> &str {
        &self.id
    }
    fn check(&self) -> Result<(), String> {
        if self.id.len() > 40 || !self.id.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
            return Err("a storage unit's ID: up to 40 letters, digits, '.', '_' or '-' (e.g. FRZ-2)".into());
        }
        match self.temperature.is_finite() && (-273.0..=100.0).contains(&self.temperature) {
            true => Ok(()),
            false => Err("temperature: in °C".into()),
        }
    }
}
/// A code is prefix + number, so the prefix must not end in one.
fn check_prefix(p: &str) -> Result<(), String> {
    match !p.is_empty() && p.chars().all(|c| c.is_ascii_uppercase()) {
        true => Ok(()),
        false => Err("prefix: capital letters (e.g. \"SL\")".into()),
    }
}

fn put<T: Entry>(list: &mut Vec<T>, text: &str) -> Result<(), String> {
    let text = text.trim_start_matches('\u{feff}');
    // (JSON is read as such: YAML's readers differ on its fine points.)
    let new: T = match text.trim_start().starts_with('{') {
        true => serde_json::from_str(text).map_err(|e| e.to_string())?,
        false => serde_saphyr::from_str(text).map_err(|e| e.to_string())?,
    };
    if new.id().is_empty() {
        return Err("it has no \"id\"".into());
    }
    if new.version() == 0 {
        return Err("version: 1 or more".into());
    }
    new.check()?;
    match list.iter_mut().find(|x| x.id() == new.id() && x.version() == new.version()) {
        Some(old) => *old = new,
        None => list.push(new),
    }
    Ok(())
}

impl Library {
    /// What labtrack carries, without installing any of it: the library a lab has once every module is in.
    /// A lab's own library is read with [`Library::load`], which holds only what is installed.
    pub fn built_in() -> Self {
        let mut lib = Self::default();
        for (dir, text) in crate::module::carried_library() {
            lib.add(dir, text).unwrap_or_else(|e| panic!("a module labtrack carries: {dir}: {e}"));
        }
        lib.set_recap(RECAP).expect("built-in recap.json");
        lib.sort();
        lib.look_up();
        lib
    }

    /// What the installed modules hold, and the lab's own loose files. A folder that isn't there adds nothing.
    pub fn load(folder: &Path) -> Self {
        let mut lib = Self::default();
        // What recap is told about a slide is labtrack's own mapping, not a module's; the lab can replace it.
        lib.set_recap(RECAP).expect("recap.json");
        let modules = crate::module::Modules::load(folder);
        lib.problems.extend(modules.problems.iter().cloned());
        for m in &modules.all {
            for kind in crate::module::KINDS {
                for name in m.holds.get(kind).into_iter().flatten() {
                    let file = m.folder.join(kind).join(name);
                    let done = std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|t| lib.add(kind, &t));
                    if let Err(e) = done {
                        lib.problems.push(format!("{}/{kind}/{name}: {e}", m.id));
                    }
                }
            }
        }
        lib.modules = modules;
        for dir in FOLDERS {
            let Ok(files) = std::fs::read_dir(folder.join(dir)) else { continue };
            let mut files: Vec<_> = files
                .flatten()
                .map(|f| f.path())
                .filter(|p| p.extension().is_some_and(|e| e == "json" || e == "yaml" || e == "yml"))
                .collect();
            files.sort();
            for file in files {
                let done = std::fs::read_to_string(&file).map_err(|e| e.to_string()).and_then(|t| lib.add(dir, &t));
                if let Err(e) = done {
                    lib.problems.push(format!("{dir}/{}: {e}", file.file_name().unwrap_or_default().to_string_lossy()));
                }
            }
        }
        if let Ok(text) = std::fs::read_to_string(folder.join("recap.json"))
            && let Err(e) = lib.set_recap(&text)
        {
            lib.problems.push(format!("recap.json: {e}"));
        }
        lib.sort();
        lib.look_up();
        lib.check_links();
        lib
    }

    /// Make the lab's folder, with a note on how to use it.
    /// Make the library folder, and put in what has to be there.
    ///
    /// `core` goes in on a fresh one, because nothing can be tracked without its vessels and samples; the rest
    /// are offered. A folder from before modules gets every module labtrack carries, so that a lab that is
    /// already tracking goes on as it was.
    pub fn prepare(folder: &Path) -> std::io::Result<()> {
        let fresh = !folder.join("README.txt").exists();
        for dir in FOLDERS.iter().filter(|d| **d != "tracks") {
            std::fs::create_dir_all(folder.join(dir))?;
        }
        std::fs::create_dir_all(folder.join(crate::module::UNDER))?;
        std::fs::write(folder.join("README.txt"), include_str!("../../../library/README.txt"))?;
        let have = crate::module::Modules::load(folder);
        let day = crate::event::When::now().date.to_string();
        // An analysis of 0.9 lived in plugins/<id>; its module holds it now.
        let was_there: Vec<String> = std::fs::read_dir(folder.join("plugins"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        for id in crate::module::carried_ids() {
            let wanted = id == crate::module::CORE || !fresh || was_there.iter().any(|w| w == id);
            if wanted && have.get(id).is_none() {
                // (A module that can't be put in is a problem for the library to report, not for opening.)
                let _ = crate::module::install_carried(folder, id, &day);
            }
        }
        let _ = std::fs::remove_dir_all(folder.join("plugins"));
        Ok(())
    }

    fn add(&mut self, dir: &str, text: &str) -> Result<(), String> {
        match dir {
            "conditions" => put(&mut self.conditions, text),
            "vessels" => put(&mut self.vessels, text),
            "samples" => put(&mut self.all_samples, text),
            "storage" => put(&mut self.storage, text),
            _ => put(&mut self.all_tracks, text),
        }
    }

    fn set_recap(&mut self, text: &str) -> Result<(), String> {
        #[derive(Deserialize)]
        struct File {
            fields: Vec<RecapField>,
        }
        self.recap = serde_json::from_str::<File>(text).map_err(|e| e.to_string())?.fields;
        Ok(())
    }

    fn sort(&mut self) {
        self.vessels.sort_by_key(|v| v.order);
        self.all_samples.sort_by_key(|s| (s.order, s.version));
        self.all_tracks.sort_by_key(|t| (t.order, t.version));
        self.storage.sort_by_key(|u| u.id.to_lowercase());
    }

    /// Give each graph template its steps' definitions, and find the latest versions.
    fn look_up(&mut self) {
        fn latest<T: Entry + Clone>(all: &[T]) -> Vec<T> {
            let newest = |x: &&T| !all.iter().any(|y| y.id() == x.id() && y.version() > x.version());
            all.iter().filter(newest).cloned().collect()
        }
        self.samples = latest(&self.all_samples);
        let mut problems = vec![];
        for t in &mut self.all_tracks {
            if t.steps.is_empty() && t.starts.is_none() {
                let fits = |s: &&Sample| !s.from.is_empty() && (s.for_tracks.is_empty() || s.for_tracks.contains(&t.id));
                t.steps = self.samples.iter().filter(fits).map(|s| Step::Whole(Box::new(s.clone()))).collect();
            }
            // What it starts with is one of its steps, so that the template says all there is to it.
            if let Some(first) = t.starts.clone().filter(|f| t.sample(f).is_none()) {
                t.steps.push(Step::Named(first));
            }
            let title = format!("graph {}, version {}", t.id, t.version);
            t.steps.retain_mut(|step| {
                let Step::Named(name) = step else { return true };
                let (id, version) = match name.split_once('@') {
                    Some((id, v)) => (id, v.parse::<u32>().ok()),
                    None => (name.as_str(), self.samples.iter().find(|s| s.id == *name).map(|s| s.version)),
                };
                match self.all_samples.iter().find(|s| s.id == id && Some(s.version) == version) {
                    Some(s) => *step = Step::Whole(Box::new(s.clone())),
                    None => {
                        problems.push(format!("{title}: steps names a sample {name:?} that isn't there"));
                        return false;
                    }
                }
                true
            });
        }
        self.problems.extend(problems);
        self.tracks = latest(&self.all_tracks);
    }

    /// Use the templates graphs were started with, as they were then: a file that changed since without a new
    /// version number is named, and doesn't change them.
    pub fn adopt(&mut self, kept: Vec<TrackKind>) {
        for old in kept {
            match self.all_tracks.iter_mut().find(|t| t.id == old.id && t.version == old.version) {
                Some(now) if now.essence() == old.essence() => {}
                Some(now) => {
                    self.problems.push(format!(
                        "graph {}, version {}: it (or one of its steps) changed, but graphs were started with this version. They keep it as \
                         it was. Give the changed one a new version number to use it.",
                        old.id, old.version
                    ));
                    *now = old;
                }
                None => self.all_tracks.push(old),
            }
        }
        self.all_tracks.sort_by_key(|t| (t.order, t.version));
        let all = &self.all_tracks;
        self.tracks = all.iter().filter(|t| !all.iter().any(|o| o.id == t.id && o.version > t.version)).cloned().collect();
    }

    /// Names in one file that no other file has.
    fn check_links(&mut self) {
        let mut missing = vec![];
        for c in &self.conditions {
            for f in c.fields.iter().filter(|f| f.kind == FieldKind::Items) {
                let id = f.condition.as_deref().unwrap_or("");
                if self.condition(id).is_none() {
                    missing.push(format!("condition {}: field {} names a condition {id:?} that isn't there", c.id, f.key));
                }
            }
        }
        for s in &self.all_samples {
            if let Some(id) = s.stain.as_deref().filter(|id| self.condition(id).is_none()) {
                missing.push(format!("sample {}: stain names a condition {id:?} that isn't there", s.id));
            }
            for id in s.from.iter().filter(|f| *f != "vessel" && self.sample(f).is_none()) {
                missing.push(format!("sample {}: from names a sample {id:?} that isn't there", s.id));
            }
        }
        for t in &self.all_tracks {
            for id in t.about.iter().filter(|c| self.condition(c).is_none()) {
                missing.push(format!("graph {}: about names a condition {id:?} that isn't there", t.id));
            }
        }
        for t in &self.all_tracks {
            for id in t.starts.iter().chain(&t.inputs).filter(|s| self.sample(s).is_none()) {
                missing.push(format!("graph {}: names a sample {id:?} that isn't there", t.id));
            }
        }
        for s in &self.samples {
            let used = self.all_tracks.iter().any(|t| t.sample(&s.id).is_some() || t.starts.as_ref() == Some(&s.id));
            if !used {
                missing.push(format!("sample {}: no graph lists it in its steps, so it can't be taken", s.id));
            }
        }
        self.problems.extend(missing);
    }

    /// Whether a file's text can be used in this folder of the library.
    pub fn check_file(dir: &str, text: &str) -> Result<(), String> {
        Library::default().add(dir, text)
    }

    pub fn unit(&self, id: &str) -> Option<&StorageUnit> {
        self.storage.iter().find(|u| u.id.eq_ignore_ascii_case(id))
    }

    /// Add a storage unit, or change the one with its ID: its file in the lab's folder, and here.
    pub fn save_unit(&mut self, folder: &Path, unit: StorageUnit) -> crate::Result<()> {
        if unit.id.is_empty() {
            return Err(crate::Error::Rule("Give the storage unit an ID".into()));
        }
        unit.check().map_err(crate::Error::Rule)?;
        std::fs::create_dir_all(folder.join("storage"))?;
        std::fs::write(folder.join("storage").join(unit.file()), serde_json::to_string_pretty(&unit)?)?;
        self.storage.retain(|u| !u.id.eq_ignore_ascii_case(&unit.id));
        self.storage.push(unit);
        self.sort();
        Ok(())
    }

    pub fn condition(&self, id: &str) -> Option<&Condition> {
        self.conditions.iter().find(|c| c.id == id)
    }
    pub fn vessel(&self, id: &str) -> Option<&Vessel> {
        self.vessels.iter().find(|v| v.id == id)
    }
    pub fn sample(&self, id: &str) -> Option<&Sample> {
        self.samples.iter().find(|s| s.id == id)
    }
    /// The latest version of a graph template.
    pub fn track(&self, id: &str) -> Option<&TrackKind> {
        self.tracks.iter().find(|t| t.id == id)
    }
    pub fn template(&self, id: &str, version: u32) -> Option<&TrackKind> {
        self.all_tracks.iter().find(|t| t.id == id && t.version == version)
    }
    /// A sample as one of its versions has it: the library's, or that of a graph that was started with it.
    pub fn sample_version(&self, id: &str, version: u32) -> Option<&Sample> {
        let is = |s: &&Sample| s.id == id && s.version.max(1) == version;
        self.all_tracks.iter().flat_map(|t| t.samples()).find(is).or_else(|| self.all_samples.iter().find(is))
    }
    /// Every version of a sample's definition.
    pub fn versions_of(&self, id: &str) -> Vec<&Sample> {
        self.all_samples.iter().filter(|s| s.id == id).collect()
    }
    /// Is only part of other conditions (an agent of a treatment).
    pub fn is_part(&self, id: &str) -> bool {
        self.conditions.iter().flat_map(|c| &c.fields).any(|f| f.condition.as_deref() == Some(id))
    }
    /// What a field of a condition (or of the lists inside it) can be chosen from; without a key, its own options.
    pub fn options(&self, condition: &str, key: &str) -> Vec<String> {
        fn look(lib: &Library, c: &Condition, key: &str, depth: usize) -> Vec<String> {
            let key = if key.is_empty() { crate::condition::VALUE } else { key };
            for f in c.fields() {
                if f.key == key && f.kind != FieldKind::Items {
                    return f.options.iter().map(|o| o.value.clone()).collect();
                }
                let child = f.condition.as_deref().filter(|_| depth < 4).and_then(|id| lib.condition(id));
                if let Some(found) = child.map(|c| look(lib, c, key, depth + 1)).filter(|o| !o.is_empty()) {
                    return found;
                }
            }
            vec![]
        }
        self.condition(condition).map(|c| look(self, c, key, 0)).unwrap_or_default()
    }
    /// The versions of a graph template, the oldest first.
    pub fn versions(&self, id: &str) -> Vec<u32> {
        self.all_tracks.iter().filter(|t| t.id == id).map(|t| t.version).collect()
    }

    /// Conditions that can be applied to a culture: all but parts of others (an agent), those asked for
    /// at the start (cell line) and stains.
    pub fn applicable(&self) -> Vec<&Condition> {
        let part = |id: &str| self.conditions.iter().flat_map(|c| &c.fields).any(|f| f.condition.as_deref() == Some(id));
        let about = |id: &str| self.tracks.iter().any(|t| t.about.iter().any(|a| a == id));
        let stain = |id: &str| self.samples.iter().any(|s| s.stain.as_deref() == Some(id));
        let mut out: Vec<&Condition> = self.conditions.iter().filter(|c| !part(&c.id) && !about(&c.id) && !stain(&c.id)).collect();
        out.sort_by_key(|c| (c.order, c.name.to_lowercase()));
        out
    }

    pub fn vessels_for(&self, track: &str) -> Vec<&Vessel> {
        self.vessels.iter().filter(|v| v.for_tracks.is_empty() || v.for_tracks.iter().any(|t| t == track)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_ins_agree_with_each_other() {
        let mut lib = Library::built_in();
        lib.check_links();
        assert_eq!(lib.problems, Vec::<String>::new());
        let ids: Vec<_> = lib.applicable().iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["medium", "virus_infection", "treatment"]);
        // Every library file of every module folder is carried: one left out would be missing from a fresh
        // labtrack, and nobody would notice until a graph couldn't be started.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library/modules");
        let carried = crate::module::carried_library();
        for dir in crate::module::KINDS {
            let on_disk: usize =
                std::fs::read_dir(&root).unwrap().flatten().map(|m| std::fs::read_dir(m.path().join(dir)).map_or(0, |f| f.count())).sum();
            assert_eq!(on_disk, carried.iter().filter(|(k, _)| *k == dir).count(), "{dir}");
        }
    }

    #[test]
    fn graph_templates_have_versions() {
        let tmp = tempfile::tempdir().unwrap();
        Library::prepare(tmp.path()).unwrap();
        let steps = |lib: &Library, v| lib.template("culture", v).unwrap().samples().map(|s| s.id.clone()).collect::<Vec<_>>();
        let lib = Library::load(tmp.path());
        assert_eq!((lib.versions("culture"), lib.track("culture").unwrap().version), (vec![1, 2, 3], 3));
        assert!(!steps(&lib, 1).contains(&"cdna".into()) && steps(&lib, 2).contains(&"cdna".into()));
        // The lab's own: a new version with a step written out in it, and a changed step under its old number.
        std::fs::write(
            tmp.path().join("graphs/culture@4.yaml"),
            "id: culture\nversion: 4\nname: Cell culture\nabout: [cell_line]\nsteps:\n  - rna_lysate@1\n  - id: dna\n    name: DNA\n    prefix: DN\n    from: [vessel]\n    fields: [{key: kit, label: Kit}]\n",
        )
        .unwrap();
        let mut new = Library::load(tmp.path());
        assert_eq!(new.problems, Vec::<String>::new());
        assert_eq!(steps(&new, 4), ["rna_lysate", "dna"]);
        let kept = serde_json::to_string(lib.template("culture", 1).unwrap()).unwrap();
        let mut kept: TrackKind = serde_json::from_str(&kept).unwrap();
        new.adopt(vec![kept.clone()]);
        assert_eq!(new.problems, Vec::<String>::new());
        kept.passages = false;
        new.adopt(vec![kept]);
        assert!(new.problems[0].contains("new version number") && !new.template("culture", 1).unwrap().passages);
    }

    #[test]
    fn a_lab_file_adds_or_replaces_and_a_bad_one_is_named() {
        let tmp = tempfile::tempdir().unwrap();
        Library::prepare(tmp.path()).unwrap();
        let put = |f: &str, t: &str| std::fs::write(tmp.path().join(f), t).unwrap();
        put("vessels/plate_96.json", r#"{"id":"plate_96","name":"96-well plate","prefix":"P","form":"plate","rows":8,"cols":12}"#);
        put("vessels/plate_6.json", r#"{"id":"plate_6","name":"Our 6-well","prefix":"P","form":"plate","rows":2,"cols":3}"#);
        put("samples/dna.json", r#"{"id":"dna","name":"DNA","prefix":"DN","from":["vessle"],"takes":"count"}"#);
        put("conditions/genotype.json", r#"{"id":"genotype","name":"Genotype","kind":"set","options":["WT"],"somethingNew":1}"#);
        put("conditions/bad.json", "{");
        put("vessels/bad.json", r#"{"id":"x","name":"x","prefix":"P","form":"plate"}"#);
        let lib = Library::load(tmp.path());
        assert_eq!(lib.vessel("plate_96").unwrap().cols, 12);
        assert_eq!(lib.vessel("plate_6").unwrap().name, "Our 6-well");
        assert!(lib.applicable().iter().any(|c| c.id == "genotype"));
        assert_eq!(lib.problems.len(), 4, "{:?}", lib.problems);
    }

    #[test]
    fn storage_units_are_files_of_the_lab() {
        let tmp = tempfile::tempdir().unwrap();
        let mut lib = Library::load(tmp.path());
        let unit = |id: &str, temperature| StorageUnit { id: id.into(), name: "Hall".into(), temperature, note: String::new() };
        lib.save_unit(tmp.path(), unit("FRZ-2", -80.)).unwrap();
        lib.save_unit(tmp.path(), unit("frz-2", -75.)).unwrap(); // (the same one, changed)
        for bad in [unit("", 0.), unit("a/b", 0.), unit("X", f64::NAN), unit("X", -300.)] {
            assert!(lib.save_unit(tmp.path(), bad).is_err());
        }
        assert_eq!(Library::load(tmp.path()).storage, [unit("frz-2", -75.)]);
        assert_eq!(lib.unit("FRZ-2").unwrap().title(), "frz-2 · Hall (-75 °C)");
    }

    /// A lab can drop LabelForge's own condition files in as they are.
    #[test]
    fn takes_every_labelforge_file() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/labelforge");
        let mut n = 0;
        for f in std::fs::read_dir(folder).unwrap().flatten() {
            let mut lib = Library::built_in();
            lib.add("conditions", &std::fs::read_to_string(f.path()).unwrap()).unwrap_or_else(|e| panic!("{:?}: {e}", f.path()));
            n += 1;
        }
        assert!(n >= 15);
    }
}
