//! What a person does at the bench, as the entries that record it. The app's dialogs fill in these
//! structs; the codes, the arithmetic and the checks of what was typed are here.

use crate::condition::{Condition, FieldKind, check_fields, render_fields, text};
use crate::event::*;
use crate::library::{Form, Library, Takes, Vessel};
use crate::{Record, Result, error::refuse, state::Track, store::Store, wells};
use chrono::NaiveDate;
use std::collections::BTreeMap;
use uuid::Uuid;

/// When, who, and anything else worth saying.
#[derive(Debug, Clone)]
pub struct Entry {
    pub date: NaiveDate,
    pub by: String,
    pub note: String,
}

impl Entry {
    fn draft(self, track: Uuid, action: Action) -> Draft {
        Draft { track, date: self.date, by: self.by, note: self.note, action }
    }
}

/// A new dish, flask or plate.
#[derive(Debug, Clone, Default)]
pub struct NewVessel {
    pub vessel: String,
    pub label: String,
    /// Where they are counted: how many go in (a plate: in each well).
    pub count: Option<u32>,
    /// A plate: wells used, and which of them have a coverslip (see `wells::list`).
    pub wells: String,
    pub coverslips: String,
    pub passage: Option<u32>,
}

impl NewVessel {
    fn node(&self, code: String, v: &Vessel, counted: bool, from: Vec<Source>) -> Result<NewNode> {
        if counted && self.count.is_none_or(|c| c == 0) {
            refuse!("{}: say how many {}", v.name, if v.form == Form::Plate { "go in each well" } else { "go in" });
        }
        let count = self.count.filter(|_| counted);
        let mut used = vec![];
        if v.form == Form::Plate {
            let names = wells::list(&self.wells, v.rows, v.cols)?;
            let slips = wells::list(&self.coverslips, v.rows, v.cols)?;
            if names.is_empty() {
                refuse!("{}: say which wells are used", v.name);
            }
            if let Some(w) = slips.iter().find(|w| !names.contains(w)) {
                refuse!("{}: {w} has a coverslip but is not among the wells used", v.name);
            }
            used = names.into_iter().map(|well| NewWell { coverslip: slips.contains(&well), well, count }).collect();
        }
        Ok(NewNode {
            id: Uuid::now_v7(),
            code,
            class: Class::Vessel,
            kind: v.id.clone(),
            kind_name: v.name.clone(),
            label: self.label.trim().into(),
            from,
            count: if used.is_empty() { count } else { None },
            wells: used,
            passage: self.passage,
            fields: Record::new(),
            detail: String::new(),
            fixes: false,
        })
    }
    /// How many it takes in all.
    fn total(&self, v: &Vessel) -> Result<u32> {
        let wells = if v.form == Form::Plate { wells::list(&self.wells, v.rows, v.cols)?.len() as u32 } else { 1 };
        Ok(self.count.unwrap_or(0).saturating_mul(wells))
    }
}

/// Codes for vessels or samples made together: each prefix counts on.
struct Codes<'a> {
    store: &'a Store,
    given: BTreeMap<String, usize>,
}
impl Codes<'_> {
    fn next(&mut self, prefix: &str) -> String {
        let n = self.given.entry(prefix.into()).or_default();
        *n += 1;
        self.store.next_codes(prefix, *n).pop().unwrap_or_default()
    }
}
fn codes(store: &Store) -> Codes<'_> {
    Codes { store, given: BTreeMap::new() }
}

fn vessel<'a>(lib: &'a Library, id: &str) -> Result<&'a Vessel> {
    match lib.vessel(id) {
        Some(v) => Ok(v),
        None => refuse!("Choose a dish, flask or plate"),
    }
}

/// The worksheet's header: a new tracking graph with its source vessels. Returns the graph's id.
#[derive(Debug, Clone, Default)]
pub struct Start {
    pub kind: String,
    pub name: String,
    pub day: Option<i64>,
    pub about: BTreeMap<String, Record>,
    pub vessels: Vec<NewVessel>,
}

