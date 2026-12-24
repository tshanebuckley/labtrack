//! The library: what labtrack can track and record. Built-in JSON files, and the lab's own in its
//! `library` folder: a file there with a built-in's id takes its place, any other adds to them.

use crate::condition::{Condition, Field, FieldKind};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::Path;

macro_rules! built_in {
    ($($dir:literal: $($file:literal),+;)+) => {
        &[$($(($dir, $file, include_str!(concat!("../../../library/", $dir, "/", $file, ".json"))),)+)+]
    };
}
const BUILT_IN: &[(&str, &str, &str)] = built_in! {
    "conditions": "medium", "virus_infection", "treatment", "agent", "cell_line", "cell_type", "organoid_type", "panel", "section", "antibody_stain";
    "vessels": "dish_10cm", "dish_6cm", "dish_35mm", "plate_6", "plate_12", "plate_24", "plate_48", "flask_t25", "flask_t75", "flask_t175";
    "samples": "fixed_organoids", "oct_block", "slide", "coverslip", "protein_lysate", "rna_lysate", "imaging", "frozen_vial";
    "tracks": "organoid", "culture";
};
const FOLDERS: [&str; 5] = ["conditions", "vessels", "samples", "tracks", "storage"];
const RECAP: &str = include_str!("../../../library/recap.json");

/// What a tracking graph is of (`tracks/*.json`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrackKind {
    pub id: String,
    pub name: String,
    /// Things are counted (organoids in a dish): what is moved or fixed is taken off what remains.
    pub counted: bool,
    /// It has an age in days ("Day" on the worksheet).
    pub age: bool,
    pub passages: bool,
    /// Conditions asked for once, at the start (cell line, organoid type).
    pub about: Vec<String>,
    /// The vessel offered first.
    pub vessel: String,
    pub order: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    #[default]
    Dish,
    Flask,
    Plate,
}

/// What cultures grow in (`vessels/*.json`).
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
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

/// What can be taken from a culture or another sample (`samples/*.json`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Sample {
    pub id: String,
    pub name: String,
    pub description: String,
    pub prefix: String,
    /// How it is drawn: tube, block, slide, coverslip, image.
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
    pub samples: Vec<Sample>,
    pub tracks: Vec<TrackKind>,
    pub storage: Vec<StorageUnit>,
    pub recap: Vec<RecapField>,
    /// Files that could not be used, and why. The rest of the library still works.
    pub problems: Vec<String>,
}

trait Entry: DeserializeOwned {
    fn id(&self) -> &str;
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
    fn check(&self) -> Result<(), String> {
        check_prefix(&self.prefix)
    }
}
impl Entry for TrackKind {
    fn id(&self) -> &str {
        &self.id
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
    let new: T = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    if new.id().is_empty() {
        return Err("it has no \"id\"".into());
    }
    new.check()?;
    match list.iter_mut().find(|x| x.id() == new.id()) {
        Some(old) => *old = new,
        None => list.push(new),
    }
    Ok(())
}

impl Library {
    pub fn built_in() -> Self {
        let mut lib = Self::default();
        for (dir, name, text) in BUILT_IN {
            lib.add(dir, text).unwrap_or_else(|e| panic!("built-in {dir}/{name}.json: {e}"));
        }
        lib.set_recap(RECAP).expect("built-in recap.json");
        lib.sort();
        lib
    }

    /// The built-ins and the lab's own files. A folder that isn't there adds nothing.
    pub fn load(folder: &Path) -> Self {
        let mut lib = Self::built_in();
        for dir in FOLDERS {
            let Ok(files) = std::fs::read_dir(folder.join(dir)) else { continue };
            let mut files: Vec<_> = files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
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
        lib.check_links();
        lib
    }

    /// Make the lab's folder, with a note on how to use it.
    pub fn prepare(folder: &Path) -> std::io::Result<()> {
        for dir in FOLDERS {
            std::fs::create_dir_all(folder.join(dir))?;
        }
        std::fs::write(folder.join("README.txt"), include_str!("../../../library/README.txt"))
    }

    fn add(&mut self, dir: &str, text: &str) -> Result<(), String> {
        match dir {
            "conditions" => put(&mut self.conditions, text),
            "vessels" => put(&mut self.vessels, text),
            "samples" => put(&mut self.samples, text),
            "storage" => put(&mut self.storage, text),
            _ => put(&mut self.tracks, text),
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
        self.samples.sort_by_key(|s| s.order);
        self.tracks.sort_by_key(|t| t.order);
        self.storage.sort_by_key(|u| u.id.to_lowercase());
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
        for s in &self.samples {
            if let Some(id) = s.stain.as_deref().filter(|id| self.condition(id).is_none()) {
                missing.push(format!("sample {}: stain names a condition {id:?} that isn't there", s.id));
            }
            for id in s.from.iter().filter(|f| *f != "vessel" && self.sample(f).is_none()) {
                missing.push(format!("sample {}: from names a sample {id:?} that isn't there", s.id));
            }
        }
        for t in &self.tracks {
            for id in t.about.iter().filter(|c| self.condition(c).is_none()) {
                missing.push(format!("track {}: about names a condition {id:?} that isn't there", t.id));
            }
        }
        self.problems.extend(missing);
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
    pub fn track(&self, id: &str) -> Option<&TrackKind> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// Conditions that can be applied to a culture: all but parts of others (an agent), those asked for
    /// at the start (cell line) and stains.
    pub fn applicable(&self) -> Vec<&Condition> {
        let part = |id: &str| self.conditions.iter().flat_map(|c| &c.fields).any(|f| f.condition.as_deref() == Some(id));
        let about = |id: &str| self.tracks.iter().any(|t| t.about.iter().any(|a| a == id));
        let stain = |id: &str| self.samples.iter().any(|s| s.stain.as_deref() == Some(id));
        self.conditions.iter().filter(|c| !part(&c.id) && !about(&c.id) && !stain(&c.id)).collect()
    }

    pub fn vessels_for(&self, track: &str) -> Vec<&Vessel> {
        self.vessels.iter().filter(|v| v.for_tracks.is_empty() || v.for_tracks.iter().any(|t| t == track)).collect()
    }

    /// Samples that can be taken from a vessel (`from`: "vessel") or a sample (its id).
    pub fn samples_from(&self, from: &str, track: &str) -> Vec<&Sample> {
        let fits = |s: &&Sample| s.from.iter().any(|f| f == from) && (s.for_tracks.is_empty() || s.for_tracks.iter().any(|t| t == track));
        self.samples.iter().filter(fits).collect()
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
        // every file of the library folder is built in
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../library");
        for dir in ["conditions", "vessels", "samples", "tracks"] {
            let n = std::fs::read_dir(root.join(dir)).unwrap().count();
            assert_eq!(n, BUILT_IN.iter().filter(|b| b.0 == dir).count(), "{dir}");
        }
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
        assert_eq!(lib.problems.len(), 3, "{:?}", lib.problems);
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
