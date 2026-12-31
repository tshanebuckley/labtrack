//! The dialogs: one form per thing that can be done, each with its date, initials and note. What is
//! typed goes to `labtrack_core::make`, which checks it; a refusal is shown in the dialog.

use crate::form::{RecordForm, date_input, date_value, example, pick, text_input, value};
use crate::look::{faint, labelled};
use crate::shell::{Screen, Shell};
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Disableable, Selectable, Sizable, WindowExt,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    date_picker::{DatePicker, DatePickerState},
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Input, InputState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::condition::{Asked, Asks, Condition, FieldKind, items, text};
use labtrack_core::event::{Action, Class, Place, Target, moment, time_now};
use labtrack_core::library::{Form, Library, Sample, StorageUnit, Takes};
use labtrack_core::make::{self, Changes, Entry, Mode, NewVessel, Passage, Put, Run, Start, Take};
use labtrack_core::{Error, Record};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use uuid::Uuid;

/// What a dialog is for.
pub enum Ask {
    Start,
    Passage,
    Apply,
    Take(Option<String>),
    Withdraw(Uuid),
    Count,
    Store,
    Discard,
    Note,
    Void(Uuid),
    /// Stain these slides and coverslips.
    Stain(Vec<(Uuid, Uuid)>),
    Complete,
    Reopen,
    /// A new storage unit, or the one to change.
    Unit(Option<String>),
    /// Do what was planned.
    CarryOut(Uuid),
    /// A run (of this kind) with these samples in it.
    Run(String, Vec<Uuid>),
    /// The planned run is done.
    RunDone,
    /// Move the graph to another version of its template.
    Retemplate(u32),
    /// What was measured from the selected sample, against its step's data fields.
    Record,
}

/// A sample that can go into a run.
#[derive(Clone)]
struct RunInput {
    track: Uuid,
    node: Uuid,
    kind: String,
    planned: bool,
    code: String,
    study: String,
    text: String,
}

/// Where something is put: a storage unit (or a new one, added here), the box and a position.
struct PlaceInputs {
    unit: Option<String>,
    adding: Option<UnitInputs>,
    box_name: Entity<InputState>,
    position: Entity<InputState>,
}

struct UnitInputs {
    id: Entity<InputState>,
    name: Entity<InputState>,
    temperature: Entity<InputState>,
    note: Entity<InputState>,
}

struct VesselInputs {
    kind: String,
    label: Entity<InputState>,
    count: Entity<InputState>,
    wells: Entity<InputState>,
    coverslips: Entity<InputState>,
    passage: Entity<InputState>,
}

/// The staining worksheet's table: one column per region, rows of dilution, protein, secondary...
struct StainTable {
    /// Keys in the condition: its list of sections, a section's region, a section's list of stains.
    keys: [String; 3],
    /// The sheet's columns; one unnamed for a coverslip.
    regions: Vec<String>,
    /// Those there is a section on: a slide need not have all.
    on: Vec<bool>,
    name: Entity<InputState>,
    /// Boxed: a condition carries every setting the shared contract knows, which is twenty of them,
    /// and this table sits in the largest variant of `What`. Inline it made that variant big enough
    /// for clippy to object, and the whole of it is read through a reference anyway.
    stain: Box<Condition>,
    /// stains[row][region][field]
    stains: Vec<Vec<Vec<Entity<InputState>>>>,
}

enum What {
    Start {
        kind: String,
        name: Entity<InputState>,
        day: Entity<InputState>,
        about: Vec<(String, Entity<RecordForm>)>,
        vessels: Vec<VesselInputs>,
    },
    Passage {
        vessels: Vec<VesselInputs>,
        used_up: bool,
    },
    Apply {
        condition: String,
        form: Entity<RecordForm>,
    },
    Record {
        form: Entity<RecordForm>,
    },
    Take {
        sample: Sample,
        choices: Vec<Sample>,
        form: Entity<RecordForm>,
        count: Entity<InputState>,
        copies: Entity<InputState>,
        label: Entity<InputState>,
        place: PlaceInputs,
        pooled: bool,
        last: bool,
    },
    CarryOut {
        plan: Uuid,
        says: String,
        /// How many, where they are counted: node, its code and what it is.
        counts: Vec<(Uuid, String, Entity<InputState>)>,
        table: Option<StainTable>,
        form: Option<Entity<RecordForm>>,
        /// Where it is put, and whether that has to be said.
        place: Option<(PlaceInputs, bool)>,
    },
    Run {
        kind: String,
        /// The kinds of sample that go in.
        inputs: Vec<String>,
        name: Option<Entity<InputState>>,
        form: Entity<RecordForm>,
        find: Entity<InputState>,
        chosen: BTreeSet<Uuid>,
    },
    Retemplate(u32),
    Withdraw(Uuid),
    Count(Entity<InputState>),
    Store(PlaceInputs),
    Discard,
    Note,
    Void(Uuid),
    Stain {
        slides: Vec<(Uuid, Uuid)>,
        table: Option<StainTable>,
        form: Entity<RecordForm>,
        condition: String,
    },
    Complete {
        growing: Vec<String>,
        discard: bool,
    },
    Reopen,
    Unit(UnitInputs),
}

pub struct Sheet {
    what: What,
    lib: Rc<Library>,
    /// What it is about, as text, and as targets.
    about: String,
    track: Uuid,
    track_kind: String,
    targets: Vec<Target>,
    /// How many there are to take from, where they are counted.
    there: Option<u32>,
    counted: bool,
    /// Boxes in use, by storage unit.
    boxes: BTreeMap<String, BTreeSet<String>>,
    date: Entity<DatePickerState>,
    time: Entity<InputState>,
    by: Entity<InputState>,
    note: Entity<InputState>,
    /// It is planned, not done: for the date and time given. `only`: what it is about is itself planned.
    planned: bool,
    only_planned: bool,
    inputs: Vec<RunInput>,
    pub error: Option<String>,
}

fn number(state: &Entity<InputState>, name: &str, cx: &App) -> Result<Option<u32>, Error> {
    let v = value(state, cx);
    match v.is_empty() {
        true => Ok(None),
        false => v.parse().map(Some).map_err(|_| Error::Rule(format!("{name}: {v:?} is not a whole number"))),
    }
}

impl UnitInputs {
    fn new(unit: &StorageUnit, window: &mut Window, cx: &mut App) -> Self {
        let temperature = if unit.id.is_empty() { String::new() } else { unit.temperature.to_string() };
        Self {
            id: text_input(&unit.id, "e.g. FRZ-2", window, cx),
            name: text_input(&unit.name, "e.g. Tall freezer, room 214", window, cx),
            temperature: text_input(&temperature, "e.g. -80", window, cx),
            note: text_input(&unit.note, "", window, cx),
        }
    }
    fn read(&self, cx: &App) -> Result<StorageUnit, Error> {
        // (A minus sign copied from a document is often the typographic one.)
        let typed = value(&self.temperature, cx).replace(['\u{2212}', '\u{2013}'], "-");
        let typed = typed.trim_end_matches("°C").trim();
        let temperature = typed.parse().map_err(|_| Error::Rule(format!("Temperature: {typed:?} is not a number of °C")))?;
        Ok(StorageUnit { id: value(&self.id, cx), name: value(&self.name, cx), temperature, note: value(&self.note, cx) })
    }
    fn render(&self, cx: &App) -> Div {
        div()
            .flex()
            .gap_3()
            .child(labelled("ID *", Input::new(&self.id).id("unit-id"), cx).w(px(110.)))
            .child(labelled("Name", Input::new(&self.name).id("unit-name"), cx).flex_1())
            .child(labelled("Temperature (°C) *", Input::new(&self.temperature).id("unit-temperature"), cx).w(px(130.)))
    }
}

