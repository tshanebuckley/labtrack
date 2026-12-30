//! What happened: one dated entry at a time. An entry is never changed or deleted; a mistake is put
//! right with a `Voided` entry, which keeps the original readable.
//!
//! An entry says everything needed to read it later (names, rendered text), so changing the library
//! never changes history. Every id is a UUID, so a graph can go to another computer or a server as is.

use crate::{Record, Result, error::refuse};
use chrono::{DateTime, FixedOffset, Local, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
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
    /// The moment it happened, on that day, with the clock's offset from UTC. Entries of labtrack 0.1 have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<DateTime<FixedOffset>>,
    /// Initials.
    pub by: String,
    /// Who that is, in full, as they were known when this was recorded.
    ///
    /// Called `by_name` and not `name` because the action is flattened into this same object and
    /// several actions have a `name` of their own — what a condition is called, what a graph is
    /// called. Sharing the key would not merely fail to load: an applied condition's name would be
    /// read back as the person who applied it. Caught by a test, which is the only reason this
    /// reads the way it does.
    ///
    /// Initials are what a bench is labelled with and what everybody uses, but two people share a
    /// pair of initials often enough, and somebody reading the record in five years will not know
    /// whose they were. Kept on the entry rather than looked up from a list of people, because a
    /// list says who somebody is now and an entry should say who wrote it then. Entries made before
    /// this existed have none, which is why it defaults.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    pub recorded: DateTime<Utc>,
    /// The database it was first recorded in.
    pub origin: Uuid,
    /// The plan this carries out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<Uuid>,
    #[serde(flatten)]
    pub action: Action,
}

/// A day, and the time where it is known. In order: a day without a time comes first on that day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct When {
    pub date: NaiveDate,
    pub at: Option<DateTime<FixedOffset>>,
}

impl From<DateTime<FixedOffset>> for When {
    /// The day is the day where the person is. Times are kept in UTC and read in the zone this
    /// computer is set to, so a lysate taken at eight in the evening in New York is on that
    /// evening's date and not the next morning's in London.
    fn from(at: DateTime<FixedOffset>) -> Self {
        Self { date: at.with_timezone(&Local).date_naive(), at: Some(at) }
    }
}

impl When {
    pub fn now() -> Self {
        let now = Local::now().fixed_offset();
        Self { date: now.date_naive(), at: Some(now) }
    }
    pub fn time(&self) -> Option<String> {
        self.at.map(|a| a.with_timezone(&Local).format("%H:%M").to_string())
    }
    /// Hours from an earlier moment to this one, where both times are known.
    pub fn hours_since(&self, earlier: When) -> Option<f64> {
        Some((self.at? - earlier.at?).num_minutes() as f64 / 60.)
    }
    /// "3 d 4 h", or "3 d" where a time isn't known.
    pub fn span_since(&self, earlier: When) -> String {
        match self.hours_since(earlier).map(|h| h.max(0.) as i64) {
            Some(h) if h < 24 => format!("{h} h"),
            Some(h) if h % 24 == 0 => format!("{} d", h / 24),
            Some(h) => format!("{} d {} h", h / 24, h % 24),
            None => format!("{} d", (self.date - earlier.date).num_days()),
        }
    }
}

impl std::fmt::Display for When {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.time() {
            Some(t) => write!(f, "{} {t}", self.date),
            None => write!(f, "{}", self.date),
        }
    }
}

/// A date and a time ("14:30") on this computer's clock.
pub fn moment(date: NaiveDate, time: &str) -> Result<DateTime<FixedOffset>> {
    let time = time.trim();
    if time.is_empty() {
        refuse!("Time is missing");
    }
    let Some(time) = ["%H:%M", "%H%M", "%I:%M %p", "%I:%M%p"].iter().find_map(|f| NaiveTime::parse_from_str(time, f).ok()) else {
        refuse!("Time: {time:?} is not a time (write 14:30)");
    };
    match Local.from_local_datetime(&date.and_time(time)).earliest() {
        Some(at) => Ok(at.fixed_offset()),
        None => refuse!("There was no {} on {date}: the clocks went forward", time.format("%H:%M")),
    }
}

/// The time now, to the minute, as the dialogs show it.
pub fn time_now() -> String {
    let now = Local::now();
    format!("{:02}:{:02}", now.hour(), now.minute())
}