pub fn start(store: &mut Store, lib: &Library, entry: Entry, form: Start) -> Result<Uuid> {
    let Some(kind) = lib.track(&form.kind) else { refuse!("Choose what is tracked") };
    if form.name.trim().is_empty() {
        refuse!("Give it a name");
    }
    if kind.age && form.day.is_none() {
        refuse!("Day is missing (its age in days on that date)");
    }
    let mut about = BTreeMap::new();
    for id in &kind.about {
        let Some(c) = lib.condition(id) else { continue };
        let record = form.about.get(id).cloned().unwrap_or_default();
        c.check(&record, lib)?;
        let text = c.render(&record, lib, true);
        if !text.is_empty() {
            about.insert(id.clone(), About { name: c.name.clone(), record, text });
        }
    }
    if form.vessels.is_empty() {
        refuse!("Add at least one vessel");
    }
    let mut nodes = vec![];
    let mut codes = codes(store);
    for new in &form.vessels {
        let v = vessel(lib, &new.vessel)?;
        nodes.push(new.node(codes.next(&v.prefix), v, kind.counted, vec![])?);
    }
    let track = Uuid::now_v7();
    let action = Action::TrackStarted {
        kind: kind.id.clone(),
        name: form.name.trim().into(),
        day: form.day.filter(|_| kind.age),
        counted: kind.counted,
        about,
        nodes,
    };
    store.record(entry.draft(track, action))?;
    Ok(track)
}

/// Passage: from a dish, flask or wells (or a frozen vial) into new vessels.
#[derive(Debug, Clone, Default)]
pub struct Passage {
    pub from: Vec<Target>,
    pub to: Vec<NewVessel>,
    pub used_up: bool,
}

pub fn passage(store: &mut Store, lib: &Library, track: Uuid, entry: Entry, form: Passage) -> Result<Vec<Uuid>> {
    let t = known(store, track)?;
    if form.to.is_empty() {
        refuse!("Add at least one vessel");
    }
    let counted = form.from.iter().any(|x| t.spot(x).is_some_and(|s| s.count.is_some()));
    if counted && form.from.len() != 1 {
        refuse!("Move organoids from one dish or well at a time, so that what remains in each is right");
    }
    let mut nodes = vec![];
    let mut codes = codes(store);
    for new in &form.to {
        let v = vessel(lib, &new.vessel)?;
        let taken = if counted { Some(new.total(v)?) } else { None };
        let from = form.from.iter().map(|x| Source { target: x.clone(), taken }).collect();
        nodes.push(new.node(codes.next(&v.prefix), v, counted, from)?);
    }
    let ids = nodes.iter().map(|n| n.id).collect();
    store.record(entry.draft(track, Action::Derived { nodes, used_up: form.used_up }))?;
    Ok(ids)
}

/// Fixing, embedding, sectioning, lysing, freezing, imaging: one sample from each source, or one
/// from all of them together.
#[derive(Debug, Clone, Default)]
pub struct Take {
    pub sample: String,
    pub from: Vec<Target>,
    /// Where they are counted: how many from each source.
    pub count: Option<u32>,
    /// How many samples from each source.
    pub copies: u32,
    pub pooled: bool,
    pub label: String,
    pub fields: Record,
    pub location: String,
}

pub fn take(store: &mut Store, lib: &Library, track: Uuid, entry: Entry, form: Take) -> Result<Vec<Uuid>> {
    let t = known(store, track)?;
    let Some(s) = lib.sample(&form.sample) else { refuse!("Choose what is taken") };
    check_fields(&s.fields, &form.fields, lib)?;
    if form.from.is_empty() {
        refuse!("Choose what it is taken from");
    }
    let copies = if s.copies { form.copies } else { 1 };
    if !(1..=200).contains(&copies) {
        refuse!("How many: 1 to 200");
    }
    let mut counted = false;
    for x in &form.from {
        let Some(spot) = t.spot(x) else { refuse!("{} is not in use", t.code(x)) };
        if s.coverslip && !spot.coverslip {
            refuse!("{} has no coverslip", t.code(x));
        }
        counted |= spot.count.is_some();
    }
    let by_number = counted && s.takes == Takes::Count;
    if by_number && form.count.is_none_or(|c| c == 0) {
        refuse!("Say how many are taken");
    }
    let taken = form.count.filter(|_| by_number);
    let detail = render_fields(&s.fields, &form.fields, lib);
    let groups: Vec<Vec<Target>> = match form.pooled && s.pool {
        true => vec![form.from.clone()],
        false => form.from.iter().map(|x| vec![x.clone()]).collect(),
    };
    let mut codes = codes(store);
    let mut nodes = vec![];
    for group in groups {
        for _ in 0..copies {
            nodes.push(NewNode {
                id: Uuid::now_v7(),
                code: codes.next(&s.prefix),
                class: Class::Sample,
                kind: s.id.clone(),
                kind_name: s.name.clone(),
                label: form.label.trim().into(),
                count: taken.map(|n| n * group.len() as u32),
                from: group.iter().map(|x| Source { target: x.clone(), taken }).collect(),
                wells: vec![],
                passage: None,
                fields: form.fields.clone(),
                detail: detail.clone(),
                fixes: s.fixes,
            });
        }
    }
    let ids: Vec<Uuid> = nodes.iter().map(|n| n.id).collect();
    let used_up = s.takes == Takes::All || (s.takes == Takes::Count && !counted);
    let (date, by) = (entry.date, entry.by.clone());
    store.record(entry.draft(track, Action::Derived { nodes, used_up }))?;
    if !form.location.trim().is_empty() && s.stored {
        let stored = Action::Stored { nodes: ids.clone(), location: form.location.trim().into() };
        store.record(Entry { date, by, note: String::new() }.draft(track, stored))?;
    }
    Ok(ids)
}