impl PlaceInputs {
    fn new(now: Option<&Place>, window: &mut Window, cx: &mut App) -> Self {
        let now = now.cloned().unwrap_or_default();
        Self {
            unit: Some(now.unit).filter(|u| !u.is_empty()),
            adding: None,
            box_name: text_input(&now.box_name, "e.g. HSV 4", window, cx),
            position: text_input(&now.position, "e.g. A1", window, cx),
        }
    }
}

impl VesselInputs {
    fn new(kind: &str, passage: Option<u32>, window: &mut Window, cx: &mut App) -> Self {
        Self {
            kind: kind.into(),
            label: text_input("", "e.g. Mock", window, cx),
            count: text_input("", "", window, cx),
            wells: text_input("all", "e.g. A1-B3, row C", window, cx),
            coverslips: text_input("none", "e.g. all, row D", window, cx),
            passage: text_input(&passage.map(|p| p.to_string()).unwrap_or_default(), "", window, cx),
        }
    }
    fn read(&self, cx: &App) -> Result<NewVessel, Error> {
        Ok(NewVessel {
            vessel: self.kind.clone(),
            label: value(&self.label, cx),
            count: number(&self.count, "Number of organoids", cx)?,
            wells: value(&self.wells, cx),
            coverslips: value(&self.coverslips, cx),
            passage: number(&self.passage, "Passage number", cx)?,
        })
    }
}

impl StainTable {
    /// The worksheet's table for a staining condition, if it has a panel's shape: a list of sections,
    /// each with a list of stains.
    fn new(lib: &Library, condition: &str, regions: Vec<String>, window: &mut Window, cx: &mut App) -> Option<Self> {
        let list = |id: &str| lib.condition(id)?.fields.iter().find(|f| f.kind == FieldKind::Items).cloned();
        let sections = list(condition)?;
        let section = lib.condition(sections.condition.as_deref()?)?;
        let stains = list(&section.id)?;
        let stain = lib.condition(stains.condition.as_deref()?)?.clone();
        let region = section.fields.iter().find(|f| f.kind != FieldKind::Items)?.key.clone();
        let regions = if regions.is_empty() { vec![String::new()] } else { regions };
        let mut table = Self {
            keys: [sections.key, region, stains.key],
            on: vec![true; regions.len()],
            regions,
            name: text_input("", "e.g. Neural markers", window, cx),
            stain: Box::new(stain),
            stains: vec![],
        };
        table.add(window, cx);
        Some(table)
    }
    /// With a sheet's values in it, to change them.
    fn fill(&mut self, record: &Record, window: &mut Window, cx: &mut App) {
        let name = text(record, "name").to_string();
        self.name.update(cx, |s, cx| s.set_value(name, window, cx));
        let sections = items(record, &self.keys[0]);
        for r in 0..self.regions.len() {
            let section = sections.iter().find(|s| text(s, &self.keys[1]) == self.regions[r]);
            self.on[r] = section.is_some();
            for (n, stain) in section.map(|s| items(s, &self.keys[2])).unwrap_or_default().iter().enumerate() {
                while self.stains.len() <= n {
                    self.add(window, cx);
                }
                for (field, state) in self.stain.fields().iter().zip(&self.stains[n][r]) {
                    let v = text(stain, &field.key).to_string();
                    state.update(cx, |s, cx| s.set_value(v, window, cx));
                }
            }
        }
    }
    fn add(&mut self, window: &mut Window, cx: &mut App) {
        let one = |window: &mut Window, cx: &mut App| {
            self.stain.fields().iter().map(|f| text_input("", &example(f.placeholder.as_deref()), window, cx)).collect()
        };
        let row = self.regions.iter().map(|_| one(window, cx)).collect();
        self.stains.push(row);
    }
    fn record(&self, cx: &App) -> Record {
        let fields = self.stain.fields();
        let mut sections = vec![];
        for (r, region) in self.regions.iter().enumerate().filter(|(r, _)| self.on[*r]) {
            let mut stains = vec![];
            for row in &self.stains {
                let filled = fields.iter().zip(&row[r]).map(|(f, s)| (f.key.clone(), Value::String(value(s, cx)))).filter(|(_, v)| v != "");
                let stain: Record = filled.collect();
                if !stain.is_empty() {
                    stains.push(Value::Object(stain));
                }
            }
            if !stains.is_empty() {
                let mut section = Record::new();
                if !region.is_empty() {
                    section.insert(self.keys[1].clone(), json!(region));
                }
                section.insert(self.keys[2].clone(), Value::Array(stains));
                sections.push(Value::Object(section));
            }
        }
        let mut out = Record::new();
        if !value(&self.name, cx).is_empty() {
            out.insert("name".into(), json!(value(&self.name, cx)));
        }
        out.insert(self.keys[0].clone(), Value::Array(sections));
        out
    }
    fn copy_first(&self, window: &mut Window, cx: &mut App) {
        let on: Vec<usize> = (0..self.regions.len()).filter(|r| self.on[*r]).collect();
        let Some((first, others)) = on.split_first() else { return };
        for row in &self.stains {
            for region in others.iter().map(|r| &row[*r]) {
                for (from, to) in row[*first].iter().zip(region) {
                    let v = from.read(cx).value();
                    to.update(cx, |s, cx| s.set_value(v, window, cx));
                }
            }
        }
    }
}

