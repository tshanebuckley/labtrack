//! What happened: one dated entry at a time. An entry is never changed or deleted; a mistake is put
//! right with a `Voided` entry, which keeps the original readable.
//!
//! An entry says everything needed to read it later (names, rendered text), so changing the library
//! never changes history. Every id is a UUID, so a graph can go to another computer or a server as is.

use crate::Record;
use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub id: Uuid,
    /// The tracking graph it belongs to.
    pub track: Uuid,
    /// The day it happened (not when it was typed in: that is `recorded`).
    pub date: NaiveDate,
    /// Initials.
    pub by: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub recorded: DateTime<Utc>,
    /// The database it was first recorded in.
    pub origin: Uuid,
    #[serde(flatten)]
    pub action: Action,
}

/// An event before it is recorded.
#[derive(Debug, Clone)]
pub struct Draft {
    pub track: Uuid,
    pub date: NaiveDate,
    pub by: String,
    pub note: String,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    TrackStarted {
        kind: String,
        name: String,
        /// Age in days on the event's date ("Day" on the worksheet).
        #[serde(default)]
        day: Option<i64>,
        /// Counted, as the track kind said when it started.
        #[serde(default)]
        counted: bool,
        #[serde(default)]
        about: BTreeMap<String, About>,
        nodes: Vec<NewNode>,
    },
    /// New vessels or samples from old ones: passage, thawing, fixing, embedding, sectioning, lysing.
    Derived {
        nodes: Vec<NewNode>,
        /// Nothing is left of the sources.
        #[serde(default)]
        used_up: bool,
    },
    Applied {
        condition: String,
        name: String,
        record: Record,
        /// As text: short, and in full.
        text: String,
        detail: String,
        /// Ends the one before of the same condition (medium).
        #[serde(default)]
        replaces: bool,
        /// It is a stain, not something the culture was exposed to.
        #[serde(default)]
        stain: bool,
        targets: Vec<Target>,
    },
    Withdrawn {
        applied: Uuid,
        targets: Vec<Target>,
    },
    /// Counted again: this many are there.
    Counted {
        target: Target,
        count: u32,
    },
    Stored {
        nodes: Vec<Uuid>,
        location: String,
    },
    Discarded {
        targets: Vec<Target>,
    },
    Noted {
        targets: Vec<Target>,
    },
    /// The entry was a mistake (why: the note).
    Voided {
        event: Uuid,
    },
}

/// What was asked at the start (cell line, organoid type).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct About {
    pub name: String,
    pub record: Record,
    pub text: String,
}

/// A dish, flask or sample; or one well of a plate.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Target {
    pub node: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub well: Option<String>,
}

impl Target {
    pub fn node(node: Uuid) -> Self {
        Self { node, well: None }
    }
    pub fn well(node: Uuid, well: &str) -> Self {
        Self { node, well: Some(well.into()) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Vessel,
    Sample,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewNode {
    pub id: Uuid,
    /// What is written on it: "D-0012".
    pub code: String,
    pub class: Class,
    /// The library's id and name for it.
    #[serde(rename = "type")]
    pub kind: String,
    pub kind_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<Source>,
    /// How many, where they are counted (a plate has them per well).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wells: Vec<NewWell>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passage: Option<u32>,
    #[serde(default, skip_serializing_if = "Record::is_empty")]
    pub fields: Record,
    /// The fields as text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// Taking it was the fixation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixes: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    #[serde(flatten)]
    pub target: Target,
    /// How many were taken, where they are counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewWell {
    pub well: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coverslip: bool,
}

impl Action {
    pub fn new_nodes(&self) -> &[NewNode] {
        match self {
            Action::TrackStarted { nodes, .. } | Action::Derived { nodes, .. } => nodes,
            _ => &[],
        }
    }
}