/// Apply a condition to a culture.
pub fn apply(
    store: &mut Store,
    lib: &Library,
    track: Uuid,
    entry: Entry,
    condition: &str,
    record: Record,
    targets: Vec<Target>,
) -> Result<Uuid> {
    let Some(c) = lib.condition(condition) else { refuse!("Choose a condition") };
    c.check(&record, lib)?;
    applied(store, lib, track, entry, c, record, targets)
}

/// Stain slides or coverslips of one graph. A sample without regions (a coverslip) has one unnamed
/// section: its region is not asked for.
pub fn stain(
    store: &mut Store,
    lib: &Library,
    track: Uuid,
    entry: Entry,
    condition: &str,
    record: Record,
    targets: Vec<Target>,
) -> Result<Uuid> {
    let Some(c) = lib.condition(condition) else { refuse!("The staining condition isn't in the library") };
    let t = known(store, track)?;
    let mut regions = true;
    for x in &targets {
        let kind = t.node(x.node).and_then(|n| lib.sample(&n.kind));
        match kind.filter(|k| k.stain.as_deref() == Some(condition)) {
            Some(k) => regions &= !k.regions.is_empty(),
            None => refuse!("{} can't be stained", t.code(x)),
        }
    }
    let mut checked = record.clone();
    if !regions {
        name_regions(c, &mut checked, lib);
    }
    c.check(&checked, lib)?;
    applied(store, lib, track, entry, c, record, targets)
}

/// Give each section without a region the first there is, so that the rest of it can be checked.
fn name_regions(c: &Condition, record: &mut Record, lib: &Library) {
    let Some(list) = c.fields.iter().find(|f| f.kind == FieldKind::Items) else { return };
    let Some(region) = list.condition.as_deref().and_then(|s| lib.condition(s)?.fields.iter().find(|f| f.closed())) else { return };
    let Some(first) = region.options.first() else { return };
    if let Some(sections) = record.get_mut(&list.key).and_then(|v| v.as_array_mut()) {
        for s in sections.iter_mut().filter_map(|s| s.as_object_mut()).filter(|s| text(s, &region.key).is_empty()) {
            s.insert(region.key.clone(), first.value.clone().into());
        }
    }
}

fn applied(
    store: &mut Store,
    lib: &Library,
    track: Uuid,
    entry: Entry,
    c: &Condition,
    record: Record,
    targets: Vec<Target>,
) -> Result<Uuid> {
    let detail = c.render(&record, lib, true);
    let text = Some(c.render(&record, lib, false)).filter(|t| !t.is_empty()).unwrap_or(detail.clone());
    let stain = lib.samples.iter().any(|s| s.stain.as_deref() == Some(c.id.as_str()));
    let action =
        Action::Applied { condition: c.id.clone(), name: c.name.clone(), record, text, detail, replaces: c.replaces, stain, targets };
    store.record(entry.draft(track, action))
}

/// Withdraw, count, store, discard, note.
pub fn other(store: &mut Store, track: Uuid, entry: Entry, action: Action) -> Result<Uuid> {
    match &action {
        Action::Stored { location, .. } if location.trim().is_empty() => refuse!("Say where it is stored"),
        Action::Noted { .. } if entry.note.trim().is_empty() => refuse!("The note is empty"),
        _ => store.record(entry.draft(track, action)),
    }
}

fn known(store: &Store, id: Uuid) -> Result<&Track> {
    match store.track(id) {
        Some(t) => Ok(t),
        None => refuse!("this tracking graph isn't there"),
    }
}