impl Shell {
    pub fn ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let lib = self.lib.clone();
        let selected = self.selected();
        let targets = self.targets();
        let (title, ok) = match &ask {
            Ask::Start => ("New tracking graph", "Start tracking"),
            Ask::Passage if selected.is_some_and(|(_, n)| n.class == Class::Sample) => ("Thaw into culture", "Record the thaw"),
            Ask::Passage => ("Passage", "Record the passage"),
            Ask::Apply => ("Apply a condition", "Apply"),
            Ask::Take(_) => ("Take a sample", "Record"),
            Ask::Withdraw(_) => ("Withdraw a condition", "Withdraw"),
            Ask::Count => ("Count again", "Record the count"),
            Ask::Record => ("Readings", "Record"),
            Ask::Store => ("Where it is stored", "Record"),
            Ask::Discard => ("Discard", "Discard"),
            Ask::Note => ("Add a note", "Add the note"),
            Ask::Void(_) => ("Correct a mistake", "Take the entry back"),
            Ask::Stain(_) => ("Staining sheet", "Record the staining"),
            Ask::Complete => ("Complete the study", "Complete it"),
            Ask::Reopen => ("Reopen the study", "Reopen it"),
            Ask::Unit(None) => ("Add a storage unit", "Add it"),
            Ask::Unit(Some(_)) => ("Change a storage unit", "Save"),
            Ask::CarryOut(_) => ("Record what was planned", "Record it"),
            Ask::Run(..) => ("New run", "Record the run"),
            Ask::RunDone => ("Record the planned run", "Record the run"),
            Ask::Retemplate(_) => ("Update the graph template", "Update it"),
        };
        let track = selected.map(|(t, _)| t.id).unwrap_or_default();
        let track_kind = selected.map(|(t, _)| t.kind.clone()).unwrap_or_default();
        let counted = selected.is_some_and(|(t, _)| targets.iter().any(|x| t.spot(x).is_some_and(|s| s.count.is_some())));
        // (Taken from each well alike: the well with the fewest sets the limit.)
        let there = selected.and_then(|(t, _)| targets.iter().filter_map(|x| t.spot(x)?.count).min());
        let next_passage = selected.and_then(|(_, n)| n.passage).map(|p| p + 1);
        let from = selected.map(|(_, n)| if n.class == Class::Vessel { "vessel".to_string() } else { n.kind.clone() }).unwrap_or_default();
        let about = match (&ask, selected) {
            (Ask::Start | Ask::Unit(_) | Ask::Run(..), _) | (_, None) => String::new(),
            (Ask::Complete | Ask::Reopen | Ask::RunDone | Ask::Retemplate(_), Some((t, _))) => t.name.clone(),
            (Ask::CarryOut(_), Some((t, _))) => t.name.clone(),
            (Ask::Stain(slides), _) => {
                slides.iter().filter_map(|(t, n)| Some(self.store.track(*t)?.node(*n)?.code.clone())).collect::<Vec<_>>().join(", ")
            }
            (Ask::Void(id), Some((t, _))) => t
                .events
                .iter()
                .find(|e| e.id == *id)
                .map(|e| format!("{}  {}", e.when(), labtrack_core::report::says(t, e)))
                .unwrap_or_default(),
            (Ask::Withdraw(id), Some((_, n))) => {
                n.exposures().iter().find(|x| x.event == *id).map(|x| x.detail.clone()).unwrap_or_default()
            }
            (_, Some((_, n))) => {
                let wells: Vec<String> = targets.iter().filter_map(|t| t.well.clone()).collect();
                [n.code.clone(), labtrack_core::wells::short(&wells), n.label.clone()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("  ")
            }
        };
        let mut boxes: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for p in self.store.tracks().iter().flat_map(|t| &t.nodes).filter(|n| n.active()).filter_map(|n| n.place.as_ref()) {
            if !p.box_name.is_empty() {
                boxes.entry(p.unit.clone()).or_default().insert(p.box_name.clone());
            }
        }
        let place_now = selected.and_then(|(_, n)| n.place.clone());
        let growing: Vec<String> = selected
            .map(|(t, _)| t.nodes.iter().filter(|n| n.class == Class::Vessel && n.active()).map(|n| n.code.clone()).collect())
            .unwrap_or_default();
        let vessels_there = lib.vessels_for(&track_kind).first().map(|v| v.id.clone()).unwrap_or_default();
        // What can go into runs, of the studies going on.
        let mut run_inputs: Vec<RunInput> = vec![];
        for t in self.active() {
            for n in t.ahead().nodes.iter().map(|n| t.node(n.id).unwrap_or(n)).filter(|n| n.active()) {
                if lib.tracks.iter().any(|k| k.inputs.contains(&n.kind)) {
                    run_inputs.push(RunInput {
                        track: t.id,
                        node: n.id,
                        kind: n.kind.clone(),
                        planned: n.planned,
                        code: n.code.clone(),
                        study: t.name.clone(),
                        text: [labtrack_core::report::row(t.ahead(), n).conditions, n.detail.clone()]
                            .into_iter()
                            .filter(|s| !s.is_empty())
                            .collect::<Vec<_>>()
                            .join(" · "),
                    });
                }
            }
        }
        run_inputs.sort_by(|a, b| (&a.study, &a.code).cmp(&(&b.study, &b.code)));
        let only_planned = selected.is_some_and(|(_, n)| n.planned) && matches!(ask, Ask::Apply | Ask::Passage | Ask::Take(_));
        let what = match ask {
            Ask::Start => {
                let Some(kind) = lib.tracks.first().map(|k| k.id.clone()) else { return };
                Sheet::start(&lib, &kind, &[], window, cx)
            }
            Ask::Run(kind, nodes) => Sheet::start(&lib, &kind, &nodes, window, cx),
            Ask::RunDone => {
                let Some((t, n)) = self.selected() else { return };
                let fields = lib.sample_version(&n.kind, n.version).map(|s| s.fields.clone()).unwrap_or_default();
                let kinds = lib.template(&t.kind, t.template).map(|k| k.inputs.clone()).unwrap_or_default();
                let (kind, record) = (t.kind.clone(), n.fields.clone());
                let chosen = n.inputs.iter().map(|l| l.node).collect();
                What::Run {
                    kind,
                    inputs: kinds,
                    name: None,
                    form: RecordForm::filled(fields, &record, lib.clone(), window, cx),
                    find: text_input("", "Find a code, study, condition…", window, cx),
                    chosen,
                }
            }
            Ask::Retemplate(version) => What::Retemplate(version),
            Ask::CarryOut(plan) => {
                let Some(what) = self.carry_out(plan, window, cx) else { return };
                what
            }
            Ask::Passage => {
                let kind = selected
                    .filter(|(_, n)| n.class == Class::Vessel)
                    .map(|(_, n)| n.kind.clone())
                    .filter(|k| !counted || lib.vessel(k).is_none_or(|v| v.form == Form::Plate));
                let kind = kind.unwrap_or(if counted { "dish_6cm".into() } else { vessels_there.clone() });
                let kind = if lib.vessel(&kind).is_some() { kind } else { vessels_there };
                What::Passage { vessels: vec![VesselInputs::new(&kind, next_passage, window, cx)], used_up: !counted }
            }
            Ask::Apply => {
                let Some(c) = lib.applicable().first().map(|c| (*c).clone()) else { return };
                let fields = crate::form::with_defaults(c.fields(), &c.id, &self.store);
                What::Apply { form: RecordForm::new(fields, lib.clone(), window, cx), condition: c.id }
            }
            Ask::Take(first) => {
                let template = self.selected().and_then(|(t, _)| lib.template(&t.kind, t.template));
                let mut choices: Vec<Sample> = template.map(|k| k.samples_from(&from)).unwrap_or_default().into_iter().cloned().collect();
                if let Some((t, _)) = self.selected() {
                    choices.retain(|s| !s.coverslip || targets.iter().all(|x| t.spot(x).is_some_and(|s| s.coverslip)));
                }
                let Some(sample) = choices.iter().find(|s| Some(&s.id) == first.as_ref()).or(choices.first()).cloned() else { return };
                What::Take {
                    form: RecordForm::new(
                        crate::form::with_defaults(sample.fields.clone(), &sample.id, &self.store),
                        lib.clone(),
                        window,
                        cx,
                    ),
                    count: text_input("", "", window, cx),
                    copies: text_input("1", "", window, cx),
                    label: text_input("", "", window, cx),
                    place: PlaceInputs::new(None, window, cx),
                    pooled: false,
                    last: false,
                    sample,
                    choices,
                }
            }
            Ask::Withdraw(id) => What::Withdraw(id),
            Ask::Record => {
                let Some((_, n)) = self.selected() else { return };
                let fields = lib.sample_version(&n.kind, n.version).map(|s| s.data.clone()).unwrap_or_default();
                // Filled with what is already there: a reading is usually corrected, not started again.
                let record = n.data.clone();
                What::Record { form: RecordForm::filled(fields, &record, lib.clone(), window, cx) }
            }
            Ask::Count => What::Count(text_input("", "", window, cx)),
            Ask::Store => What::Store(PlaceInputs::new(place_now.as_ref(), window, cx)),
            Ask::Complete => What::Complete { discard: false, growing },
            Ask::Reopen => What::Reopen,
            Ask::Unit(id) => {
                let unit = id.and_then(|id| lib.unit(&id).cloned()).unwrap_or_default();
                What::Unit(UnitInputs::new(&unit, window, cx))
            }
            Ask::Discard => What::Discard,
            Ask::Note => What::Note,
            Ask::Void(id) => What::Void(id),
            Ask::Stain(slides) => {
                let kinds: Vec<&Sample> = slides.iter().filter_map(|(t, n)| lib.sample(&self.store.track(*t)?.node(*n)?.kind)).collect();
                let Some(condition) = kinds.first().and_then(|s| s.stain.clone()) else { return };
                if kinds.iter().any(|s| s.stain.as_ref() != Some(&condition) || s.regions != kinds[0].regions) {
                    return self.warn("Stain slides and coverslips on separate sheets", window, cx);
                }
                let fields = lib.condition(&condition).map(|c| c.fields()).unwrap_or_default();
                What::Stain {
                    table: StainTable::new(&lib, &condition, kinds[0].regions.clone(), window, cx),
                    form: RecordForm::new(fields, lib.clone(), window, cx),
                    slides,
                    condition,
                }
            }
        };
        let by = value(&self.initials, cx);
        // What is done to something planned can't be before it.
        let due = self.selected().filter(|_| only_planned).map(|(_, n)| n.created);
        let date = due.map_or(chrono::Local::now().date_naive(), |d| d.date);
        let time = due.and_then(|d| d.time()).unwrap_or_else(time_now);
        let width = match &what {
            What::Stain { .. } => 980.,
            What::Start { .. } | What::Passage { .. } | What::Run { .. } => 860.,
            What::CarryOut { table: Some(_), .. } => 980.,
            _ => 620.,
        };
        let sheet = Sheet {
            what,
            lib,
            about,
            track,
            track_kind,
            targets,
            there,
            counted,
            boxes,
            time: text_input(&time, "14:30", window, cx),
            date: date_input(Some(date), window, cx),
            by: text_input(&by, "Initials", window, cx),
            note: text_input("", "", window, cx),
            planned: only_planned,
            only_planned,
            inputs: run_inputs,
            error: None,
        };
        let sheet = cx.new(|_| sheet);
        let shell = cx.entity();
        window.open_dialog(cx, move |dialog, _, _| {
            let (sheet, shell) = (sheet.clone(), shell.clone());
            dialog
                .title(title)
                .w(px(width))
                .margin_top(px(40.))
                .overlay_closable(false)
                .child(sheet.clone())
                .footer(
                    DialogFooter::new()
                        .child(DialogClose::new().child(Button::new("cancel").outline().label("Cancel")))
                        .child(DialogAction::new().child(Button::new("ok").primary().label(ok))),
                )
                .on_ok(move |_, window, cx| {
                    let done = shell.update(cx, |shell, cx| sheet.update(cx, |sheet, cx| sheet.submit(shell, cx)));
                    match done {
                        Ok(said) => {
                            shell.update(cx, |shell, cx| {
                                shell.say(said, window, cx);
                                cx.notify();
                            });
                            true
                        }
                        Err(e) => {
                            sheet.update(cx, |sheet, cx| {
                                sheet.error = Some(e.to_string());
                                cx.notify();
                            });
                            false
                        }
                    }
                })
        });
    }
}

