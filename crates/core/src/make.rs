//! What a person does at the bench, as the entries that record it. The app's dialogs fill in these
//! structs; the codes, the arithmetic and the checks of what was typed are here.

use crate::condition::{Asked, Asks, Condition, FieldKind, check_fields, render_fields, text};
use crate::event::*;
use crate::library::{Form, Library, Takes, Vessel};
use crate::{Record, Result, error::refuse, state::Track, store::Store, wells};
use chrono::{DateTime, FixedOffset};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Whether it was done, is planned, or carries out a plan.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Done,
    /// For the entry's time.
    Planned,
    CarriesOut(Uuid),
}

/// When, who, and anything else worth saying.
#[derive(Debug, Clone, Default)]
pub struct Entry {
    pub at: DateTime<FixedOffset>,
    pub by: String,
    pub note: String,
    pub mode: Mode,
}

impl Entry {
    /// The entry as it is, for something that is done now and can't be planned.
    pub(crate) fn draft_for(self, track: Uuid, action: Action) -> Draft {
        Entry { mode: Mode::Done, ..self }.draft(track, action)
    }

    fn draft(self, track: Uuid, action: Action) -> Draft {
        let (at, plan, action) = match self.mode {
            Mode::Done => (self.at, None, action),
            Mode::CarriesOut(plan) => (self.at, Some(plan), action),
            Mode::Planned => (now(), None, Action::Planned { due: self.at, step: Box::new(action) }),
        };
        Draft { track, at, by: self.by, note: self.note, plan, action }
    }
    fn planned(&self) -> bool {
        self.mode == Mode::Planned
    }
}

fn now() -> DateTime<FixedOffset> {
    chrono::Local::now().fixed_offset()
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
            version: 1,
            label: self.label.trim().into(),
            from,
            inputs: vec![],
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
    if entry.planned() {
        refuse!("A graph is started when its first vessel is there; plan what comes after");
    }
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
        template: Some(kind.version),
        modules: lib.modules.pins(),
        due: None,
        nodes,
    };
    store.keep_template(kind)?;
    store.record(entry.draft(track, action))?;
    Ok(track)
}

/// A run with samples of any studies in it (qPCR): a graph of its own, linked to theirs.
#[derive(Debug, Clone, Default)]
pub struct Run {
    pub kind: String,
    pub name: String,
    pub fields: Record,
    /// (graph, sample)
    pub inputs: Vec<(Uuid, Uuid)>,
}

pub fn run(store: &mut Store, lib: &Library, entry: Entry, form: Run) -> Result<Uuid> {
    let kind = lib.track(&form.kind);
    let Some((kind, sample)) = kind.and_then(|k| Some((k, k.sample(k.starts.as_deref()?)?))) else { refuse!("Choose what kind of run") };
    if form.name.trim().is_empty() {
        refuse!("Give it a name");
    }
    check_fields(&sample.fields, &form.fields, lib)?;
    let inputs = links(store, &kind.inputs, &form.inputs, entry.planned())?;
    let node = NewNode {
        id: Uuid::now_v7(),
        code: codes(store).next(&sample.prefix),
        class: Class::Sample,
        kind: sample.id.clone(),
        kind_name: sample.name.clone(),
        version: sample.version,
        label: String::new(),
        from: vec![],
        inputs,
        count: None,
        wells: vec![],
        passage: None,
        detail: render_fields(&sample.fields, &form.fields, lib),
        fields: form.fields,
        fixes: false,
    };
    let track = Uuid::now_v7();
    let due = entry.planned().then_some(entry.at);
    let action = Action::TrackStarted {
        kind: kind.id.clone(),
        name: form.name.trim().into(),
        day: None,
        counted: false,
        about: BTreeMap::new(),
        template: Some(kind.version),
        modules: lib.modules.pins(),
        due,
        nodes: vec![node],
    };
    let at = if due.is_some() { now() } else { entry.at };
    store.keep_template(kind)?;
    store.record(Entry { at, mode: Mode::Done, ..entry }.draft(track, action))?;
    Ok(track)
}

