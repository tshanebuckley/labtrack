//! The dialogs: one form per thing that can be done, each with its date, initials and note. What is
//! typed goes to `labtrack_core::make`, which checks it; a refusal is shown in the dialog.

use crate::form::{RecordForm, date_input, date_value, example, pick, text_input, value};
use crate::look::{faint, labelled};
use crate::shell::{Screen, Shell};
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Sizable, WindowExt,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    date_picker::{DatePicker, DatePickerState},
    dialog::{DialogAction, DialogClose, DialogFooter},
    input::{Input, InputState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::condition::{Condition, FieldKind};
use labtrack_core::event::{Action, Class, Target};
use labtrack_core::library::{Form, Library, Sample, Takes};
use labtrack_core::make::{self, Entry, NewVessel, Passage, Start, Take};
use labtrack_core::{Error, Record};
use serde_json::{Value, json};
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
    name: Entity<InputState>,
    stain: Condition,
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
    Take {
        sample: Sample,
        choices: Vec<Sample>,
        form: Entity<RecordForm>,
        count: Entity<InputState>,
        copies: Entity<InputState>,
        label: Entity<InputState>,
        location: Entity<InputState>,
        pooled: bool,
    },
    Withdraw(Uuid),
    Count(Entity<InputState>),
    Store(Entity<InputState>),
    Discard,
    Note,
    Void(Uuid),
    Stain {
        slides: Vec<(Uuid, Uuid)>,
        table: Option<StainTable>,
        form: Entity<RecordForm>,
        condition: String,
    },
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
    places: Vec<String>,
    date: Entity<DatePickerState>,
    by: Entity<InputState>,
    note: Entity<InputState>,
    pub error: Option<String>,
}

