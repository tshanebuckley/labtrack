//! labtrack's core: what is tracked, the rules, and how it is stored. No interface: everything the
//! app does can be done from here (see docs/architecture.md).
//!
//! - [`library`]: what can be tracked and recorded, read from files (conditions as in LabelForge).
//! - [`event`]: what happened, one dated entry at a time. Entries are never changed.
//! - [`state`]: how things are now, worked out from the events; every rule is checked there.
//! - [`store`]: the SQLite file, and tracking graphs in and out of it.
//! - [`analysis`]: a run's plate, what each cell is, and what an analysis made of it; [`plugin`]: running one.
//! - [`tables`]: SQL tables made from the entries, by the graph templates; [`query`]: questions about them.
//! - [`make`]: the entries for what a person does at the bench (passage, fix, stain).
//! - [`sync`]: graphs, modules and templates exchanged with repositories on GitHub, and merging.
//! - [`share`]: slides and tubes in the vocabulary shared with LabelForge.
//! - [`report`]: tables and CSV.

pub mod analysis;
pub mod condition;
pub mod demo;
pub mod error;
pub mod event;
pub mod figure;
pub mod lease;
pub mod library;
pub mod make;
pub mod module;
pub mod plugin;
pub mod query;
pub mod report;
pub mod share;
pub mod sheet;
pub mod state;
pub mod store;
pub mod sync;
pub mod tables;
pub mod upstream;
pub mod wells;

pub use error::{Error, Result};

/// A condition's or sample's values by field key, as LabelForge stores them: text, a number's unit
/// under `<key>_unit`, and lists of records for `items` fields.
pub type Record = serde_json::Map<String, serde_json::Value>;