/// A planned run is done, as planned or with these changes.
pub fn run_done(store: &mut Store, lib: &Library, track: Uuid, entry: Entry, fields: Record, inputs: &[(Uuid, Uuid)]) -> Result<Uuid> {
    let t = known(store, track)?;
    let kind = lib.template(&t.kind, t.template);
    let Some((kind, n)) = kind.zip(t.nodes.first()) else { refuse!("its graph template isn't in the library") };
    let detail = match lib.sample_version(&n.kind, n.version) {
        Some(s) => {
            check_fields(&s.fields, &fields, lib)?;
            render_fields(&s.fields, &fields, lib)
        }
        None => refuse!("{} isn't in the library", n.kind_name),
    };
    let inputs = links(store, &kind.inputs, inputs, false)?;
    store.record(Entry { mode: Mode::Done, ..entry }.draft(track, Action::Done { fields, detail, inputs }))
}

/// What was measured from a sample, against the `data` fields of its step. The step says what can be
/// recorded; a step that measures nothing refuses, rather than quietly keeping a record nothing reads.
pub fn record(store: &mut Store, lib: &Library, track: Uuid, entry: Entry, node: Uuid, fields: Record) -> Result<Uuid> {
    let t = known(store, track)?;
    let Some(n) = t.node(node) else { refuse!("that sample isn't in this graph") };
    if n.planned {
        refuse!("{} hasn't been made yet, so there is nothing to measure", n.code);
    }
    let (kind, version, name) = (n.kind.clone(), n.version, n.kind_name.clone());
    let Some(s) = lib.sample_version(&kind, version) else { refuse!("{name} isn't in the library") };
    if s.data.is_empty() {
        refuse!("nothing is measured from {}: its step has no data of its own", s.name);
    }
    check_fields(&s.data, &fields, lib)?;
    let detail = render_fields(&s.data, &fields, lib);
    store.record(entry.draft(track, Action::Recorded { node, fields, detail }))
}

/// Samples of other graphs, checked: of a kind that can go in, and there (or at least planned, for a plan).
fn links(store: &Store, kinds: &[String], inputs: &[(Uuid, Uuid)], planned: bool) -> Result<Vec<Link>> {
    if inputs.is_empty() {
        refuse!("Choose the samples that go in");
    }
    let mut out: Vec<Link> = vec![];
    for (track, node) in inputs {
        let t = known(store, *track)?;
        let Some(n) = t.node_or_planned(*node) else { refuse!("a sample that goes in isn't there") };
        if !kinds.contains(&n.kind) {
            refuse!("{} ({}) can't go in", n.code, n.kind_name);
        }
        if n.planned && !planned {
            refuse!("{} is only planned: make it first", n.code);
        }
        if !n.active() {
            refuse!("{} is gone (used up or discarded)", n.code);
        }
        if !out.iter().any(|l| l.node == *node) {
            let text = crate::report::row(t, n).conditions;
            out.push(Link { track: *track, node: *node, code: n.code.clone(), study: t.name.clone(), text });
        }
    }
    Ok(out)
}

/// Move a graph to another version of its template: what it can do from then on.
pub fn retemplate(store: &mut Store, lib: &Library, track: Uuid, entry: Entry, version: u32) -> Result<Uuid> {
    let t = known(store, track)?;
    if t.template == version {
        refuse!("It has this version already");
    }
    let Some(kind) = lib.template(&t.kind, version) else { refuse!("There is no version {version} of this template") };
    store.keep_template(kind)?;
    store.record(Entry { mode: Mode::Done, ..entry }.draft(track, Action::Retemplated { version }))
}

/// Passage: from a dish, flask or wells (or a frozen vial) into new vessels.
#[derive(Debug, Clone, Default)]
pub struct Passage {
    pub from: Vec<Target>,
    pub to: Vec<NewVessel>,
    pub used_up: bool,
}