impl Shell {
    /// The dialog to do what was planned: its values, to change what was done otherwise.
    fn carry_out(&self, plan: Uuid, window: &mut Window, cx: &mut App) -> Option<What> {
        let lib = &self.lib;
        let t = self.store.track(self.track?)?;
        let p = t.plans.iter().find(|p| p.event == plan)?;
        let event = t.events.iter().find(|e| e.id == plan)?;
        let (mut counts, mut table, mut form, mut place) = (vec![], None, None, None);
        match &p.step {
            Action::Applied { condition, record, stain, targets, .. } => {
                if *stain {
                    let kind = targets.first().and_then(|x| lib.sample(&t.node_or_planned(x.node)?.kind));
                    table = StainTable::new(lib, condition, kind.map(|k| k.regions.clone()).unwrap_or_default(), window, cx);
                }
                match &mut table {
                    Some(table) => table.fill(record, window, cx),
                    None => form = Some(RecordForm::filled(lib.condition(condition)?.fields(), record, lib.clone(), window, cx)),
                }
            }
            Action::Derived { nodes, .. } => {
                for n in nodes {
                    let count = n.wells.first().and_then(|w| w.count).or(n.from.first().and_then(|s| s.taken)).or(n.count);
                    if let Some(c) = count {
                        let each = if !n.wells.is_empty() {
                            " in each well"
                        } else if n.from.len() > 1 {
                            " from each"
                        } else {
                            ""
                        };
                        counts.push((n.id, format!("{} {}{each}", n.code, n.kind_name), text_input(&c.to_string(), "", window, cx)));
                    }
                }
                let first = nodes.first()?;
                if let Some(s) = lib.sample_version(&first.kind, first.version).filter(|_| first.class == Class::Sample) {
                    if !s.fields.is_empty() {
                        form = Some(RecordForm::filled(s.fields.clone(), &first.fields, lib.clone(), window, cx));
                    }
                    place = s.stored.then(|| (PlaceInputs::new(None, window, cx), s.frozen));
                }
            }
            _ => {}
        }
        Some(What::CarryOut { plan, says: labtrack_core::report::says(t, event), counts, table, form, place })
    }
}

impl Sheet {
    /// A new graph: of a culture, or a run with samples of others.
    fn start(lib: &Rc<Library>, kind: &str, chosen: &[Uuid], window: &mut Window, cx: &mut App) -> What {
        let k = lib.track(kind).cloned().unwrap_or_default();
        if let Some(s) = k.starts.as_deref().and_then(|s| k.sample(s)) {
            return What::Run {
                form: RecordForm::new(s.fields.clone(), lib.clone(), window, cx),
                name: Some(text_input("", "e.g. ICP27 in both models", window, cx)),
                find: text_input("", "Find a code, study, condition…", window, cx),
                chosen: chosen.iter().copied().collect(),
                inputs: k.inputs.clone(),
                kind: k.id.clone(),
            };
        }
        let about = k
            .about
            .iter()
            .filter_map(|id| Some((id.clone(), RecordForm::new(lib.condition(id)?.fields(), lib.clone(), window, cx))))
            .collect();
        What::Start {
            kind: k.id.clone(),
            name: text_input("", "e.g. Cortical organoids, HSV-1 and acyclovir", window, cx),
            day: text_input("", "e.g. 55", window, cx),
            about,
            vessels: vec![VesselInputs::new(&k.vessel, None, window, cx)],
        }
    }

