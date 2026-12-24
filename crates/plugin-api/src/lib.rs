//! What labtrack hands an analysis (a plugin), and what it gives back.
//!
//! A plugin is a WebAssembly module with two exports:
//!
//! ```text
//! labtrack_alloc(len: i32) -> i32          memory for labtrack to write the job into
//! labtrack_run(ptr: i32, len: i32) -> i32   a pointer to [u32 length][the outcome as JSON]
//! ```
//!
//! It can do nothing else: no files, no network, no clock. See `plugin.rs` in labtrack's core, and
//! `plugins/` for the ones that come with it.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What the plugin is given.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    /// The table as it was imported, cell by cell, as text.
    pub values: Vec<Vec<String>>,
    /// What a person said each cell is.
    pub marks: Vec<Mark>,
    /// The analysis's own settings, by key.
    pub settings: BTreeMap<String, String>,
    /// The samples in the run (cDNA, protein lysates), with what they are of.
    pub inputs: Vec<Input>,
}

/// A cell, and what it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub row: usize,
    pub col: usize,
    /// One of the plugin's roles ("ct", "standard"...).
    pub role: String,
    /// The role's fields: the gene, which sample, which technical replicate...
    pub values: BTreeMap<String, String>,
}

impl Mark {
    pub fn get(&self, key: &str) -> &str {
        self.values.get(key).map(String::as_str).unwrap_or_default()
    }
}

/// A sample that went into the run.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Input {
    /// Its id in labtrack.
    pub id: String,
    pub code: String,
    /// The study it came from.
    pub study: String,
    pub label: String,
    /// What it is of and was exposed to.
    pub conditions: Vec<Condition>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Condition {
    pub id: String,
    pub name: String,
    pub text: String,
}

impl Input {
    pub fn condition(&self, id: &str) -> &str {
        self.conditions.iter().find(|c| c.id == id).map(|c| c.text.as_str()).unwrap_or_default()
    }
}

/// What the plugin gives back.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outcome {
    /// Numbers to read at a glance.
    pub figures: Vec<Figure>,
    pub tables: Vec<Table>,
    pub charts: Vec<Chart>,
    /// What stands in the way of an answer, in words for the person.
    pub problems: Vec<String>,
    /// Worth knowing, but not in the way.
    pub notes: Vec<String>,
}

impl Outcome {
    pub fn problem(text: impl Into<String>) -> Self {
        Self { problems: vec![text.into()], ..Default::default() }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Figure {
    pub name: String,
    pub value: String,
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Table {
    pub id: String,
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub note: String,
}

/// A chart labtrack draws. `bars` for one bar per group and series, with what each replicate gave as points;
/// `curve` for a standard curve.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chart {
    pub id: String,
    pub name: String,
    pub note: String,
    /// What the bars measure ("Fold change").
    pub value_name: String,
    /// Bars, in the order they should be drawn.
    pub bars: Vec<Bar>,
    pub curve: Option<Curve>,
    /// The value axis counts in powers of ten.
    pub log: bool,
    /// A line across the chart (1 for a fold change).
    pub baseline: Option<f64>,
    /// What the error bars are ("SD of 3 biological replicates").
    pub error_name: String,
}

/// One bar: a group (the condition) and a series (the gene).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub group: String,
    pub series: String,
    pub value: f64,
    pub error: Option<f64>,
    /// What each biological replicate gave, drawn as points over the bar.
    pub points: Vec<Point>,
    pub note: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Point {
    pub value: f64,
    pub label: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Curve {
    pub x_name: String,
    pub y_name: String,
    /// The standards.
    pub points: Vec<Dot>,
    /// The fitted line, drawn through these.
    pub fit: Vec<Dot>,
    /// "A = 0.00042 × c + 0.081, R² = 0.998"
    pub fit_text: String,
    /// The samples, each where the fit puts it.
    pub unknowns: Vec<Dot>,
    pub log_x: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dot {
    pub x: f64,
    pub y: f64,
    pub label: String,
}

/// A number as a person writes it: a comma for the decimal point too, and what an instrument writes for "no value".
pub fn number(text: &str) -> Option<f64> {
    let t = text.trim().replace(',', ".");
    if t.is_empty() || t.eq_ignore_ascii_case("undetermined") || t.eq_ignore_ascii_case("n/a") || t == "-" {
        return None;
    }
    t.parse::<f64>().ok().filter(|n| n.is_finite())
}

pub fn mean(values: &[f64]) -> f64 {
    if values.is_empty() { f64::NAN } else { values.iter().sum::<f64>() / values.len() as f64 }
}

/// The sample standard deviation (n − 1); none for fewer than two values.
pub fn sd(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    let m = mean(values);
    Some((values.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (values.len() - 1) as f64).sqrt())
}

/// A number as a person reads it: enough digits to matter, no more.
pub fn round(value: f64, digits: usize) -> String {
    if !value.is_finite() {
        return "–".into();
    }
    let text = format!("{value:.digits$}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text }
}

/// What a plugin's `run` does with the bytes it was given. Plugins use the macro below instead.
pub fn answer(job: &[u8], run: impl Fn(Job) -> Outcome) -> Vec<u8> {
    let outcome = match serde_json::from_slice::<Job>(job) {
        Ok(job) => run(job),
        Err(e) => Outcome::problem(format!("labtrack and this analysis don't agree on the job: {e}")),
    };
    serde_json::to_vec(&outcome).unwrap_or_else(|e| format!("{{\"problems\":[\"{e}\"]}}").into_bytes())
}

/// The two exports labtrack calls. `$run` is `fn(Job) -> Outcome`.
#[macro_export]
macro_rules! plugin {
    ($run:path) => {
        /// # Safety
        /// labtrack writes `len` bytes there and gives the pointer back to `labtrack_run`.
        #[unsafe(no_mangle)]
        pub extern "C" fn labtrack_alloc(len: i32) -> i32 {
            let mut buffer = Vec::<u8>::with_capacity(len.max(0) as usize);
            let ptr = buffer.as_mut_ptr() as i32;
            std::mem::forget(buffer);
            ptr
        }

        /// # Safety
        /// `ptr` came from `labtrack_alloc` and holds `len` bytes of JSON.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn labtrack_run(ptr: i32, len: i32) -> i32 {
            let job = std::slice::from_raw_parts(ptr as *const u8, len.max(0) as usize);
            let mut out = $crate::answer(job, $run);
            let mut framed = (out.len() as u32).to_le_bytes().to_vec();
            framed.append(&mut out);
            let at = framed.as_ptr() as i32;
            std::mem::forget(framed);
            at
        }
    };
}