pub fn passage(store: &mut Store, lib: &Library, track: Uuid, entry: Entry, form: Passage) -> Result<Vec<Uuid>> {
    let t = seen(store, track, &entry)?;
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

/// Where something is put: one of the library's storage units, a box, a position in it.
#[derive(Debug, Clone, Default)]
pub struct Put {
    pub unit: String,
    pub box_name: String,
    pub position: String,
}

impl Put {
    fn place(&self, lib: &Library) -> Result<Place> {
        let Some(u) = lib.unit(self.unit.trim()) else { refuse!("Choose a storage unit") };
        Ok(Place {
            unit: u.id.clone(),
            unit_name: u.name.clone(),
            temperature: Some(u.temperature),
            box_name: self.box_name.trim().into(),
            position: self.position.trim().into(),
        })
    }
}

/// Put things somewhere (else).
pub fn put(store: &mut Store, lib: &Library, track: Uuid, entry: Entry, nodes: Vec<Uuid>, form: &Put) -> Result<Uuid> {
    let place = form.place(lib)?;
    let t = known(store, track)?;
    let frozen = nodes.iter().filter_map(|n| t.node(*n)).find(|n| lib.sample(&n.kind).is_some_and(|s| s.frozen));
    if let Some(n) = frozen.filter(|_| place.box_name.is_empty()) {
        refuse!("Name the box {} is in", n.code);
    }
    store.record(entry.draft(track, Action::Stored { nodes, location: place.text(), place: Some(place) }))
}

/// The study is done. What is still in culture is discarded first, if `discard` says so.
pub fn complete(store: &mut Store, track: Uuid, entry: Entry, discard: bool) -> Result<Uuid> {
    let t = known(store, track)?;
    let growing: Vec<Target> = t.nodes.iter().filter(|n| n.class == Class::Vessel).flat_map(|n| n.targets()).collect();
    // (Before anything is discarded for it.)
    if t.completed.is_some() {
        refuse!("This study is completed already");
    }
    if !t.plans.is_empty() || t.nodes.first().is_some_and(|n| n.planned) {
        refuse!("Something is still planned. Do it, or drop the plan, first");
    }
    if discard && !growing.is_empty() && t.completed.is_none() {
        store.record(entry.clone().draft(track, Action::Discarded { targets: growing }))?;
    }
    store.record(entry.draft(track, Action::Completed))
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
    /// Nothing is left of the source, although taking this doesn't use it up by itself (RNA into cDNA).
    pub last: bool,
    /// Where it is put; a frozen sample has to have a unit and a box.
    pub place: Option<Put>,
}

pub fn take(store: &mut Store, lib: &Library, track: Uuid, entry: Entry, form: Take) -> Result<Vec<Uuid>> {
    let t = seen(store, track, &entry)?;
    // As this graph's template has it.
    let template = lib.template(&t.kind, t.template);
    let Some(s) = template.and_then(|k| k.sample(&form.sample)) else { refuse!("Choose what is taken") };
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
    let place = form.place.as_ref().filter(|_| s.stored).map(|p| p.place(lib)).transpose()?;
    let planned = entry.planned();
    if s.frozen && !planned && place.as_ref().is_none_or(|p| p.box_name.is_empty()) {
        refuse!("{}: say which storage unit and box it goes into", s.name);
    }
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
                version: s.version,
                label: form.label.trim().into(),
                count: taken.map(|n| n * group.len() as u32),
                from: group.iter().map(|x| Source { target: x.clone(), taken }).collect(),
                inputs: vec![],
                wells: vec![],
                passage: None,
                fields: form.fields.clone(),
                detail: detail.clone(),
                fixes: s.fixes,
            });
        }
    }
    let ids: Vec<Uuid> = nodes.iter().map(|n| n.id).collect();
    let used_up = s.takes == Takes::All || (s.takes == Takes::Count && !counted) || (s.takes == Takes::None && form.last);
    let (at, by) = (entry.at, entry.by.clone());
    store.record(entry.draft(track, Action::Derived { nodes, used_up }))?;
    if let Some(place) = place.filter(|_| !planned) {
        let stored = Action::Stored { nodes: ids.clone(), location: place.text(), place: Some(place) };
        store.record(Entry { at, by, ..Default::default() }.draft(track, stored))?;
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
    let t = seen(store, track, &entry)?;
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

/// Withdraw, count, discard, note, reopen.
/// Count something again, as a thing in its own right at the moment it was counted.
///
/// The new node carries the same code as the one it follows: the dish on the bench still says what
/// it says, and a label printed for it is still true. What tells the two apart is when each was
/// made. The one counted before it is over — not discarded, since nothing was thrown away; it was
/// looked at again, and what it is now is this.
pub fn count_again(store: &mut Store, track: Uuid, entry: Entry, target: &crate::event::Target, count: u32) -> Result<Uuid> {
    let known = known(store, track)?;
    let Some(was) = known.node(target.node) else { refuse!("what was counted isn't there") };
    if was.spot(target.well.as_deref()).is_none_or(|s| s.count.is_none()) {
        refuse!("nothing is counted in {}", was.code);
    }
    let node = crate::event::NewNode {
        id: Uuid::now_v7(),
        code: was.code.clone(),
        class: was.class,
        kind: was.kind.clone(),
        kind_name: was.kind_name.clone(),
        version: was.version,
        label: was.label.clone(),
        from: vec![crate::event::Source { target: target.clone(), taken: None }],
        inputs: was.inputs.clone(),
        count: Some(count),
        wells: vec![],
        fields: was.fields.clone(),
        passage: was.passage,
        detail: was.detail.clone(),
        fixes: was.fixes,
    };
    store.record(entry.draft(track, Action::Recounted { from: target.clone(), node }))
}

pub fn other(store: &mut Store, track: Uuid, entry: Entry, action: Action) -> Result<Uuid> {
    match &action {
        Action::Noted { .. } if entry.note.trim().is_empty() => refuse!("The note is empty"),
        Action::Reopened if known(store, track)?.completed.is_none() => refuse!("This study isn't completed"),
        _ => store.record(entry.draft(track, action)),
    }
}

/// What was different from the plan.
#[derive(Debug, Clone, Default)]
pub struct Changes {
    /// How many there were, where they are counted: in each vessel or well made, or taken from each source. By node.
    pub counts: BTreeMap<Uuid, u32>,
    /// The condition's values, or the samples' fields.
    pub record: Option<Record>,
    pub place: Option<Put>,
}

/// Do what was planned: the same vessels, samples and codes, at the time it was really done.
pub fn carry_out(store: &mut Store, lib: &Library, track: Uuid, entry: Entry, plan: Uuid, changes: Changes) -> Result<()> {
    let t = known(store, track)?;
    let Some(p) = t.plans.iter().find(|p| p.event == plan) else { refuse!("This plan was carried out or dropped already") };
    let entry = Entry { mode: Mode::CarriesOut(plan), ..entry };
    let mut step = p.step.clone();
    // What it is done to may be planned itself: that comes first.
    for id in p.step_targets() {
        if let Some(n) = t.ahead().node(id).filter(|_| t.node(id).is_none()) {
            refuse!("{} is only planned: make it first", n.code);
        }
    }
    let mut stored = None;
    match &mut step {
        Action::Applied { condition, record, targets, stain: is_stain, .. } => {
            let record = changes.record.unwrap_or_else(|| record.clone());
            let (condition, targets) = (condition.clone(), targets.clone());
            match is_stain {
                true => stain(store, lib, track, entry, &condition, record, targets)?,
                false => apply(store, lib, track, entry, &condition, record, targets)?,
            };
            return Ok(());
        }
        Action::Derived { nodes, .. } => {
            for n in nodes.iter_mut() {
                if let Some(count) = changes.counts.get(&n.id).copied() {
                    if count == 0 {
                        refuse!("{}: say how many", n.code);
                    }
                    let many = if n.wells.is_empty() { n.from.len() as u32 } else { 1 };
                    n.wells.iter_mut().for_each(|w| w.count = Some(count));
                    if n.wells.is_empty() {
                        n.count = Some(count * many);
                    }
                    let taken = if n.wells.is_empty() { count } else { count * n.wells.len() as u32 };
                    n.from.iter_mut().for_each(|s| s.taken = s.taken.map(|_| taken));
                }
                let Some(s) = lib.sample_version(&n.kind, n.version).filter(|_| n.class == Class::Sample) else { continue };
                if let Some(record) = &changes.record {
                    check_fields(&s.fields, record, lib)?;
                    (n.fields, n.detail) = (record.clone(), render_fields(&s.fields, record, lib));
                }
                let place = changes.place.as_ref().filter(|_| s.stored).map(|p| p.place(lib)).transpose()?;
                if s.frozen && place.as_ref().is_none_or(|p| p.box_name.is_empty()) {
                    refuse!("{}: say which storage unit and box it goes into", s.name);
                }
                if let Some(place) = place {
                    stored.get_or_insert((vec![], place)).0.push(n.id);
                }
            }
        }
        _ => {}
    }
    let after = Entry { at: entry.at, by: entry.by.clone(), ..Default::default() };
    store.record(entry.draft(track, step))?;
    if let Some((nodes, place)) = stored {
        store.record(after.draft(track, Action::Stored { nodes, location: place.text(), place: Some(place) }))?;
    }
    Ok(())
}

/// The graph an entry is about: for a plan, with what is planned already.
fn seen<'a>(store: &'a Store, id: Uuid, entry: &Entry) -> Result<&'a Track> {
    let t = known(store, id)?;
    Ok(if entry.planned() { t.ahead() } else { t })
}

fn known(store: &Store, id: Uuid) -> Result<&Track> {
    match store.track(id) {
        Some(t) => Ok(t),
        None => refuse!("this tracking graph isn't there"),
    }
}