    /// Record it. Says what was done.
    fn submit(&mut self, shell: &mut Shell, cx: &mut Context<Self>) -> Result<String, Error> {
        if let What::Unit(unit) = &self.what {
            let unit = unit.read(cx)?;
            let said = format!("{} is in the library", unit.title());
            shell.save_unit(unit)?;
            return Ok(said);
        }
        let put = self.put(shell, cx)?;
        let at = match self.what {
            What::Void(_) => chrono::Local::now().fixed_offset(), // (a correction is made now)
            _ => {
                let Some(date) = date_value(&self.date, cx) else { return Err(Error::Rule("Date is missing".into())) };
                moment(date, &value(&self.time, cx))?
            }
        };
        let mode = if self.planned && self.can_be_planned() { Mode::Planned } else { Mode::Done };
        let entry = Entry { at, by: value(&self.by, cx), note: value(&self.note, cx), mode };
        let done = if mode == Mode::Planned { "Planned" } else { "Made" };
        let (track, targets, lib) = (self.track, self.targets.clone(), self.lib.clone());
        let store = &mut shell.store;
        let codes = |store: &labtrack_core::store::Store, ids: &[Uuid]| {
            ids.iter().filter_map(|i| Some(store.track(track)?.node_or_planned(*i)?.code.clone())).collect::<Vec<_>>().join(", ")
        };
        Ok(match &self.what {
            What::Start { kind, name, day, about, vessels } => {
                let form = Start {
                    kind: kind.clone(),
                    name: value(name, cx),
                    day: number(day, "Day", cx)?.map(i64::from),
                    about: about.iter().map(|(id, f)| (id.clone(), f.read(cx).record(cx))).collect(),
                    vessels: vessels.iter().map(|v| v.read(cx)).collect::<Result<_, _>>()?,
                };
                let name = form.name.clone();
                let id = make::start(store, &lib, entry, form)?;
                shell.track = Some(id);
                shell.node = shell.store.track(id).and_then(|t| t.nodes.first()).map(|n| n.id);
                shell.wells.clear();
                shell.screen = Screen::Tracking;
                format!("Tracking {name}")
            }
            What::Passage { vessels, used_up } => {
                let to = vessels.iter().map(|v| v.read(cx)).collect::<Result<_, _>>()?;
                let made = make::passage(store, &lib, track, entry, Passage { from: targets, to, used_up: *used_up })?;
                format!("{done} {}", codes(store, &made))
            }
            What::Apply { condition, form } => {
                let record = form.read(cx).record(cx);
                make::apply(store, &lib, track, entry, condition, record, targets)?;
                let how = if mode == Mode::Planned { "planned for" } else { "applied to" };
                format!("{} {how} {}", lib.condition(condition).map_or("", |c| &c.name), self.about)
            }
            What::Record { form } => {
                let record = form.read(cx).record(cx);
                let Some(node) = targets.first().map(|x| x.node) else {
                    return Err(Error::Rule("Choose the sample the readings are for".into()));
                };
                make::record(store, &lib, track, entry, node, record)?;
                format!("Readings recorded for {}", self.about)
            }
            What::Take { sample, form, count, copies, label, pooled, last, .. } => {
                let form = Take {
                    sample: sample.id.clone(),
                    from: targets,
                    count: number(count, "How many are taken", cx)?,
                    copies: number(copies, "How many", cx)?.unwrap_or(1),
                    pooled: *pooled,
                    last: *last,
                    label: value(label, cx),
                    fields: form.read(cx).record(cx),
                    place: put,
                };
                let made = make::take(store, &lib, track, entry, form)?;
                format!("{done} {}", codes(store, &made))
            }
            What::CarryOut { plan, counts, table, form, says, .. } => {
                let mut changes = Changes { place: put, ..Default::default() };
                for (node, name, count) in counts {
                    let Some(n) = number(count, name, cx)? else { return Err(Error::Rule(format!("{name}: say how many"))) };
                    changes.counts.insert(*node, n);
                }
                changes.record = table.as_ref().map(|t| t.record(cx)).or(form.as_ref().map(|f| f.read(cx).record(cx)));
                make::carry_out(store, &lib, track, entry, *plan, changes)?;
                format!("Done. {says}")
            }
            What::Run { kind, name, form, chosen, .. } => {
                let inputs: Vec<(Uuid, Uuid)> =
                    self.inputs.iter().filter(|i| chosen.contains(&i.node)).map(|i| (i.track, i.node)).collect();
                let fields = form.read(cx).record(cx);
                match name {
                    Some(name) => {
                        let id = make::run(store, &lib, entry, Run { kind: kind.clone(), name: value(name, cx), fields, inputs })?;
                        shell.track = Some(id);
                        shell.node = shell.store.track(id).and_then(|t| t.nodes.first()).map(|n| n.id);
                        shell.screen = Screen::Tracking;
                        shell.ticked.clear();
                        shell.show_kind(id);
                        format!("{done} {}", value(name, cx))
                    }
                    None => {
                        // (What was planned to go in and is gone since is said so, not left out silently.)
                        if let Some(gone) = chosen.iter().find(|c| !self.inputs.iter().any(|i| i.node == **c)) {
                            let code =
                                shell.selected().and_then(|(_, n)| n.inputs.iter().find(|l| l.node == *gone).map(|l| l.code.clone()));
                            let code = code.unwrap_or_default();
                            let gone = *gone;
                            if let What::Run { chosen, .. } = &mut self.what {
                                chosen.remove(&gone);
                            }
                            return Err(Error::Rule(format!(
                                "{code} is no longer there (used up, or its study is completed); it was unticked. Record the run again to go on without it."
                            )));
                        }
                        make::run_done(store, &lib, track, entry, fields, &inputs)?;
                        format!("{} is done", self.about)
                    }
                }
            }
            What::Retemplate(version) => {
                make::retemplate(store, &lib, track, entry, *version)?;
                format!("{} has version {version} of its template", self.about)
            }
            What::Withdraw(applied) => {
                // Those of the chosen wells that are under it.
                let under = |t: &Target| {
                    shell
                        .store
                        .track(track)
                        .and_then(|k| if mode == Mode::Planned { k.ahead().spot(t) } else { k.spot(t) })
                        .is_some_and(|s| s.exposures.iter().any(|x| x.event == *applied && x.until.is_none()))
                };
                let targets: Vec<Target> = targets.into_iter().filter(under).collect();
                if targets.is_empty() {
                    return Err(Error::Rule("None of what is chosen is under this condition".into()));
                }
                make::other(&mut shell.store, track, entry, Action::Withdrawn { applied: *applied, targets })?;
                format!("{} {}", if mode == Mode::Planned { "To be withdrawn:" } else { "Withdrawn:" }, self.about)
            }
            What::Count(count) => {
                let Some(count) = number(count, "Number of organoids", cx)? else {
                    return Err(Error::Rule("Say how many there are".into()));
                };
                let [target] = targets.as_slice() else { return Err(Error::Rule("Count one well at a time".into())) };
                make::count_again(store, track, entry, target, count)?;
                format!("{}: {count}", self.about)
            }
            What::Store(_) => {
                let Some(put) = put else { return Err(Error::Rule("Choose a storage unit".into())) };
                make::put(store, &lib, track, entry, shell.node.into_iter().collect(), &put)?;
                format!("{} is in {}", self.about, put.unit)
            }
            What::Complete { discard, .. } => {
                make::complete(store, track, entry, *discard)?;
                shell.after_status(track);
                format!("{} is completed", self.about)
            }
            What::Reopen => {
                make::other(store, track, entry, Action::Reopened)?;
                shell.after_status(track);
                format!("{} is active again", self.about)
            }
            What::Unit(_) => String::new(),
            What::Discard => {
                make::other(store, track, entry, Action::Discarded { targets })?;
                shell.wells.clear();
                format!("Discarded {}", self.about)
            }
            What::Note => {
                let targets = if targets.is_empty() { shell.node.map(Target::node).into_iter().collect() } else { targets };
                make::other(store, track, entry, Action::Noted { targets })?;
                "Note added".into()
            }
            What::Void(event) => {
                store.void(track, *event, &entry.by, &entry.note)?;
                if shell.selected().is_none() {
                    shell.node = shell.store.track(track).and_then(|t| t.nodes.first()).map(|n| n.id);
                }
                "The entry no longer counts; it stays in the history".into()
            }
            What::Stain { slides, table, form, condition } => {
                let record = table.as_ref().map(|t| t.record(cx)).unwrap_or_else(|| form.read(cx).record(cx));
                let mut tracks: Vec<Uuid> = slides.iter().map(|(t, _)| *t).collect();
                tracks.sort();
                tracks.dedup();
                for id in tracks {
                    let targets = slides.iter().filter(|(t, _)| *t == id).map(|(_, n)| Target::node(*n)).collect();
                    make::stain(store, &lib, id, entry.clone(), condition, record.clone(), targets)?;
                }
                shell.ticked.clear();
                if mode == Mode::Planned {
                    shell.stains = crate::shell::Stains::Planned;
                }
                format!("{} {}", if mode == Mode::Planned { "Staining planned for" } else { "Stained" }, self.about)
            }
        })
    }

    /// Where it is put, if this dialog asks and a unit was chosen; a unit typed in here joins the library.
    fn put(&mut self, shell: &mut Shell, cx: &App) -> Result<Option<Put>, Error> {
        let place = match &mut self.what {
            What::Store(place) => place,
            What::Take { place, sample, .. } if sample.stored && !self.planned => place,
            What::CarryOut { place: Some((place, _)), .. } => place,
            _ => return Ok(None),
        };
        if let Some(new) = &place.adding {
            let unit = new.read(cx)?;
            if shell.lib.unit(&unit.id).is_some() {
                return Err(Error::Rule(format!("There is a storage unit {} already: choose it from the list", unit.id)));
            }
            place.unit = Some(unit.id.clone());
            shell.save_unit(unit)?;
            self.lib = shell.lib.clone();
            place.adding = None;
        }
        let (box_name, position) = (value(&place.box_name, cx), value(&place.position, cx));
        match &place.unit {
            Some(unit) => Ok(Some(Put { unit: unit.clone(), box_name, position })),
            None if box_name.is_empty() && position.is_empty() => Ok(None),
            None => Err(Error::Rule("Choose the storage unit the box is in".into())),
        }
    }