fn number(state: &Entity<InputState>, name: &str, cx: &App) -> Result<Option<u32>, Error> {
    let v = value(state, cx);
    match v.is_empty() {
        true => Ok(None),
        false => v.parse().map(Some).map_err(|_| Error::Rule(format!("{name}: {v:?} is not a whole number"))),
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
            regions,
            name: text_input("", "e.g. Neural markers", window, cx),
            stain,
            stains: vec![],
        };
        table.add(window, cx);
        Some(table)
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
        for (r, region) in self.regions.iter().enumerate() {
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
        for row in &self.stains {
            for region in &row[1..] {
                for (from, to) in row[0].iter().zip(region) {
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
            Ask::Store => ("Where it is stored", "Record"),
            Ask::Discard => ("Discard", "Discard"),
            Ask::Note => ("Add a note", "Add the note"),
            Ask::Void(_) => ("Correct a mistake", "Take the entry back"),
            Ask::Stain(_) => ("Staining sheet", "Record the staining"),
        };
        let track = selected.map(|(t, _)| t.id).unwrap_or_default();
        let track_kind = selected.map(|(t, _)| t.kind.clone()).unwrap_or_default();
        let counted = selected.is_some_and(|(t, _)| targets.iter().any(|x| t.spot(x).is_some_and(|s| s.count.is_some())));
        // (Taken from each well alike: the well with the fewest sets the limit.)
        let there = selected.and_then(|(t, _)| targets.iter().filter_map(|x| t.spot(x)?.count).min());
        let next_passage = selected.and_then(|(_, n)| n.passage).map(|p| p + 1);
        let from = selected.map(|(_, n)| if n.class == Class::Vessel { "vessel".to_string() } else { n.kind.clone() }).unwrap_or_default();
        let about = match (&ask, selected) {
            (Ask::Start, _) | (_, None) => String::new(),
            (Ask::Stain(slides), _) => {
                slides.iter().filter_map(|(t, n)| Some(self.store.track(*t)?.node(*n)?.code.clone())).collect::<Vec<_>>().join(", ")
            }
            (Ask::Void(id), Some((t, _))) => t
                .events
                .iter()
                .find(|e| e.id == *id)
                .map(|e| format!("{}  {}", e.date, labtrack_core::report::says(t, e)))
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
        let mut places: Vec<String> =
            self.store.tracks().iter().flat_map(|t| &t.nodes).map(|n| n.location.clone()).filter(|l| !l.is_empty()).collect();
        places.sort();
        places.dedup();
        let vessels_there = lib.vessels_for(&track_kind).first().map(|v| v.id.clone()).unwrap_or_default();
        let what = match ask {
            Ask::Start => {
                let Some(kind) = lib.tracks.first().map(|k| k.id.clone()) else { return };
                Sheet::start(&lib, &kind, window, cx)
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
                What::Apply { form: RecordForm::new(c.fields(), lib.clone(), window, cx), condition: c.id }
            }
            Ask::Take(first) => {
                let mut choices: Vec<Sample> = lib.samples_from(&from, &track_kind).into_iter().cloned().collect();
                if let Some((t, _)) = self.selected() {
                    choices.retain(|s| !s.coverslip || targets.iter().all(|x| t.spot(x).is_some_and(|s| s.coverslip)));
                }
                let Some(sample) = choices.iter().find(|s| Some(&s.id) == first.as_ref()).or(choices.first()).cloned() else { return };
                What::Take {
                    form: RecordForm::new(sample.fields.clone(), lib.clone(), window, cx),
                    count: text_input("", "", window, cx),
                    copies: text_input("1", "", window, cx),
                    label: text_input("", "", window, cx),
                    location: text_input("", "e.g. -80 °C, box 4", window, cx),
                    pooled: false,
                    sample,
                    choices,
                }
            }
            Ask::Withdraw(id) => What::Withdraw(id),
            Ask::Count => What::Count(text_input("", "", window, cx)),
            Ask::Store => What::Store(text_input("", "e.g. -80 °C, box 4", window, cx)),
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
        let width = match &what {
            What::Stain { .. } => 980.,
            What::Start { .. } | What::Passage { .. } => 860.,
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
            places,
            date: date_input(Some(chrono::Local::now().date_naive()), window, cx),
            by: text_input(&by, "Initials", window, cx),
            note: text_input("", "", window, cx),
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

impl Sheet {
    fn start(lib: &Rc<Library>, kind: &str, window: &mut Window, cx: &mut App) -> What {
        let k = lib.track(kind).cloned().unwrap_or_default();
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
        let Some(date) = date_value(&self.date, cx) else { return Err(Error::Rule("Date is missing".into())) };
        let entry = Entry { date, by: value(&self.by, cx), note: value(&self.note, cx) };
        let (track, targets, lib) = (self.track, self.targets.clone(), self.lib.clone());
        let store = &mut shell.store;
        let codes = |store: &labtrack_core::store::Store, ids: &[Uuid]| {
            ids.iter().filter_map(|i| Some(store.track(track)?.node(*i)?.code.clone())).collect::<Vec<_>>().join(", ")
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
                format!("Made {}", codes(store, &made))
            }
            What::Apply { condition, form } => {
                let record = form.read(cx).record(cx);
                make::apply(store, &lib, track, entry, condition, record, targets)?;
                format!("{} applied to {}", lib.condition(condition).map_or("", |c| &c.name), self.about)
            }
            What::Take { sample, form, count, copies, label, location, pooled, .. } => {
                let form = Take {
                    sample: sample.id.clone(),
                    from: targets,
                    count: number(count, "How many are taken", cx)?,
                    copies: number(copies, "How many", cx)?.unwrap_or(1),
                    pooled: *pooled,
                    label: value(label, cx),
                    fields: form.read(cx).record(cx),
                    location: value(location, cx),
                };
                let made = make::take(store, &lib, track, entry, form)?;
                format!("Made {}", codes(store, &made))
            }
            What::Withdraw(applied) => {
                // Those of the chosen wells that are under it.
                let under = |t: &Target| {
                    shell
                        .store
                        .track(track)
                        .and_then(|k| k.spot(t))
                        .is_some_and(|s| s.exposures.iter().any(|x| x.event == *applied && x.until.is_none()))
                };
                let targets: Vec<Target> = targets.into_iter().filter(under).collect();
                if targets.is_empty() {
                    return Err(Error::Rule("None of what is chosen is under this condition".into()));
                }
                make::other(&mut shell.store, track, entry, Action::Withdrawn { applied: *applied, targets })?;
                format!("Withdrawn: {}", self.about)
            }
            What::Count(count) => {
                let Some(count) = number(count, "Number of organoids", cx)? else {
                    return Err(Error::Rule("Say how many there are".into()));
                };
                let [target] = targets.as_slice() else { return Err(Error::Rule("Count one well at a time".into())) };
                make::other(store, track, entry, Action::Counted { target: target.clone(), count })?;
                format!("{}: {count}", self.about)
            }
            What::Store(location) => {
                let mut nodes: Vec<Uuid> = shell.node.into_iter().collect();
                nodes.dedup();
                make::other(store, track, entry, Action::Stored { nodes, location: value(location, cx) })?;
                format!("{} is in {}", self.about, value(location, cx))
            }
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
                format!("Stained {}", self.about)
            }
        })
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

    fn stain_table(&self, t: &StainTable, cx: &mut Context<Self>) -> Div {
        let border = cx.theme().border;
        let cell = |w: Option<f32>| {
            let d = div().p_1().border_b_1().border_r_1().border_color(border);
            w.map_or_else(|| div().p_1().border_b_1().border_r_1().border_color(border).flex_1().min_w_0(), |w| d.w(px(w)).flex_none())
        };
        let single = t.regions.len() == 1;
        let mut table = div().flex().flex_col().border_t_1().border_l_1().border_color(border);
        if !single {
            let heads = t.regions.iter().map(|r| cell(None).text_center().font_semibold().child(region_letter(r)));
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
                    line = line.child(cell(None).child(pick(id, &region[f], options, field.closed())));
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
                    .child(Button::new("add-stain").small().outline().label("Add another stain to each").on_click(cx.listener(
                        |this, _, window, cx| {
                            if let What::Stain { table: Some(t), .. } = &mut this.what {
                                t.add(window, cx);
                            }
                            cx.notify();
                        },
                    )))
                    .when(!single, |d| {
                        d.child(Button::new("copy-first").small().outline().label("Copy the first column to the others").on_click(
                            cx.listener(|this, _, window, cx| {
                                if let What::Stain { table: Some(t), .. } = &this.what {
                                    t.copy_first(window, cx);
                                }
                            }),
                        ))
                    }),
            )
            .when(!single, |d| d.child(faint(cx).child("Leave a column empty if that part of the slide has no section.")))
    }
}

/// "Middle" is C (center) on the staining worksheet; LabelForge's name for it is kept in the data.
pub fn region_letter(region: &str) -> String {
    match region {
        "Middle" => "C".into(),
        r => r.chars().next().map(String::from).unwrap_or_default(),
    }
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
                        this.what = Sheet::start(&this.lib, &id, window, cx);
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
                    .when(ends, |d| d.child(faint(cx).child("Ends the one before it on this date.")))
            }
            What::Take { sample, choices, form, count, copies, label, location, pooled } => {
                let buttons: Vec<Button> = choices
                    .iter()
                    .map(|s| {
                        let (id, on) = (s.id.clone(), s.id == sample.id);
                        let button = Button::new(SharedString::from(format!("sample-{id}"))).small().label(s.name.clone());
                        let button = if on { button.primary() } else { button.outline() };
                        button.on_click(cx.listener(move |this, _, window, cx| {
                            let Some(s) = this.lib.sample(&id).cloned() else { return };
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
                            .child(labelled("Label (optional)", Input::new(label).id("sample-label"), cx).w(px(180.)).flex_grow(1.))
                            .when(sample.stored, |d| {
                                d.child(
                                    labelled("Stored in", pick("location", location, self.places.clone(), false), cx)
                                        .w(px(220.))
                                        .flex_grow(1.),
                                )
                            }),
                    )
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
            What::Withdraw(_) => div().child("It ends on the date below; the days it was applied are kept."),
            What::Count(count) => div().child(labelled("Number of organoids there now *", Input::new(count).id("counted"), cx).w(px(220.))),
            What::Store(location) => div().child(labelled("Stored in *", pick("location", location, self.places.clone(), false), cx)),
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
            .child(
                div()
                    .flex()
                    .gap_3()
                    .pt_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .when(!correcting, |d| d.child(labelled("Date *", DatePicker::new(&self.date).w_full(), cx).w(px(160.))))
                    .child(labelled("Initials *", Input::new(&self.by).id("by"), cx).w(px(90.)))
                    .child(labelled(note, Input::new(&self.note).id("note"), cx).flex_1()),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(div().id("error").test_support().px_3().py_2().rounded_md().bg(rgb(0xFDECEA)).text_color(rgb(0x9B1C1C)).child(e))
            })
    }
}
