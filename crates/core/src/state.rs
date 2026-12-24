//! How things are, worked out from the events in order of date. Every rule is checked here, so an
//! entry, a backdated entry and a correction all go through the same checks: labtrack replays the
//! graph with the new entry in it, and refuses the entry if the story no longer holds.

use crate::condition::text;
use crate::event::{About, Action, Class, Event, NewNode, Place, Source, Target, When};
use crate::{Error, Record, Result, error::refuse, wells};
use chrono::NaiveDate;
use std::collections::{BTreeMap, HashMap, HashSet};
use uuid::Uuid;

/// One tracking graph: what was started, and everything that came of it.
#[derive(Debug, Clone)]
pub struct Track {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub started: NaiveDate,
    pub by: String,
    pub note: String,
    pub counted: bool,
    /// Done, and since when; it leaves the active studies.
    pub completed: Option<When>,
    /// The day its age counts from.
    pub day_zero: Option<NaiveDate>,
    pub about: BTreeMap<String, About>,
    /// In the order they came about: a node is always after what it came from.
    pub nodes: Vec<Node>,
    index: HashMap<Uuid, usize>,
    /// Every entry by date, corrected ones too.
    pub events: Vec<Event>,
    /// Entry -> the correction that voids it.
    pub voided: HashMap<Uuid, Uuid>,
}

#[derive(Debug, Clone)]
pub struct Node {
    pub id: Uuid,
    pub code: String,
    pub class: Class,
    pub kind: String,
    pub kind_name: String,
    pub label: String,
    pub from: Vec<Source>,
    pub created: When,
    pub by: String,
    pub passage: Option<u32>,
    pub fields: Record,
    pub detail: String,
    pub fixes: bool,
    /// Where it is, as text and in parts.
    pub location: String,
    pub place: Option<Place>,
    pub body: Body,
}

#[derive(Debug, Clone)]
pub enum Body {
    One(Spot),
    /// The wells in use, by name.
    Wells(BTreeMap<String, Spot>),
}