    fn place(&self, place: &PlaceInputs, needed: bool, cx: &mut Context<Self>) -> Div {
        const NEW: &str = "\u{0}new"; // (no unit can have this ID)
        let mark = if needed { " *" } else { "" };
        let mut choices: Vec<(String, String)> = self.lib.storage.iter().map(|u| (u.id.clone(), u.title())).collect();
        choices.push((NEW.into(), "Add a storage unit…".into()));
        let now = match (&place.adding, &place.unit) {
            (Some(_), _) => "New storage unit".to_string(),
            (_, Some(id)) => self.lib.unit(id).map_or(id.clone(), |u| u.title()),
            _ => "Choose".into(),
        };
        let me = cx.entity();
        let unit = crate::form::menu("storage-unit", &now, choices, move |id, window, cx| {
            me.update(cx, |this, cx| {
                let new = (id == NEW).then(|| UnitInputs::new(&StorageUnit::default(), window, cx));
                if let What::Store(p) | What::Take { place: p, .. } | What::CarryOut { place: Some((p, _)), .. } = &mut this.what {
                    p.unit = new.is_none().then_some(id);
                    p.adding = new;
                }
                cx.notify();
            })
        });
        let boxes = place.unit.as_ref().and_then(|u| self.boxes.get(u)).into_iter().flatten().cloned().collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(labelled(format!("Storage unit{mark}"), unit, cx).flex_1())
                    .child(labelled(format!("Box{mark}"), pick("box", &place.box_name, boxes, false), cx).w(px(170.)))
                    .child(labelled("Position", Input::new(&place.position).id("position"), cx).w(px(100.))),
            )
            .children(place.adding.as_ref().map(|u| u.render(cx)))
    }

    fn vessels(&self, vessels: &[VesselInputs], counted: bool, passages: bool, track_kind: &str, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col().gap_3();
        let mut placed = 0;
        for (i, v) in vessels.iter().enumerate() {
            let def = self.lib.vessel(&v.kind).cloned().unwrap_or_default();
            let plate = def.form == Form::Plate;
            let n = value(&v.count, cx).parse::<u32>().unwrap_or(0);
            let wells = labtrack_core::wells::list(&value(&v.wells, cx), def.rows, def.cols).map(|w| w.len() as u32).unwrap_or(0);
            placed += if plate { n.saturating_mul(wells) } else { n };
            let choices: Vec<(String, String)> =
                self.lib.vessels_for(track_kind).into_iter().map(|x| (x.id.clone(), x.name.clone())).collect();
            let me = cx.entity();
            let kind = crate::form::menu(("vessel", i), &def.name, choices, move |id, _, cx| {
                me.update(cx, |this, cx| {
                    this.vessel_list(|list| list[i].kind = id);
                    cx.notify();
                })
            });
            let several = vessels.len() > 1;
            let row = div()
                .flex()
                .flex_wrap()
                .gap_3()
                .items_end()
                .child(div().w(px(64.)).flex_none().pb_1().text_sm().font_semibold().child(format!(
                    "{} {}",
                    if plate { "Plate" } else { "Vessel" },
                    i + 1
                )))
                .child(labelled("Kind", kind, cx).w(px(150.)))
                .child(labelled("Label", Input::new(&v.label).id(("label", i)), cx).w(px(170.)).flex_grow(1.))
                .when(counted, |d| {
                    d.child(
                        labelled(
                            if plate { "Organoids per well *" } else { "Number of organoids *" },
                            Input::new(&v.count).id(("count", i)),
                            cx,
                        )
                        .w(px(140.)),
                    )
                })
                .when(passages, |d| d.child(labelled("Passage number", Input::new(&v.passage).id(("passage", i)), cx).w(px(110.))))
                .when(plate, |d| {
                    d.child(labelled("Wells used", Input::new(&v.wells).id(("wells", i)), cx).w(px(130.)))
                        .child(labelled("Wells with a coverslip", Input::new(&v.coverslips).id(("coverslips", i)), cx).w(px(150.)))
                })
                .when(several, |d| {
                    d.child(Button::new(("remove-vessel", i)).ghost().small().label("Remove").on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.vessel_list(|list| drop(list.remove(i)));
                            cx.notify();
                        },
                    )))
                });
            list = list.child(row);
        }
        let last = vessels.last().map(|v| v.kind.clone()).unwrap_or_default();
        let passage = vessels.last().and_then(|v| value(&v.passage, cx).parse().ok());
        let left = match self.there.filter(|_| counted && matches!(self.what, What::Passage { .. })) {
            Some(there) if placed <= there => format!("{there} there, {placed} moved, {} remain", there - placed),
            Some(there) => format!("{there} there: {placed} can't be moved"),
            None => String::new(),
        };
        list.child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(Button::new("add-vessel").small().outline().label("Add another").on_click(cx.listener(
                    move |this, _, window, cx| {
                        let new = VesselInputs::new(&last, passage, window, cx);
                        this.vessel_list(|list| list.push(new));
                        cx.notify();
                    },
                )))
                .child(div().text_sm().child(left)),
        )
    }

    fn vessel_list(&mut self, change: impl FnOnce(&mut Vec<VesselInputs>)) {
        if let What::Start { vessels, .. } | What::Passage { vessels, .. } = &mut self.what {
            change(vessels);
        }
    }

    fn table(&mut self) -> Option<&mut StainTable> {
        match &mut self.what {
            What::Stain { table, .. } | What::CarryOut { table, .. } => table.as_mut(),
            _ => None,
        }
    }

    fn can_be_planned(&self) -> bool {
        match &self.what {
            What::Passage { .. } | What::Apply { .. } | What::Take { .. } | What::Stain { .. } | What::Withdraw(_) => true,
            What::Run { name, .. } => name.is_some(),
            _ => false,
        }
    }

    /// The samples that can go into a run, to tick.
    fn run_inputs(&self, kinds: &[String], chosen: &BTreeSet<Uuid>, find: &Entity<InputState>, cx: &mut Context<Self>) -> Div {
        let words = value(find, cx).to_lowercase();
        let fits = |i: &&RunInput| {
            let text = format!("{} {} {}", i.code, i.study, i.text).to_lowercase();
            kinds.contains(&i.kind) && (!i.planned || self.planned) && words.split_whitespace().all(|w| text.contains(w))
        };
        let shown: Vec<&RunInput> = self.inputs.iter().filter(fits).collect();
        let all: Vec<Uuid> = shown.iter().map(|i| i.node).collect();
        let every = !all.is_empty() && all.iter().all(|n| chosen.contains(n));
        let lines: Vec<Div> = shown
            .into_iter()
            .map(|i| {
                let node = i.node;
                let code = if i.planned { format!("{} (planned)", i.code) } else { i.code.clone() };
                div()
                    .flex()
                    .gap_3()
                    .px_2()
                    .py_1()
                    .text_sm()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div().w(px(150.)).flex_none().child(
                            Checkbox::new(SharedString::from(format!("input-{}", i.code)))
                                .label(code)
                                .checked(chosen.contains(&node))
                                .on_click(cx.listener(move |this, on: &bool, _, cx| {
                                    if let What::Run { chosen, .. } = &mut this.what {
                                        if *on {
                                            chosen.insert(node)
                                        } else {
                                            chosen.remove(&node)
                                        };
                                    }
                                    cx.notify();
                                })),
                        ),
                    )
                    .child(div().w(px(230.)).flex_none().truncate().child(i.study.clone()))
                    .child(div().flex_1().min_w_0().truncate().child(i.text.clone()))
            })
            .collect();
        let none = lines.is_empty();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(Checkbox::new("inputs-all").label("All").checked(every).on_click(cx.listener(move |this, on: &bool, _, cx| {
                        if let What::Run { chosen, .. } = &mut this.what {
                            for n in &all {
                                if *on {
                                    chosen.insert(*n)
                                } else {
                                    chosen.remove(n)
                                };
                            }
                        }
                        cx.notify();
                    })))
                    .child(div().w(px(280.)).child(Input::new(find).id("find-input").cleanable(true)))
                    .child(faint(cx).child(format!("{} chosen", chosen.len()))),
            )
            .child(
                div()
                    .id("inputs")
                    .max_h(px(230.))
                    .overflow_y_scroll()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().border)
                    .when(none, |d| d.child(faint(cx).p_3().child("Nothing here yet. Make cDNA from an RNA lysate first.")))
                    .children(lines),
            )
    }

    fn stain_table(&self, t: &StainTable, cx: &mut Context<Self>) -> Div {
        let border = cx.theme().border;
        let cell = |w: Option<f32>| {
            let d = div().p_1().border_b_1().border_r_1().border_color(border);
            w.map_or_else(|| div().p_1().border_b_1().border_r_1().border_color(border).flex_1().min_w_0(), |w| d.w(px(w)).flex_none())
        };
        let single = t.regions.len() == 1;
        let mut table = div().flex().flex_col().border_t_1().border_l_1().border_color(border);
        if !single {
            let heads = t.regions.iter().enumerate().map(|(i, r)| {
                let tick = Checkbox::new(SharedString::from(format!("region-{i}"))).label(region_letter(r)).checked(t.on[i]).on_click(
                    cx.listener(move |this, on: &bool, _, cx| {
                        if let Some(t) = this.table() {
                            t.on[i] = *on;
                        }
                        cx.notify();
                    }),
                );
                cell(None).flex().justify_center().font_semibold().child(tick)
            });
            let heads: Vec<Div> = heads.collect();
            table = table.child(div().flex().child(cell(Some(112.))).children(heads));
        }
        for (n, row) in t.stains.iter().enumerate() {
            for (f, field) in t.stain.fields().iter().enumerate() {
                let label = format!("{}{}", field.label(), if field.required { " *" } else { "" });
                let mut line = div()
                    .flex()
                    .when(f == 0 && n > 0, |d| d.border_t_2().border_color(border))
                    .child(cell(Some(112.)).text_sm().bg(cx.theme().muted).child(label));
                for (r, region) in row.iter().enumerate() {
                    let id = SharedString::from(format!("stain-{n}-{r}-{}", field.key));
                    let options = field.options.iter().map(|o| o.value.clone()).collect();
                    line = line.child(match t.on[r] {
                        true => cell(None).child(pick(id, &region[f], options, field.closed())),
                        false => cell(None).bg(cx.theme().muted),
                    });
                }
                table = table.child(line);
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(labelled("Panel name (optional)", Input::new(&t.name).id("panel-name"), cx).w(px(300.)))
            .child(table)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("add-stain")
                            .small()
                            .outline()
                            .label(if single { "Add another stain" } else { "Add another stain to each" })
                            .on_click(cx.listener(|this, _, window, cx| {
                                if let Some(t) = this.table() {
                                    t.add(window, cx);
                                }
                                cx.notify();
                            })),
                    )
                    .when(!single, |d| {
                        d.child(Button::new("copy-first").small().outline().label("Copy the first column to the others").on_click(
                            cx.listener(|this, _, window, cx| {
                                if let Some(t) = this.table() {
                                    t.copy_first(window, cx);
                                }
                            }),
                        ))
                    }),
            )
            .when(!single, |d| d.child(faint(cx).child("Untick a part of the slide that has no section.")))
    }
}