/// An event before it is recorded.
#[derive(Debug, Clone)]
pub struct Draft {
    pub track: Uuid,
    pub at: DateTime<FixedOffset>,
    pub by: String,
    pub note: String,
    pub plan: Option<Uuid>,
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
        /// The version of the graph template. None: before labtrack 0.4, which had one (version 1).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        template: Option<u32>,
        /// What the library held when this graph was started: each installed module by the commit it was pinned
        /// to. A node of this graph can be traced to the definitions it was made under, however they move on.
        /// Empty for a graph started before labtrack 0.10, or where a module isn't pinned.
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        modules: BTreeMap<String, String>,
        /// Planned for then (a qPCR run): it hasn't happened until a `Done`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        due: Option<DateTime<FixedOffset>>,
        nodes: Vec<NewNode>,
    },
    /// What is going to be done. It changes nothing until an entry carries it out (`Event::plan`); what it makes
    /// has its ids and codes already, so that more can be planned on it.
    Planned {
        due: DateTime<FixedOffset>,
        step: Box<Action>,
    },
    /// What the graph started with (a qPCR run) was planned, and is done now: as planned, or with these changes.
    Done {
        fields: Record,
        detail: String,
        inputs: Vec<Link>,
    },
    /// Moved to another version of its graph template.
    Retemplated {
        version: u32,
    },
    /// A run was analysed: the plate as imported, what each cell is, and what came of it.
    Analysed {
        node: Uuid,
        analysis: Box<crate::analysis::Analysis>,
    },
    /// What was measured from a sample, against the `data` fields of its step. Recording it again
    /// replaces what was there, which is how a reading is corrected; the earlier entry stays in the
    /// log, as every entry does.
    Recorded {
        node: Uuid,
        fields: Record,
        /// The same values written out with their labels and units, settled when it is recorded,
        /// because the log is read without the library that would give them those names. Defaulted,
        /// as every field added to an entry must be: entries are replayed for the life of the graph,
        /// and one written before this field existed has to go on being readable.
        #[serde(default)]
        detail: String,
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
    ///
    /// Kept as it was. Entries recorded before counting made a node of its own replay through here
    /// and must go on meaning what they meant.
    Counted {
        target: Target,
        count: u32,
    },
    /// Counted again, as a thing in its own right: the same vessel at the moment it was counted.
    ///
    /// The node carries the same code, because the dish on the bench still says what it says and
    /// LabelForge printed that label. What tells two of them apart is when each was made, which is
    /// on the node already.
    Recounted {
        from: Target,
        node: NewNode,
    },
    Stored {
        nodes: Vec<Uuid>,
        /// As text; all there is in entries of labtrack 0.1.
        location: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        place: Option<Place>,
    },
    Discarded {
        targets: Vec<Target>,
    },
    Noted {
        targets: Vec<Target>,
    },
    /// The study is done: it leaves the active ones. Only its stored samples can still be moved or discarded.
    Completed,
    Reopened,
    /// The entry was a mistake (why: the note).
    Voided {
        event: Uuid,
    },
}

/// Where something is kept: a storage unit as it was then, a box in it, and a position in the box.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// The unit's ID ("FRZ-2").
    pub unit: String,
    #[serde(default)]
    pub unit_name: String,
    /// In °C.
    #[serde(default)]
    pub temperature: Option<f64>,
    #[serde(default, rename = "box")]
    pub box_name: String,
    #[serde(default)]
    pub position: String,
}

impl Place {
    /// "FRZ-2 (-80 °C), box HSV 4, A1"
    pub fn text(&self) -> String {
        let mut out = self.unit.clone();
        if let Some(t) = self.temperature {
            out += &format!(" ({t} °C)");
        }
        if !self.box_name.is_empty() {
            out += &format!(", box {}", self.box_name);
        }
        if !self.position.is_empty() {
            out += &format!(", {}", self.position);
        }
        out
    }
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
    /// The version of a sample's definition (its table has that version's fields).
    #[serde(default = "first", skip_serializing_if = "is_first")]
    pub version: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from: Vec<Source>,
    /// Samples of other graphs in it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<Link>,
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

fn first() -> u32 {
    1
}
fn is_first(v: &u32) -> bool {
    *v == 1
}

/// A sample of another graph, and what it was then, so that it can be read without that graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub track: Uuid,
    pub node: Uuid,
    pub code: String,
    #[serde(default)]
    pub study: String,
    /// What it is of and was exposed to.
    #[serde(default)]
    pub text: String,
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

/// Initials as they are kept: trimmed, and in capitals.
///
/// Done where an entry becomes an event rather than in each form, so that no dialog, no correction
/// and no import can get round it. Initials are what a colleague reads to see who did something,
/// and "sb", "Sb" and "SB" being three different people is a problem that only grows with the log.
pub fn initials(raw: &str) -> String {
    raw.trim().to_uppercase()
}

impl Event {
    pub fn when(&self) -> When {
        When { date: self.date, at: self.at }
    }
}

impl Action {
    pub fn new_nodes(&self) -> &[NewNode] {
        match self {
            Action::TrackStarted { nodes, .. } | Action::Derived { nodes, .. } => nodes,
            Action::Recounted { node, .. } => std::slice::from_ref(node),
            Action::Planned { step, .. } => step.new_nodes(),
            _ => &[],
        }
    }
}