/// The contents of a dish, flask, well or tube.
#[derive(Debug, Clone, Default)]
pub struct Spot {
    /// How many remain, and how many there were at first.
    pub count: Option<u32>,
    pub placed: Option<u32>,
    pub coverslip: bool,
    pub exposures: Vec<Exposure>,
    pub ended: Option<Ended>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ended {
    pub when: When,
    pub discarded: bool,
}

/// A condition applied (or a stain), from a moment until another.
#[derive(Debug, Clone)]
pub struct Exposure {
    pub event: Uuid,
    pub condition: String,
    pub name: String,
    pub record: Record,
    pub text: String,
    pub detail: String,
    pub stain: bool,
    /// One at a time (the medium).
    pub replaces: bool,
    pub from: When,
    pub until: Option<When>,
    /// It was applied to what this came from.
    pub inherited: bool,
}

impl Spot {
    pub fn active(&self) -> bool {
        self.ended.is_none()
    }
    fn end(&mut self, when: When, discarded: bool) {
        self.ended = Some(Ended { when, discarded });
    }
}

impl Node {
    pub fn spot(&self, well: Option<&str>) -> Option<&Spot> {
        match (&self.body, well) {
            (Body::One(s), None) => Some(s),
            (Body::Wells(w), Some(name)) => w.get(name),
            _ => None,
        }
    }
    pub fn spots(&self) -> Vec<(Option<&str>, &Spot)> {
        match &self.body {
            Body::One(s) => vec![(None, s)],
            Body::Wells(w) => {
                let mut all: Vec<_> = w.iter().map(|(k, s)| (Some(k.as_str()), s)).collect();
                all.sort_by_key(|(k, _)| wells::parse(k.unwrap_or("")));
                all
            }
        }
    }
    pub fn active(&self) -> bool {
        self.spots().iter().any(|(_, s)| s.active())
    }
    /// How many remain, over all wells.
    pub fn count(&self) -> Option<u32> {
        self.spots().iter().map(|(_, s)| s.count).sum()
    }
    /// Everything still in use on it, as targets.
    pub fn targets(&self) -> Vec<Target> {
        let spots = self.spots();
        spots.iter().filter(|(_, s)| s.active()).map(|(w, _)| Target { node: self.id, well: w.map(String::from) }).collect()
    }
    /// Its exposures (each once), over all wells.
    pub fn exposures(&self) -> Vec<&Exposure> {
        let mut seen = HashSet::new();
        self.spots().into_iter().flat_map(|(_, s)| &s.exposures).filter(|e| seen.insert(e.event)).collect()
    }
    pub fn stains(&self) -> Vec<&Exposure> {
        self.exposures().into_iter().filter(|e| e.stain).collect()
    }
}

/// Exposures in short, the medium last: "HSV1 KOS MOI 0.1 (12-01), Acyclovir 50µM (12-02 to 12-04)".
pub fn in_short(exposures: &[&Exposure]) -> String {
    let day = |d: When| d.date.format("%m-%d").to_string();
    let one = |e: &&Exposure| match e.until {
        None => format!("{} ({})", e.text, day(e.from)),
        Some(u) => format!("{} ({} to {})", e.text, day(e.from), day(u)),
    };
    let (last, first): (Vec<&&Exposure>, Vec<&&Exposure>) = exposures.iter().filter(|e| !e.stain).partition(|e| e.replaces);
    first.into_iter().chain(last).map(one).collect::<Vec<_>>().join(", ")
}

impl Track {
    /// Replay a graph's events. An error says which entry does not fit, and why.
    pub fn replay(events: &[Event]) -> Result<Track> {
        let mut events = events.to_vec();
        // Entries of the same minute stay in the order they were recorded (ids are made in order too).
        events.sort_by_key(|e| (e.when(), e.recorded, e.id));
        if let Some(e) = events.iter().find(|e| e.at.is_some_and(|a| a.date_naive() != e.date)) {
            refuse!("an entry is damaged: its time is not on its day ({})", e.date);
        }
        let known: HashMap<Uuid, &Event> = events.iter().map(|e| (e.id, e)).collect();
        let mut voided = HashMap::new();
        for e in &events {
            if let Action::Voided { event } = &e.action {
                match known.get(event).map(|x| &x.action) {
                    None => refuse!("the entry to correct isn't there"),
                    Some(Action::Voided { .. }) => refuse!("a correction can't be corrected; record it again instead"),
                    Some(Action::TrackStarted { .. }) => {
                        refuse!("the start of a tracking graph can't be taken back; discard its vessels instead")
                    }
                    Some(_) if voided.contains_key(event) => refuse!("this entry was corrected already"),
                    Some(_) => voided.insert(*event, e.id),
                };
            }
        }
        let mut live = events.iter().filter(|e| !voided.contains_key(&e.id) && !matches!(e.action, Action::Voided { .. }));
        let Some((first, Action::TrackStarted { kind, name, day, counted, about, nodes })) = live.next().map(|e| (e, &e.action)) else {
            refuse!("nothing can be dated before the start of its tracking graph");
        };
        let mut track = Track {
            id: first.track,
            kind: kind.clone(),
            name: name.clone(),
            started: first.date,
            by: first.by.clone(),
            note: first.note.clone(),
            counted: *counted,
            completed: None,
            day_zero: day.map(|d| first.date - chrono::Duration::days(d)),
            about: about.clone(),
            nodes: vec![],
            index: HashMap::new(),
            events: vec![],
            voided: HashMap::new(),
        };
        for n in nodes {
            track.add(n, first)?;
        }
        for e in live {
            track.apply(e).map_err(|x| Error::Rule(format!("{}: {x}", e.when())))?;
        }
        track.voided = voided;
        track.events = events;
        Ok(track)
    }