/// L, M, R, as LabelForge prints them.
pub fn region_letter(region: &str) -> String {
    region.chars().next().map(String::from).unwrap_or_default()
}

impl Render for Sheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let body = match &self.what {
            What::Start { kind, name, day, about, vessels } => {
                let k = self.lib.track(kind).cloned().unwrap_or_default();
                let kinds = self.lib.tracks.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
                let choose = crate::form::menu("track-kind", &k.name, kinds, move |id, window, cx| {
                    me.update(cx, |this, cx| {
                        this.what = Sheet::start(&this.lib, &id, &[], window, cx);
                        this.error = None;
                        cx.notify();
                    })
                });
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_3()
                            .child(labelled("What is tracked", choose, cx).w(px(160.)))
                            .child(labelled("Name *", Input::new(name).id("track-name"), cx).w(px(340.)).flex_grow(1.))
                            .when(k.age, |d| d.child(labelled("Day (age on the date) *", Input::new(day).id("day"), cx).w(px(150.)))),
                    )
                    .child(div().flex().gap_3().children(about.iter().map(|(_, f)| div().flex_1().child(f.clone()))))
                    .child(div().font_semibold().child("Source"))
                    .child(self.vessels(vessels, k.counted, k.passages, &k.id, cx))
            }
            What::Passage { vessels, used_up } => {
                let passages = self.lib.track(&self.track_kind).is_some_and(|k| k.passages);
                div().flex().flex_col().gap_4().child(self.vessels(vessels, self.counted, passages, &self.track_kind, cx)).child(
                    Checkbox::new("used-up")
                        .label(if self.counted { "Nothing is kept in the source: discard what remains" } else { "The source is used up" })
                        .checked(*used_up)
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            if let What::Passage { used_up, .. } = &mut this.what {
                                *used_up = *on;
                            }
                            cx.notify();
                        })),
                )
            }
            What::Apply { condition, form } => {
                let choices = self.lib.applicable();
                let buttons = choices.into_iter().map(|c| {
                    let (id, on) = (c.id.clone(), c.id == *condition);
                    let button = Button::new(SharedString::from(format!("condition-{id}"))).small().label(c.name.clone());
                    let button = if on { button.primary() } else { button.outline() };
                    button.on_click(cx.listener(move |this, _, window, cx| {
                        let Some(c) = this.lib.condition(&id).cloned() else { return };
                        this.what = What::Apply { form: RecordForm::new(c.fields(), this.lib.clone(), window, cx), condition: c.id };
                        this.error = None;
                        cx.notify();
                    }))
                });
                let buttons: Vec<Button> = buttons.collect();
                let c = self.lib.condition(condition);
                let ends = c.is_some_and(|c| c.replaces);
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(div().flex().flex_wrap().gap_2().children(buttons))
                    .child(form.clone())
                    .when(ends, |d| d.child(faint(cx).child("Ends the one before it, at the time below.")))
            }
            What::Take { sample, choices, form, count, copies, label, place, pooled, last } => {
                let buttons: Vec<Button> = choices
                    .iter()
                    .map(|s| {
                        let (id, on) = (s.id.clone(), s.id == sample.id);
                        let button = Button::new(SharedString::from(format!("sample-{id}"))).small().label(s.name.clone());
                        let button = if on { button.primary() } else { button.outline() };
                        button.on_click(cx.listener(move |this, _, window, cx| {
                            let What::Take { choices, .. } = &this.what else { return };
                            let Some(s) = choices.iter().find(|s| s.id == id).cloned() else { return };
                            let fields = RecordForm::new(s.fields.clone(), this.lib.clone(), window, cx);
                            if let What::Take { sample, form, .. } = &mut this.what {
                                (*sample, *form) = (s, fields);
                            }
                            this.error = None;
                            cx.notify();
                        }))
                    })
                    .collect();
                let by_number = self.counted && sample.takes == Takes::Count;
                let several = self.targets.len() > 1;
                let each = if several { " from each" } else { "" };
                let left = match (self.there, value(count, cx).parse::<u32>()) {
                    (Some(there), Ok(n)) if by_number && n <= there => format!("{} remain", there - n),
                    (Some(there), _) if by_number => format!("{there} there"),
                    _ => String::new(),
                };
                let ends = match (sample.takes, self.counted) {
                    (Takes::None, _) => "The source goes on as it is.",
                    (Takes::Count, true) => "",
                    _ => "The source is used up.",
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(div().flex().flex_wrap().gap_2().children(buttons))
                    .child(faint(cx).child(format!("{} {ends}", sample.description)))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_3()
                            .items_end()
                            .when(by_number, |d| {
                                d.child(labelled(format!("Number taken{each} *"), Input::new(count).id("taken"), cx).w(px(150.)))
                                    .child(div().pb_1().text_sm().child(left))
                            })
                            .when(sample.copies, |d| {
                                d.child(labelled(format!("How many{each}"), Input::new(copies).id("copies"), cx).w(px(130.)))
                            })
                            .child(labelled("Label (optional)", Input::new(label).id("sample-label"), cx).w(px(180.)).flex_grow(1.)),
                    )
                    .when(sample.stored && !self.planned, |d| d.child(self.place(place, sample.frozen, cx)))
                    .when(sample.takes == Takes::None && !sample.from.iter().any(|f| f == "vessel"), |d| {
                        d.child(Checkbox::new("last").label("Nothing is left of the source: it is used up").checked(*last).on_click(cx.listener(
                            |this, on: &bool, _, cx| {
                                if let What::Take { last, .. } = &mut this.what {
                                    *last = *on;
                                }
                                cx.notify();
                            },
                        )))
                    })
                    .when(several && sample.pool, |d| {
                        d.child(Checkbox::new("pooled").label("Pool all the wells into one").checked(*pooled).on_click(cx.listener(
                            |this, on: &bool, _, cx| {
                                if let What::Take { pooled, .. } = &mut this.what {
                                    *pooled = *on;
                                }
                                cx.notify();
                            },
                        )))
                    })
                    .child(form.clone())
            }
            What::CarryOut { says, counts, table, form, place, .. } => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(faint(cx).child(says.clone()))
                .when(!counts.is_empty(), |d| {
                    d.child(div().flex().flex_wrap().gap_3().children(
                        counts.iter().enumerate().map(|(i, (_, name, count))| {
                            labelled(format!("{name} *"), Input::new(count).id(("carried", i)), cx).w(px(230.))
                        }),
                    ))
                })
                .children(place.as_ref().map(|(p, needed)| self.place(p, *needed, cx)))
                .children(table.as_ref().map(|t| self.stain_table(t, cx)))
                .children(form.clone())
                .child(faint(cx).child("Change what was done otherwise. The plan stays readable in the history.")),
            What::Run { kind, inputs, name, form, find, chosen } => {
                let k = self.lib.track(kind).cloned().unwrap_or_default();
                let kinds = self.lib.tracks.iter().map(|t| (t.id.clone(), t.name.clone())).collect();
                let choose = crate::form::menu("track-kind", &k.name, kinds, move |id, window, cx| {
                    me.update(cx, |this, cx| {
                        this.what = Sheet::start(&this.lib, &id, &[], window, cx);
                        this.error = None;
                        cx.notify();
                    })
                });
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .when_some(name.clone(), |d, name| {
                        d.child(
                            div()
                                .flex()
                                .gap_3()
                                .child(labelled("What is tracked", choose, cx).w(px(160.)))
                                .child(labelled("Name *", Input::new(&name).id("track-name"), cx).flex_1()),
                        )
                    })
                    .child(form.clone())
                    .child(div().font_semibold().child("What goes in"))
                    .child(self.run_inputs(inputs, chosen, find, cx))
            }
            What::Retemplate(version) => {
                let new = self.lib.template(&self.track_kind, *version).map(|k| k.samples().map(|s| s.name.clone()).collect::<Vec<_>>());
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(format!("The graph gets version {version} of its template. What is recorded stays as it is."))
                    .child(faint(cx).child(format!("Then it can have: {}.", new.unwrap_or_default().join(", "))))
            }
            What::Withdraw(_) => div().child("It ends at the time below; how long it was applied is kept."),
            What::Record { form } => div().flex().flex_col().gap_4().child(form.clone()),
            What::Count(count) => div().child(labelled("Number of organoids there now *", Input::new(count).id("counted"), cx).w(px(220.))),
            What::Store(place) => self.place(place, true, cx),
            What::Complete { growing, discard } => div()
                .flex()
                .flex_col()
                .gap_3()
                .child("It moves to the completed studies. Its samples stay in the inventory and can still be moved or discarded; anything else needs it reopened.")
                .when(!growing.is_empty(), |d| {
                    d.child(
                        Checkbox::new("discard-growing").label(format!("Discard what is still in culture: {}", growing.join(", "))).checked(*discard).on_click(
                            cx.listener(|this, on: &bool, _, cx| {
                                if let What::Complete { discard, .. } = &mut this.what {
                                    *discard = *on;
                                }
                                cx.notify();
                            }),
                        ),
                    )
                }),
            What::Reopen => div().child("It goes back to the active studies."),
            What::Unit(unit) => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(unit.render(cx))
                .child(labelled("Note", Input::new(&unit.note).id("unit-note"), cx))
                .child(faint(cx).child("What was stored before a change keeps the name and temperature the unit had then.")),
            What::Discard => div().child("It is marked as gone and stays in the history."),
            What::Note => div(),
            What::Void(_) => {
                div().child("The entry stays readable in the history, but no longer counts. Then record it again as it should be.")
            }
            What::Stain { table, form, .. } => match table {
                Some(t) => self.stain_table(t, cx),
                None => div().child(form.clone()),
            },
        };
        let correcting = matches!(self.what, What::Void(_));
        let unit = matches!(self.what, What::Unit(_));
        let plannable = self.can_be_planned();
        let planned = self.planned && plannable;
        let choose = |id: &'static str, name: &str, on: bool| {
            Button::new(id).small().label(name.to_string()).selected(planned == on).disabled(self.only_planned).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.planned = on;
                    cx.notify();
                },
            ))
        };
        let when = div().flex().gap_1().child(choose("is-done", "Done", false)).child(choose("is-planned", "Planned", true));
        let note = match &self.what {
            What::Note => "Note *",
            What::Void(_) => "Why *",
            _ => "Note",
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .pb_2()
            .when(!self.about.is_empty(), |d| {
                d.child(div().px_3().py_2().rounded_md().bg(cx.theme().muted).text_sm().child(self.about.clone()))
            })
            .child(body)
            .when(!unit, |d| {
                d.child(
                    div()
                        .flex()
                        .gap_3()
                        .pt_3()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .when(plannable, |d| d.child(labelled("It is", when, cx)))
                        .when(!correcting, |d| {
                            d.child(
                                labelled(if planned { "Planned for *" } else { "Date *" }, DatePicker::new(&self.date).w_full(), cx)
                                    .w(px(150.)),
                            )
                            .child(labelled("Time *", Input::new(&self.time).id("time"), cx).w(px(80.)))
                        })
                        .child(labelled("Initials *", Input::new(&self.by).id("by"), cx).w(px(90.)))
                        .child(labelled(note, Input::new(&self.note).id("note"), cx).flex_1()),
                )
            })
            .when(planned, |d| {
                d.child(
                    faint(cx).child(
                        "A plan changes no counts and uses nothing up. Its codes are given now, and stay when you record it as done.",
                    ),
                )
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(div().id("error").test_support().px_3().py_2().rounded_md().bg(rgb(0xFDECEA)).text_color(rgb(0x9B1C1C)).child(e))
            })
    }
}