    pub fn node(&self, id: Uuid) -> Option<&Node> {
        self.index.get(&id).map(|i| &self.nodes[*i])
    }
    pub fn spot(&self, t: &Target) -> Option<&Spot> {
        self.node(t.node)?.spot(t.well.as_deref())
    }
    /// "P-0003 A1"
    pub fn code(&self, t: &Target) -> String {
        let code = self.node(t.node).map_or("?", |n| &n.code);
        t.well.as_ref().map_or(code.to_string(), |w| format!("{code} {w}"))
    }
    /// The day of its last entry.
    pub fn last_day(&self) -> NaiveDate {
        self.events.iter().map(|e| e.date).max().unwrap_or(self.started)
    }
    /// Its age in days on a date.
    pub fn age(&self, on: NaiveDate) -> Option<i64> {
        self.day_zero.map(|z| (on - z).num_days())
    }
    pub fn children(&self, id: Uuid) -> impl Iterator<Item = &Node> {
        self.nodes.iter().filter(move |n| n.from.iter().any(|s| s.target.node == id))
    }
    /// The node and what it came from, nearest first.
    pub fn lineage(&self, id: Uuid) -> Vec<&Node> {
        let mut out: Vec<&Node> = self.node(id).into_iter().collect();
        let mut i = 0;
        while i < out.len() {
            for s in &out[i].from {
                if let Some(n) = self.node(s.target.node).filter(|n| !out.iter().any(|o| o.id == n.id)) {
                    out.push(n);
                }
            }
            i += 1;
        }
        out
    }
    /// The fixation it goes back to.
    pub fn fixation(&self, id: Uuid) -> Option<&Node> {
        self.lineage(id).into_iter().find(|n| n.fixes)
    }
    /// The day it was collected from culture: as typed when it was fixed, else the day it was fixed.
    pub fn collected(&self, id: Uuid) -> Option<NaiveDate> {
        let fixed = self.fixation(id)?;
        text(&fixed.fields, "collected").parse().ok().or(Some(fixed.created.date))
    }
    /// The entries about a node (or one of its wells), voided ones too.
    pub fn history(&self, id: Uuid) -> Vec<&Event> {
        let about = |e: &&Event| self.concerns(e).contains(&id);
        self.events.iter().filter(about).collect()
    }
    /// The nodes an entry is about.
    pub fn concerns(&self, e: &Event) -> Vec<Uuid> {
        let of = |t: &[Target]| t.iter().map(|t| t.node).collect();
        match &e.action {
            Action::TrackStarted { nodes, .. } | Action::Derived { nodes, .. } => {
                nodes.iter().flat_map(|n| std::iter::once(n.id).chain(n.from.iter().map(|s| s.target.node))).collect()
            }
            Action::Applied { targets, .. }
            | Action::Withdrawn { targets, .. }
            | Action::Discarded { targets }
            | Action::Noted { targets } => of(targets),
            Action::Counted { target, .. } => vec![target.node],
            Action::Stored { nodes, .. } => nodes.clone(),
            Action::Completed | Action::Reopened => self.nodes.iter().filter(|n| n.from.is_empty()).map(|n| n.id).collect(),
            Action::Voided { .. } => vec![],
        }
    }

    /// The contents of a target that is still in use, to change them.
    fn active(&mut self, t: &Target) -> Result<&mut Spot> {
        let name = self.code(t);
        let Some(i) = self.index.get(&t.node).copied() else {
            refuse!("a vessel or sample this entry needs isn't there yet at that time");
        };
        let node = &mut self.nodes[i];
        let spot = match (&mut node.body, &t.well) {
            (Body::One(s), None) => Some(s),
            (Body::Wells(w), Some(well)) => w.get_mut(well),
            _ => None,
        };
        match spot {
            None => refuse!("{name} is not in use"),
            Some(Spot { ended: Some(e), .. }) => refuse!("{name} was {} on {}", if e.discarded { "discarded" } else { "used up" }, e.when),
            Some(s) => Ok(s),
        }
    }

    fn add(&mut self, new: &NewNode, e: &Event) -> Result<()> {
        if self.index.contains_key(&new.id) {
            refuse!("{} is there already", new.code);
        }
        let mut exposures: Vec<Exposure> = vec![];
        for s in &new.from {
            // (Taking the last ones may have ended the source an instant ago: it is read here all the same.)
            let Some(spot) = self.spot(&s.target) else {
                refuse!("what {} came from isn't there at that time", new.code);
            };
            for x in &spot.exposures {
                if !exposures.iter().any(|y| y.event == x.event) {
                    exposures.push(Exposure { inherited: true, ..x.clone() });
                }
            }
        }
        exposures.sort_by_key(|x| x.from);
        let spot = |count: Option<u32>, coverslip| Spot { count, placed: count, coverslip, exposures: exposures.clone(), ended: None };
        let body = match new.wells.is_empty() {
            true => Body::One(spot(new.count, false)),
            false => Body::Wells(new.wells.iter().map(|w| (w.well.clone(), spot(w.count, w.coverslip))).collect()),
        };
        self.index.insert(new.id, self.nodes.len());
        self.nodes.push(Node {
            id: new.id,
            code: new.code.clone(),
            class: new.class,
            kind: new.kind.clone(),
            kind_name: new.kind_name.clone(),
            label: new.label.clone(),
            from: new.from.clone(),
            created: e.when(),
            by: e.by.clone(),
            passage: new.passage,
            fields: new.fields.clone(),
            detail: new.detail.clone(),
            fixes: new.fixes,
            location: String::new(),
            place: None,
            body,
        });
        Ok(())
    }

    fn apply(&mut self, e: &Event) -> Result<()> {
        let when = e.when();
        if let Some(done) = self.completed
            && !matches!(e.action, Action::Stored { .. } | Action::Noted { .. } | Action::Discarded { .. } | Action::Reopened)
        {
            refuse!("this study was completed on {done}; reopen it first");
        }
        match &e.action {
            Action::TrackStarted { .. } => refuse!("a tracking graph starts once"),
            Action::Voided { .. } => {}
            Action::Completed => {
                let growing: Vec<&str> =
                    self.nodes.iter().filter(|n| n.class == Class::Vessel && n.active()).map(|n| n.code.as_str()).collect();
                if !growing.is_empty() {
                    refuse!("still in culture: {}. Use them up or discard them first", growing.join(", "));
                }
                self.completed = Some(when);
            }
            Action::Reopened => {
                if self.completed.take().is_none() {
                    refuse!("this study isn't completed");
                }
            }
            Action::Derived { nodes, used_up } => self.derive(nodes, *used_up, e)?,
            Action::Applied { condition, name, record, text, detail, replaces, stain, targets } => {
                if targets.is_empty() {
                    refuse!("choose what it is applied to");
                }
                for t in targets {
                    let spot = self.active(t)?;
                    if *replaces {
                        let before = spot.exposures.iter_mut().filter(|x| x.condition == *condition && x.until.is_none());
                        before.for_each(|x| x.until = Some(when));
                    }
                    spot.exposures.push(Exposure {
                        event: e.id,
                        condition: condition.clone(),
                        name: name.clone(),
                        record: record.clone(),
                        text: text.clone(),
                        detail: detail.clone(),
                        stain: *stain,
                        replaces: *replaces,
                        from: when,
                        until: None,
                        inherited: false,
                    });
                }
            }
            Action::Withdrawn { applied, targets } => {
                for t in targets {
                    let name = self.code(t);
                    match self.active(t)?.exposures.iter_mut().find(|x| x.event == *applied && x.until.is_none()) {
                        Some(x) => x.until = Some(when),
                        None => refuse!("{name} is not under that condition at that time"),
                    }
                }
            }
            Action::Counted { target, count } => {
                let name = self.code(target);
                let spot = self.active(target)?;
                if spot.count.is_none() {
                    refuse!("nothing is counted in {name}");
                }
                spot.count = Some(*count);
                if *count == 0 {
                    spot.end(when, false);
                }
            }
            Action::Stored { nodes, location, place } => {
                for id in nodes {
                    let Some(i) = self.index.get(id) else { refuse!("what is stored isn't there yet at that time") };
                    if !self.nodes[*i].active() {
                        refuse!("{} is gone (used up or discarded)", self.nodes[*i].code);
                    }
                    self.nodes[*i].location = location.clone();
                    self.nodes[*i].place = place.clone();
                }
            }
            Action::Discarded { targets } => {
                for t in targets {
                    self.active(t)?.end(when, true);
                }
            }
            Action::Noted { targets } => {
                for t in targets {
                    if self.spot(t).is_none() {
                        refuse!("what the note is about isn't there at that time");
                    }
                }
            }
        }
        Ok(())
    }

    fn derive(&mut self, nodes: &[NewNode], used_up: bool, e: &Event) -> Result<()> {
        let mut sources: Vec<Target> = vec![];
        let mut taken: BTreeMap<Target, u32> = BTreeMap::new();
        for n in nodes {
            if n.from.is_empty() {
                refuse!("{} has to come from something", n.code);
            }
            let placed: Option<u32> = if n.wells.is_empty() { n.count } else { n.wells.iter().map(|w| w.count).sum() };
            let out: Option<u32> = n.from.iter().map(|s| s.taken).sum();
            if let (Some(placed), Some(out)) = (placed, out)
                && placed != out
            {
                refuse!("{}: {out} taken, but {placed} put in", n.code);
            }
            for s in &n.from {
                if !sources.contains(&s.target) {
                    sources.push(s.target.clone());
                }
                *taken.entry(s.target.clone()).or_default() += s.taken.unwrap_or(0);
            }
        }
        for t in &sources {
            let (name, n) = (self.code(t), taken[t]);
            let spot = self.active(t)?;
            if let Some(there) = spot.count {
                if n > there {
                    refuse!("{name} has {there} left; {n} can't be taken");
                }
                spot.count = Some(there - n);
            }
        }
        for n in nodes {
            self.add(n, e)?;
        }
        for t in &sources {
            let spot = self.active(t)?;
            if used_up || spot.count == Some(0) {
                spot.end(e.when(), false);
            }
        }
        Ok(())
    }
}
