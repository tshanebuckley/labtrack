//! The Analyses screen: a run's readings as they came off the instrument, what a person says each cell is, and
//! what the analysis made of it.
//!
//! The whole file is shown, every row and column of it, because a plate read is checked by eye before it is
//! trusted. Marking is done on the cells themselves: pick the cells of one cDNA's technical replicates, say
//! which cDNA and which gene, and they are numbered 1, 2, 3 in the order they were picked.

use crate::chart;
use crate::form::{pick, text_input, value};
use crate::look::{self, faint};
use crate::shell::Shell;
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Disableable, Selectable, Sizable,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputState},
    scroll::ScrollableElement,
    slider::{Slider, SliderEvent, SliderState, SliderValue},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::analysis;
use labtrack_core::event::Class;
use labtrack_core::make::Entry;
use labtrack_core::plugin::{Chart, Field, FieldKind, Mark, Outcome, Plugin, Plugins, Role};
use labtrack_core::sheet::Sheet;
use labtrack_core::state::{Node, Track};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use uuid::Uuid;

/// A condition put out of the way rather than into a panel of its own.
const HIDDEN: usize = usize::MAX;

/// What is being worked on: the file, the marks, the settings, and what came of them.
pub struct Work {
    pub plugins: Rc<Plugins>,
    /// The study and the run.
    pub run: Option<(Uuid, Uuid)>,
    pub plugin: Option<String>,
    /// The file as it came: a workbook can hold several sheets, and only one of them is the readings.
    pub sheets: Vec<Sheet>,
    pub which: usize,
    pub marks: Vec<Mark>,
    pub settings: BTreeMap<String, String>,
    /// The cells picked, and the one picked first (a second click with Shift picks up to it).
    pub picked: BTreeSet<(usize, usize)>,
    pub first: Option<(usize, usize)>,
    pub role: Option<String>,
    /// What has been typed for the chosen role's fields, and for the settings.
    pub fields: Vec<(String, Entity<InputState>)>,
    pub choices: Vec<(String, Entity<InputState>)>,
    pub path: Entity<InputState>,
    pub outcome: Option<Outcome>,
    pub problem: Option<String>,
    pub recorded: bool,
    /// Which panel each condition is drawn in, `HIDDEN` for one taken out.
    pub panels: BTreeMap<String, usize>,
    pub settings_open: bool,
    /// A chart the analysis draws in powers of ten, drawn straight instead.
    pub linear: bool,
    /// Draw every graph into one lettered figure, under one caption, rather than one file each.
    pub together: bool,
    /// How wide a figure is made, in millimetres; none to suit what is in it.
    pub width_mm: Option<f64>,
    /// Where the last figure was saved.
    pub saved: Option<String>,
    /// What a condition is called on the figure, by its own words. The words themselves are never changed.
    pub labels: BTreeMap<String, String>,
    pub label_boxes: BTreeMap<String, Entity<InputState>>,
    /// The cell being typed into, on a plate counted by eye.
    pub editing: Option<(usize, usize)>,
    pub cell_box: Entity<InputState>,
    /// Enter was pressed in a well: move on at the next draw, where there is a window to focus with.
    pub move_next: Option<bool>,
    /// Which of the analyses labtrack carries are ticked to be put in, before any has been.
    pub wanted: BTreeSet<String>,
    /// What worked the shown answer out, and whether a newer analysis is installed than that.
    pub ran_with: Option<(String, bool)>,
    /// The concentration asked for under a standard curve, and the two ways of asking for it.
    pub want: Option<f64>,
    pub slider: Option<Entity<SliderState>>,
    pub want_box: Entity<InputState>,
}

impl Work {
    pub fn new(folder: &std::path::Path, window: &mut Window, cx: &mut App) -> Self {
        Self {
            plugins: Rc::new(Plugins::load(&folder.join("library"))),
            run: None,
            plugin: None,
            sheets: vec![],
            which: 0,
            marks: vec![],
            settings: BTreeMap::new(),
            picked: BTreeSet::new(),
            first: None,
            role: None,
            fields: vec![],
            choices: vec![],
            path: text_input("", "A file from the instrument: .xlsx, .csv, .txt", window, cx),
            outcome: None,
            problem: None,
            recorded: false,
            panels: BTreeMap::new(),
            settings_open: false,
            linear: false,
            together: false,
            width_mm: None,
            saved: None,
            labels: BTreeMap::new(),
            label_boxes: BTreeMap::new(),
            editing: None,
            cell_box: text_input("", "", window, cx),
            move_next: None,
            wanted: BTreeSet::new(),
            ran_with: None,
            want: None,
            slider: None,
            want_box: text_input("", "e.g. 500", window, cx),
        }
    }

    /// The sheet being marked up.
    pub fn sheet(&self) -> Option<&Sheet> {
        self.sheets.get(self.which)
    }

    /// The mark on a cell, if it has one.
    fn mark_at(&self, row: usize, col: usize) -> Option<&Mark> {
        self.marks.iter().find(|m| m.row == row && m.col == col)
    }

    fn plugin<'a>(&self, plugins: &'a Plugins) -> Option<&'a Plugin> {
        plugins.get(self.plugin.as_deref()?)
    }
}

impl Shell {
    /// The runs that an analysis can be made of, newest first.
    fn runs(&self) -> Vec<(&Track, &Node)> {
        let mut out: Vec<(&Track, &Node)> = self
            .store
            .tracks()
            .iter()
            .filter(|t| self.studies.has(t.completed.is_some()))
            .flat_map(|t| t.nodes.iter().map(move |n| (t, n)))
            // A run whose analysis is no longer installed is still listed, because what it worked out is
            // recorded and has to stay readable.
            .filter(|(t, n)| {
                n.class == Class::Sample && (!self.work.plugins.for_kind(&n.kind).is_empty() || !analysis::of_node(t, n.id).is_empty())
            })
            .collect();
        out.sort_by(|a, b| b.1.created.date.cmp(&a.1.created.date).then(b.1.code.cmp(&a.1.code)));
        out
    }

    /// Open a run: its last recorded analysis comes back with it, so that it can be read or run again.
    pub fn open_run(&mut self, track: Uuid, node: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        self.work.run = Some((track, node));
        self.work.picked.clear();
        self.work.first = None;
        self.work.problem = None;
        self.work.outcome = None;
        self.work.recorded = false;
        self.work.panels.clear();
        self.work.ran_with = None;
        self.work.labels.clear();
        self.work.label_boxes.clear();
        let kind = self.store.track(track).and_then(|t| t.node(node)).map(|n| n.kind.clone()).unwrap_or_default();
        let before = self.store.track(track).map(|t| analysis::of_node(t, node)).unwrap_or_default();
        match before.last() {
            Some((_, a)) => {
                self.work.plugin = Some(a.plugin.clone());
                self.work.sheets = vec![a.sheet.clone()];
                self.work.which = 0;
                self.work.marks = a.marks.clone();
                self.work.settings = a.settings.clone();
                self.work.outcome = Some(a.outcome.clone());
                self.work.recorded = true;
                self.work.labels = a.labels.clone();
                // What worked it out, and whether what is installed has moved on since.
                let behind = self.work.plugins.get(&a.plugin).is_some_and(|now| analysis::is_behind(a, now));
                self.work.ran_with = Some((analysis::worked_out_by(a), behind));
                self.note_conditions(window, cx);
            }
            None => {
                self.work.plugin = self.work.plugins.for_kind(&kind).first().map(|p| p.id.clone());
                self.work.sheets = vec![];
                self.work.which = 0;
                self.work.marks = vec![];
                self.work.settings = BTreeMap::new();
            }
        }
        self.fill_settings(window, cx);
        self.set_role(None, window, cx);
        cx.notify();
    }

    /// An input for each of the analysis's settings, holding what was recorded or its default.
    fn fill_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(plugin) = self.work.plugin(&self.work.plugins).cloned() else {
            self.work.choices = vec![];
            return;
        };
        self.work.choices = plugin
            .settings
            .iter()
            .map(|f| {
                let now = self.work.settings.get(&f.key).cloned().unwrap_or_else(|| f.default.clone());
                if !now.is_empty() {
                    self.work.settings.insert(f.key.clone(), now.clone());
                }
                (f.key.clone(), text_input(&now, &f.help, window, cx))
            })
            .collect();
        let watching: Vec<(String, Entity<InputState>)> = self.work.choices.clone();
        for (key, state) in watching {
            let watch = cx.observe(&state, move |this, s, cx| {
                let v = s.read(cx).value().to_string();
                this.work.settings.insert(key.clone(), v);
                cx.notify();
            });
            self.keep(watch);
        }
    }

    /// Choosing a role puts up that role's own fields.
    pub fn set_role(&mut self, role: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.work.role = role;
        let fields = self.role_fields();
        self.work.fields =
            fields.iter().map(|f| (f.key.clone(), text_input(&f.default, &crate::form::example(Some(&f.help)), window, cx))).collect();
        let watching: Vec<Entity<InputState>> = self.work.fields.iter().map(|(_, s)| s.clone()).collect();
        for state in watching {
            let watch = cx.observe(&state, |_, _, cx| cx.notify());
            self.keep(watch);
        }
        cx.notify();
    }

    fn role_fields(&self) -> Vec<Field> {
        let Some(plugin) = self.work.plugin(&self.work.plugins) else { return vec![] };
        let Some(role) = self.work.role.as_deref().and_then(|r| plugin.role(r)) else { return vec![] };
        role.fields.clone()
    }

    fn roles(&self) -> Vec<Role> {
        self.work.plugin(&self.work.plugins).map(|p| p.roles.clone()).unwrap_or_default()
    }

    /// The cells picked take the role and what was typed. A field that numbers itself gets 1, 2, 3 down the cells,
    /// which is how the technical replicates of one cDNA are told apart.
    fn apply_mark(&mut self, cx: &mut Context<Self>) {
        let Some(role) = self.work.role.clone() else { return };
        let fields = self.role_fields();
        let typed: BTreeMap<String, String> = self
            .work
            .fields
            .iter()
            .map(|(k, s)| (k.clone(), s.read(cx).value().to_string()))
            .filter(|(_, v)| !v.trim().is_empty())
            .collect();
        if let Some(f) = fields.iter().find(|f| f.required && !typed.contains_key(&f.key)) {
            self.work.problem = Some(format!("{} is needed", f.label));
            return;
        }
        let picked: Vec<(usize, usize)> = self.work.picked.iter().cloned().collect();
        for (i, (row, col)) in picked.iter().enumerate() {
            let mut values = typed.clone();
            for f in fields.iter().filter(|f| f.sequence) {
                // Typed in, it stands for the first of them; left empty, they count from one.
                let from: usize = typed.get(&f.key).and_then(|v| v.parse().ok()).unwrap_or(1);
                values.insert(f.key.clone(), (from + i).to_string());
            }
            self.work.marks.retain(|m| !(m.row == *row && m.col == *col));
            self.work.marks.push(Mark { row: *row, col: *col, role: role.clone(), values });
        }
        self.work.marks.sort_by_key(|m| (m.row, m.col));
        self.work.problem = None;
        self.work.outcome = None;
        self.work.recorded = false;
        self.work.picked.clear();
        self.work.first = None;
        cx.notify();
    }

    fn unmark(&mut self, cx: &mut Context<Self>) {
        let picked = self.work.picked.clone();
        self.work.marks.retain(|m| !picked.contains(&(m.row, m.col)));
        self.work.outcome = None;
        self.work.recorded = false;
        cx.notify();
    }

    /// An empty plate to count into, the shape of the one the run was done on.
    fn count_by_eye(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (rows, cols) = self.plate_shape();
        let name = self
            .work
            .run
            .and_then(|(t, n)| self.store.track(t).and_then(|t| t.node(n)))
            .map_or_else(|| "Counted by eye".to_string(), |n| format!("{} · counted by eye", n.code));
        self.work.sheets = vec![Sheet::plate(&name, rows, cols)];
        self.work.which = 0;
        self.work.marks.clear();
        self.work.outcome = None;
        self.work.recorded = false;
        self.work.problem = None;
        self.work.picked.clear();
        self.start_editing(1, 1, window, cx);
        cx.notify();
    }

    /// How many rows and columns the run's plate has, from the library's own vessels where one matches.
    fn plate_shape(&self) -> (usize, usize) {
        let said = self
            .work
            .run
            .and_then(|(t, n)| self.store.track(t).and_then(|t| t.node(n)))
            .map(|n| labtrack_core::condition::text(&n.fields, "plate").to_string())
            .unwrap_or_default();
        let wells: usize = said.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0);
        if wells > 0
            && let Some(v) = self.lib.vessels.iter().find(|v| v.rows * v.cols == wells && v.rows > 0)
        {
            return (v.rows, v.cols);
        }
        match wells {
            6 => (2, 3),
            12 => (3, 4),
            48 => (6, 8),
            96 => (8, 12),
            384 => (16, 24),
            _ => (4, 6),
        }
    }

    /// What was typed into the well being counted.
    pub fn write_cell(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some((row, col)) = self.work.editing else { return };
        let which = self.work.which;
        let Some(sheet) = self.work.sheets.get_mut(which) else { return };
        if sheet.rows.get(row).and_then(|r| r.get(col)).map(String::as_str) == Some(value) {
            return;
        }
        sheet.set(row, col, value);
        // The plate is not the one the answer was worked out from any more.
        self.work.outcome = None;
        self.work.recorded = false;
        cx.notify();
    }

    /// Put the cursor in a cell of a plate being counted.
    fn start_editing(&mut self, row: usize, col: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(sheet) = self.work.sheet() else { return };
        if !sheet.typed() || sheet.well_at(row, col).is_none() {
            return;
        }
        let now = sheet.rows.get(row).and_then(|r| r.get(col)).cloned().unwrap_or_default();
        self.work.editing = Some((row, col));
        let state = self.work.cell_box.clone();
        state.update(cx, |s, cx| s.set_value(now, window, cx));
        let handle = gpui_kit::Focusable::focus_handle(&state, cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    /// Enter moves on to the next well, so that a plate is counted without the mouse.
    fn next_cell(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((row, col)), Some(sheet)) = (self.work.editing, self.work.sheet().cloned()) else { return };
        let cols = sheet.rows.first().map(|r| r.len()).unwrap_or(1);
        let (mut r, mut c) = (row, col);
        match back {
            false => {
                c += 1;
                if c >= cols {
                    (r, c) = (r + 1, 1);
                }
            }
            true => match c <= 1 {
                true => (r, c) = (r.saturating_sub(1), cols.saturating_sub(1).max(1)),
                false => c -= 1,
            },
        }
        match sheet.well_at(r, c).is_some() {
            true => self.start_editing(r, c, window, cx),
            // Past the last well: the plate is counted.
            false => {
                self.work.editing = None;
                cx.notify();
            }
        }
    }

    /// Read the file named, as it is, into the table.
    fn import(&mut self, cx: &mut Context<Self>) {
        let path = value(&self.work.path, cx);
        if path.trim().is_empty() {
            self.work.problem = Some("Name the file the instrument wrote".into());
            return;
        }
        match labtrack_core::sheet::read(std::path::Path::new(path.trim())) {
            Ok(sheets) if sheets.is_empty() => self.work.problem = Some("There is nothing in that file".into()),
            Ok(sheets) => {
                // The one with the most readings in it is the one wanted, out of a workbook of several.
                self.work.which =
                    sheets.iter().enumerate().max_by_key(|(_, s)| s.rows.iter().map(|r| r.len()).sum::<usize>()).map_or(0, |(i, _)| i);
                self.work.problem = sheets
                    .iter()
                    .any(|s| s.cut)
                    .then(|| "The file is larger than the table shows; what is beyond it was left out.".to_string());
                self.work.sheets = sheets;
                self.work.marks.clear();
                self.work.outcome = None;
                self.work.recorded = false;
            }
            Err(e) => self.work.problem = Some(e.to_string()),
        }
        cx.notify();
    }

    /// Work it out, without recording anything: the numbers can be looked over first.
    fn work_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some((track, node)), Some(sheet)) = (self.work.run, self.work.sheet().cloned()) else { return };
        let Some(plugin) = self.work.plugin(&self.work.plugins).cloned() else { return };
        let Some(run) = self.store.track(track).and_then(|t| t.node(node)) else { return };
        let job = analysis::job(&self.store, run, &sheet, &self.work.marks, &self.work.settings);
        match labtrack_core::plugin::run(&plugin, &job) {
            Ok(outcome) => {
                self.work.ran_with =
                    Some((format!("{} v{} · {}", plugin.name, plugin.version, plugin.pin.clone().unwrap_or_default().in_short()), false));
                self.work.outcome = Some(outcome);
                self.work.panels.clear();
                self.note_conditions(window, cx);
                self.work.problem = None;
                self.work.recorded = false;
            }
            Err(e) => {
                self.work.outcome = None;
                self.work.problem = Some(e.to_string());
            }
        }
        cx.notify();
    }

    /// Every condition the charts have, each in the first graph to begin with, and each under its own name
    /// until someone gives it another.
    fn note_conditions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(out) = &self.work.outcome else { return };
        let groups: Vec<String> = out.charts.iter().flat_map(|c| c.bars.iter().map(|b| b.group.clone())).collect();
        for g in groups {
            self.work.panels.entry(g.clone()).or_insert(0);
            if !self.work.label_boxes.contains_key(&g) {
                let shown = self.work.labels.get(&g).cloned().unwrap_or_else(|| g.clone());
                let state = text_input(&shown, &g, window, cx);
                let key = g.clone();
                let watch = cx.observe(&state, move |this, s, cx| {
                    let typed = s.read(cx).value().trim().to_string();
                    // Empty, or back to what the condition itself says: there is no label to keep.
                    let before = this.work.labels.get(&key).cloned();
                    match typed.is_empty() || typed == key {
                        true => this.work.labels.remove(&key),
                        false => this.work.labels.insert(key.clone(), typed),
                    };
                    // A name is part of the record, so changing one is something to record.
                    if before != this.work.labels.get(&key).cloned() {
                        this.work.recorded = false;
                    }
                    cx.notify();
                });
                self.keep(watch);
                self.work.label_boxes.insert(g, state);
            }
        }
    }

    /// What a condition is called on the figure.
    fn shown_as(&self, group: &str) -> String {
        self.work.labels.get(group).cloned().unwrap_or_else(|| group.to_string())
    }

    /// Record it: the plate, the marks and the answer go in as one entry.
    fn keep_analysis(&mut self, cx: &mut Context<Self>) {
        let (Some((track, node)), Some(sheet)) = (self.work.run, self.work.sheet().cloned()) else { return };
        let Some(plugin) = self.work.plugin(&self.work.plugins).cloned() else { return };
        let entry = Entry { at: chrono::Local::now().fixed_offset(), by: value(&self.initials, cx), ..Default::default() };
        let marked = analysis::Marked {
            sheet,
            marks: self.work.marks.clone(),
            settings: self.work.settings.clone(),
            labels: self.work.labels.clone(),
        };
        match analysis::record(&mut self.store, track, entry, &plugin, node, marked) {
            Ok(outcome) => {
                self.work.outcome = Some(outcome);
                self.work.recorded = true;
                self.work.problem = None;
            }
            Err(e) => self.work.problem = Some(e.to_string()),
        }
        cx.notify();
    }

    /// The screen.
    pub fn analysis_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.work.plugins.all.is_empty() {
            return self.offer_analyses(cx);
        }
        let runs = self
            .runs()
            .iter()
            .map(|(t, n)| {
                let (tid, nid) = (t.id, n.id);
                let on = self.work.run == Some((tid, nid));
                let done = analysis::of_node(t, nid).last().map(|(_, a)| analysis::in_short(a));
                div()
                    .id(SharedString::from(format!("run-{}", n.code)))
                    .test_support()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .when(on, |d| d.bg(rgb(look::TEAL_PALE)))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(div().font_weight(FontWeight::MEDIUM).child(SharedString::from(n.code.clone())))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(SharedString::from(n.created.date.to_string())),
                            ),
                    )
                    .child(div().text_size(px(11.)).child(SharedString::from(n.kind_name.clone())))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(look::TEAL))
                            .child(SharedString::from(done.unwrap_or_else(|| format!("{} in", n.inputs.len())))),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.open_run(tid, nid, window, cx)))
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let list = div()
            .w(px(220.))
            .flex_none()
            .border_r_1()
            .border_color(cx.theme().border)
            .flex()
            .flex_col()
            .child(
                div()
                    .p_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Runs"))
                    .child(self.choose_studies(true, cx)),
            )
            .child(div().flex_1().min_h_0().overflow_y_scrollbar().child(div().px_2().pb_2().flex().flex_col().gap_1().children(runs)));
        let main =
            match self.work.run {
                None => div().p_4().child(faint(cx).child(
                    "Pick a run on the left. A qPCR plate or a BCA plate is a run of its own, with the samples of any study on it.",
                )),
                Some(_) => self.analysis_main(window, cx),
            };
        div().flex().size_full().child(list).child(div().flex_1().min_h_0().overflow_y_scrollbar().child(main)).into_any_element()
    }

    /// No analysis installed: the modules labtrack carries that hold one, each to be left in or out.
    fn offer_analyses(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let carried: Vec<labtrack_core::module::Offered> =
            labtrack_core::module::carried(&self.folder.join("library")).into_iter().filter(|o| o.holds.contains("an analysis")).collect();
        if self.work.wanted.is_empty() {
            self.work.wanted = carried.iter().map(|o| o.id.clone()).collect();
        }
        let rows: Vec<Div> = carried
            .iter()
            .map(|o| {
                let (id, on) = (o.id.clone(), self.work.wanted.contains(&o.id));
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(Checkbox::new(SharedString::from(format!("want-{id}"))).checked(on).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if !this.work.wanted.remove(&id) {
                                this.work.wanted.insert(id.clone());
                            }
                            cx.notify();
                        },
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().font_weight(FontWeight::MEDIUM).child(SharedString::from(format!("{} v{}", o.name, o.version))))
                            .child(faint(cx).text_size(px(12.)).child(SharedString::from(o.description.clone())))
                            .child(faint(cx).text_size(px(11.)).child(SharedString::from(format!("Holds {}", o.holds)))),
                    )
            })
            .collect();
        let wanted = self.work.wanted.len();
        div()
            .p_6()
            .max_w(px(820.))
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_size(px(18.)).font_weight(FontWeight::SEMIBOLD).child("Analyses"))
            .child(faint(cx).child(
                "None are installed yet. labtrack carries these; leave out any you don't want. Each brings its plate and its graph template with it, is pinned to the commit it came from, and every result says which one worked it out.",
            ))
            .children(rows)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("install-wanted")
                            .primary()
                            .label(match wanted {
                                0 => "Put none in".to_string(),
                                1 => "Put 1 in".to_string(),
                                n => format!("Put {n} in"),
                            })
                            .disabled(wanted == 0)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let wanted: Vec<String> = this.work.wanted.iter().cloned().collect();
                                for id in wanted {
                                    this.put_plugin_in(&id, window, cx);
                                }
                            })),
                    )
                    .child(faint(cx).text_size(px(12.)).child("Others go in under Settings, from a module repository on GitHub.")),
            )
            .into_any_element()
    }

    fn analysis_main(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let plugin = self.work.plugin(&self.work.plugins).cloned();
        let (track, node) = self.work.run.unwrap();
        let run = self.store.track(track).and_then(|t| t.node(node));
        let code = run.map(|n| n.code.clone()).unwrap_or_default();
        let inputs = run.map(|n| analysis::inputs(&self.store, n)).unwrap_or_default();
        let choose = self
            .work
            .plugins
            .for_kind(&run.map(|n| n.kind.clone()).unwrap_or_default())
            .into_iter()
            .map(|p| {
                let (id, on) = (p.id.clone(), self.work.plugin.as_deref() == Some(p.id.as_str()));
                Button::new(SharedString::from(format!("plugin-{id}")))
                    .small()
                    .label(p.name.clone())
                    .selected(on)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.work.plugin = Some(id.clone());
                        this.work.outcome = None;
                        this.fill_settings(window, cx);
                        this.set_role(None, window, cx);
                    }))
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let top = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(code.clone())))
                    .child(faint(cx).child(SharedString::from(format!("{} samples on it", inputs.len()))))
                    .children(choose),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(420.)).flex_none().child(Input::new(&self.work.path).id("analysis-path")))
                    .child(
                        Button::new("analysis-open")
                            .small()
                            .primary()
                            .label("Load the readings")
                            .on_click(cx.listener(|this, _, _, cx| this.import(cx))),
                    )
                    .child(
                        Button::new("analysis-plate")
                            .small()
                            .label("Count by eye")
                            .tooltip("An empty plate to type the counts into, the shape of the one the run was done on")
                            .on_click(cx.listener(|this, _, window, cx| this.count_by_eye(window, cx))),
                    ),
            )
            .when_some(plugin.clone(), |d, p| {
                d.child(div().max_w(px(860.)).child(faint(cx).text_size(px(12.)).child(SharedString::from(p.description.clone()))))
            });
        // The analysis that worked this out isn't installed any more: what was recorded is still shown.
        if plugin.is_none() && self.work.outcome.is_some() {
            return div()
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .child(top)
                .child(div().px_3().py_2().rounded_md().bg(rgb(0xFFF4E5)).text_size(px(12.)).text_color(rgb(0x8A5300)).child(
                    SharedString::from(format!(
                        "{} isn't installed here. This is what was recorded; put it back under Settings to work it out again.",
                        self.work.ran_with.clone().map(|(s, _)| s).unwrap_or_else(|| "The analysis".into())
                    )),
                ))
                .child(self.table(window, cx))
                .child(self.results(window, cx));
        }
        let body = match (self.work.sheet().is_some().then_some(()), plugin) {
            (Some(_), Some(p)) => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(self.table(window, cx))
                .child(self.annotate(&p, &inputs, window, cx))
                .child(self.results(window, cx)),
            _ => div().child(faint(cx).child("Load the file the instrument wrote. Every row and column of it is shown, as it came.")),
        };
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(top)
            .when_some(self.work.problem.clone(), |d, p| {
                d.child(
                    div()
                        .id("analysis-problem")
                        .test_support()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(rgb(0xFDECEA))
                        .text_color(rgb(0x9B1C1C))
                        .child(SharedString::from(p)),
                )
            })
            .child(body)
    }

    /// The file, cell for cell. A marked cell carries its role's colour and what it was marked as.
    fn table(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        // Enter in a well asks to move on; it is done here, where there is a window to put the cursor with.
        if let Some(back) = self.work.move_next.take() {
            self.next_cell(back, window, cx);
        }
        let Some(sheet) = self.work.sheet().cloned() else { return div() };
        let roles = self.roles();
        let colour = |role: &str| roles.iter().find(|r| r.id == role).map(|r| look::GROUPS[r.color % look::GROUPS.len()]);
        let columns = sheet.rows.iter().map(|r| r.len()).max().unwrap_or(0);
        // A plate counted by eye carries its own row letters and column numbers, so the table leaves its off.
        let plate = sheet.typed();
        let wide = if plate { 54. } else { 96. };
        let head = div().flex().gap(px(2.)).when(!plate, |d| {
            d.child(div().w(px(34.)).flex_none()).children((0..columns).map(|c| {
                div()
                    .w(px(wide))
                    .flex_none()
                    .text_size(px(10.))
                    .text_color(cx.theme().muted_foreground)
                    .child(SharedString::from(Sheet::column_name(c)))
            }))
        });
        let rows = sheet.rows.iter().enumerate().map(|(r, row)| {
            let cells = (0..columns).map(|c| {
                let text = row.get(c).cloned().unwrap_or_default();
                let mark = self.work.mark_at(r, c);
                let fill = mark.and_then(|m| colour(&m.role));
                let on = self.work.picked.contains(&(r, c));
                let tip: Option<String> = mark.map(|m| {
                    let bits: Vec<String> = m.values.iter().map(|(k, v)| format!("{k} {v}")).collect();
                    format!("{} {}", m.role, bits.join(" "))
                });
                // On a plate counted by eye, the well being typed into is a box.
                if self.work.editing == Some((r, c)) {
                    return div()
                        .w(px(wide))
                        .h(px(22.))
                        .flex_none()
                        .child(Input::new(&self.work.cell_box).id(SharedString::from(format!("cell-{}", Sheet::cell_name(r, c)))).xsmall())
                        .into_any_element();
                }
                let heading = plate && (r == 0 || c == 0);
                div()
                    .id(SharedString::from(format!("cell-{}", Sheet::cell_name(r, c))))
                    .test_support()
                    .w(px(wide))
                    .h(px(22.))
                    .flex_none()
                    .px_1()
                    .cursor_pointer()
                    .overflow_hidden()
                    .text_size(px(11.))
                    .when_some(fill, |d, f| d.bg(rgb(f)))
                    .map(|d| match on {
                        true => d.border_2().border_color(rgb(look::TEAL)),
                        false => d.border_1().border_color(rgb(0xE3E6E9)),
                    })
                    .when(heading, |d| d.text_color(cx.theme().muted_foreground).font_weight(FontWeight::MEDIUM))
                    .child(SharedString::from(text))
                    .when_some(tip, |d, t| d.child(div().absolute().child(SharedString::from(String::new())).id(SharedString::from(t))))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        let span = e.modifiers().shift;
                        this.pick(r, c, span, cx);
                        // A plain click on a well is where its count goes; Shift keeps to picking.
                        match !span && this.work.sheet().is_some_and(|s| s.typed()) {
                            true => this.start_editing(r, c, window, cx),
                            false => this.work.editing = None,
                        }
                    }))
                    .into_any_element()
            });
            div()
                .flex()
                .gap(px(2.))
                .when(!plate, |d| {
                    d.child(
                        div()
                            .w(px(34.))
                            .flex_none()
                            .text_size(px(10.))
                            .text_color(cx.theme().muted_foreground)
                            .child(SharedString::from((r + 1).to_string())),
                    )
                })
                .children(cells)
        });
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(sheet.name.clone())))
                    .child(faint(cx).child(SharedString::from(format!(
                        "{} rows · {} columns · {} cells marked",
                        sheet.rows.len(),
                        columns,
                        self.work.marks.len()
                    )))),
            )
            .child(
                div()
                    .id("analysis-table")
                    .max_h(px(300.))
                    .overflow_scroll()
                    .border_1()
                    .border_color(rgb(0x9FB3C8))
                    .rounded_md()
                    .p_1()
                    .child(div().flex().flex_col().gap(px(2.)).child(head).children(rows)),
            )
    }

    /// Clicking picks a cell; with Shift, every cell from the one picked first to this one.
    fn pick(&mut self, row: usize, col: usize, span: bool, cx: &mut Context<Self>) {
        match (span, self.work.first) {
            (true, Some((r0, c0))) => {
                self.work.picked.clear();
                for r in r0.min(row)..=r0.max(row) {
                    for c in c0.min(col)..=c0.max(col) {
                        self.work.picked.insert((r, c));
                    }
                }
            }
            _ => {
                if !self.work.picked.remove(&(row, col)) {
                    self.work.picked.insert((row, col));
                }
                self.work.first = Some((row, col));
            }
        }
        // What the cell already is, so that it can be read and changed rather than typed again.
        if let Some(mark) = self.work.mark_at(row, col).cloned()
            && self.work.picked.contains(&(row, col))
        {
            if self.work.role.as_deref() != Some(&mark.role) {
                self.work.problem = None;
            }
            self.work.problem = Some(format!("{} is {}", Sheet::cell_name(row, col), mark.role));
        }
        cx.notify();
    }

    /// What the picked cells are: the role, then that role's own fields.
    fn annotate(&mut self, plugin: &Plugin, inputs: &[labtrack_core::plugin::Input], window: &mut Window, cx: &mut Context<Self>) -> Div {
        let picked = self.work.picked.len();
        let roles = plugin
            .roles
            .iter()
            .map(|r| {
                let (id, on) = (r.id.clone(), self.work.role.as_deref() == Some(r.id.as_str()));
                Button::new(SharedString::from(format!("role-{id}")))
                    .small()
                    .label(r.name.clone())
                    .selected(on)
                    .on_click(cx.listener(move |this, _, window, cx| this.set_role(Some(id.clone()), window, cx)))
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let conditions = self
            .work
            .run
            .and_then(|(t, n)| self.store.track(t).and_then(|t| t.node(n)))
            .map(|n| analysis::conditions_of(&self.store, n))
            .unwrap_or_default();
        let fields = self.role_fields();
        let boxes = fields
            .iter()
            .zip(self.work.fields.clone())
            .map(|(f, (_, state))| {
                let options: Vec<String> = match f.kind {
                    FieldKind::Input => inputs.iter().map(|i| i.code.clone()).collect(),
                    FieldKind::Choice => f.options.iter().map(|c| c.value.clone()).collect(),
                    FieldKind::Bool => vec!["yes".into(), "no".into()],
                    FieldKind::Condition => conditions.clone(),
                    _ => vec![],
                };
                let label = match f.sequence {
                    true => format!("{} (counts on)", f.label),
                    false => f.label.clone(),
                };
                crate::look::labelled(label, pick(SharedString::from(format!("field-{}", f.key)), &state, options, false), cx).w(px(180.))
            })
            .collect::<Vec<_>>();
        let settings = plugin
            .settings
            .iter()
            .zip(self.work.choices.clone())
            .map(|(f, (_, state))| {
                let options: Vec<String> = match f.kind {
                    FieldKind::Choice => f.options.iter().map(|c| c.value.clone()).collect(),
                    FieldKind::Condition => conditions.clone(),
                    FieldKind::Bool => vec!["yes".into(), "no".into()],
                    _ => vec![],
                };
                crate::look::labelled(f.label.clone(), pick(SharedString::from(format!("setting-{}", f.key)), &state, options, false), cx)
                    .w(px(200.))
            })
            .collect::<Vec<_>>();
        let _ = window;
        div()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().items_center().gap_2().child(div().font_weight(FontWeight::SEMIBOLD).child("What these cells are")).child(
                faint(cx).child(SharedString::from(match picked {
                    0 => "Click the cells. Shift-click picks all of them up to there.".to_string(),
                    1 => "1 cell picked".to_string(),
                    n => format!("{n} cells picked, numbered in the order they are in"),
                })),
            ))
            .child(div().flex().gap_1().children(roles))
            .when(!boxes.is_empty(), |d| d.child(div().flex().flex_wrap().gap_2().children(boxes)))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("analysis-mark")
                            .small()
                            .primary()
                            .label("Mark them")
                            .disabled(picked == 0 || self.work.role.is_none())
                            .on_click(cx.listener(|this, _, _, cx| this.apply_mark(cx))),
                    )
                    .child(
                        Button::new("analysis-unmark")
                            .small()
                            .ghost()
                            .label("Take the mark off")
                            .disabled(picked == 0)
                            .on_click(cx.listener(|this, _, _, cx| this.unmark(cx))),
                    )
                    .child(
                        Button::new("analysis-settings")
                            .small()
                            .ghost()
                            .label(if self.work.settings_open { "Hide the settings" } else { "Settings" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.work.settings_open = !this.work.settings_open;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("analysis-run")
                            .small()
                            .primary()
                            .label("Work it out")
                            .disabled(self.work.marks.is_empty())
                            .on_click(cx.listener(|this, _, window, cx| this.work_out(window, cx))),
                    )
                    .child(
                        Button::new("analysis-keep")
                            .small()
                            .label(if self.work.recorded { "Recorded" } else { "Record it" })
                            .disabled(self.work.outcome.is_none() || self.work.recorded)
                            .on_click(cx.listener(|this, _, _, cx| this.keep_analysis(cx))),
                    ),
            )
            .when(self.work.settings_open, |d| d.child(div().flex().flex_wrap().gap_2().children(settings)))
    }

    /// What came of it: the figures, the charts, and the tables behind them.
    fn results(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(out) = self.work.outcome.clone() else { return div() };
        let figures = out.figures.iter().map(|f| {
            div()
                .px_3()
                .py_2()
                .rounded_md()
                .bg(rgb(look::TEAL_PALE))
                .flex()
                .flex_col()
                .child(div().text_size(px(11.)).child(SharedString::from(f.name.clone())))
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(f.value.clone())))
        });
        let tables =
            out.tables
                .iter()
                .map(|t| {
                    let head = div().flex().gap_2().children(t.columns.iter().map(|c| {
                        div()
                            .w(px(110.))
                            .flex_none()
                            .text_size(px(10.))
                            .text_color(cx.theme().muted_foreground)
                            .child(SharedString::from(c.clone()))
                    }));
                    let rows = t.rows.iter().map(|r| {
                        div().flex().gap_2().children(r.iter().map(|v| {
                            div().w(px(110.)).flex_none().text_size(px(11.)).overflow_hidden().child(SharedString::from(v.clone()))
                        }))
                    });
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().font_weight(FontWeight::MEDIUM).text_size(px(12.)).child(SharedString::from(t.name.clone())))
                        .child(div().child(head).children(rows))
                })
                .collect::<Vec<_>>();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .when_some(self.work.ran_with.clone(), |d, (said, behind)| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(faint(cx).text_size(px(11.)).child(SharedString::from(format!("Worked out by {said}"))))
                        .when(behind, |d| {
                            d.child(div().px_2().py_1().rounded_md().bg(rgb(0xFFF4E5)).text_size(px(11.)).text_color(rgb(0x8A5300)).child(
                                "A newer one is installed. Work it out again to use it; this entry keeps what it was worked out with.",
                            ))
                        }),
                )
            })
            .when(!out.figures.is_empty(), |d| d.child(div().flex().flex_wrap().gap_2().children(figures)))
            .children(out.problems.iter().map(|p| {
                div()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(0xFDECEA))
                    .text_color(rgb(0x9B1C1C))
                    .text_size(px(12.))
                    .child(SharedString::from(p.clone()))
            }))
            .children(out.notes.iter().map(|n| faint(cx).text_size(px(12.)).child(SharedString::from(n.clone()))))
            .child(self.charts(&out, window, cx))
            .when(!out.tables.is_empty(), |d| d.child(div().flex().flex_col().gap_3().children(tables)))
    }

    /// The charts, with the conditions' own controls: one graph, a graph each, or some together.
    /// The charts, with the conditions' own controls: one graph, a graph each, or some together.
    fn charts(&mut self, out: &Outcome, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let groups: Vec<String> = {
            let mut seen: Vec<String> = vec![];
            for c in &out.charts {
                for b in &c.bars {
                    if !seen.contains(&b.group) {
                        seen.push(b.group.clone());
                    }
                }
            }
            seen
        };
        let chips: Vec<Div> = groups
            .iter()
            .map(|g| {
                let panel = self.work.panels.get(g).copied().unwrap_or(0);
                let (shown, name) = (panel != HIDDEN, g.clone());
                let (to_panel, to_hide) = (name.clone(), name.clone());
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py_1()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(0xD9E2EC))
                    .child(match self.work.label_boxes.get(g) {
                        Some(state) => div()
                            .w(px(140.))
                            .child(Input::new(state).id(SharedString::from(format!("label-{g}"))).xsmall())
                            .into_any_element(),
                        None => div().text_size(px(11.)).child(SharedString::from(name)).into_any_element(),
                    })
                    .when(self.work.labels.contains_key(g), |d| {
                        let back = g.clone();
                        d.child(
                            Button::new(SharedString::from(format!("unname-{g}")))
                                .xsmall()
                                .ghost()
                                .label("↺")
                                .tooltip(SharedString::from(format!("Back to what the condition says: {g}")))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.work.labels.remove(&back);
                                    this.work.recorded = false;
                                    if let Some(state) = this.work.label_boxes.get(&back).cloned() {
                                        state.update(cx, |s, cx| s.set_value(back.clone(), window, cx));
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        Button::new(SharedString::from(format!("panel-{g}")))
                            .xsmall()
                            .ghost()
                            .label(match shown {
                                true => format!("graph {}", panel + 1),
                                false => "out".to_string(),
                            })
                            .tooltip("Which graph it is drawn in")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let now = this.work.panels.get(&to_panel).copied().unwrap_or(0);
                                let most = this.work.panels.values().filter(|p| **p != HIDDEN).copied().max().unwrap_or(0);
                                let next = if now == HIDDEN { 0 } else { (now + 1) % (most + 2) };
                                this.work.panels.insert(to_panel.clone(), next);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("hide-{g}")))
                            .xsmall()
                            .ghost()
                            .label(if shown { "hide" } else { "show" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let now = this.work.panels.get(&to_hide).copied().unwrap_or(0);
                                this.work.panels.insert(to_hide.clone(), if now == HIDDEN { 0 } else { HIDDEN });
                                cx.notify();
                            })),
                    )
            })
            .collect();
        let shown: Vec<usize> = {
            let mut p: Vec<usize> = self.work.panels.values().filter(|p| **p != HIDDEN).copied().collect();
            p.sort_unstable();
            p.dedup();
            if p.is_empty() { vec![0] } else { p }
        };
        // ---- a figure for each chart: the panels of it that are shown, side by side
        let into = self.work.panels.clone();
        let width = self.work.width_mm;
        let mut figures: Vec<(String, labtrack_core::figure::Drawn)> = vec![];
        let mut kept: Vec<chart::Shown> = vec![];
        for c in out.charts.iter().filter(|c| c.curve.is_none()) {
            let mut panels: Vec<(String, Vec<labtrack_core::plugin::Bar>)> = vec![];
            for p in &shown {
                let bars: Vec<&labtrack_core::plugin::Bar> =
                    c.bars.iter().filter(|b| into.get(&b.group).copied().unwrap_or(0) == *p).collect();
                if bars.is_empty() {
                    continue;
                }
                // A graph holding one condition is named for it, in place of a label under the axis.
                let mut mine: Vec<&str> = bars.iter().map(|b| b.group.as_str()).collect();
                mine.dedup();
                let name = if mine.len() == 1 && shown.len() > 1 { self.shown_as(mine[0]) } else { String::new() };
                let bars: Vec<labtrack_core::plugin::Bar> =
                    bars.into_iter().map(|b| labtrack_core::plugin::Bar { group: self.shown_as(&b.group), ..b.clone() }).collect();
                panels.push((name, bars));
            }
            if !panels.is_empty() {
                kept.push((c, panels));
            }
        }
        // One lettered figure holding them all, or one file each.
        if self.work.together && kept.len() > 1 {
            let wide = width.unwrap_or(180.0).max(120.0);
            figures.push(("together".into(), chart::together(&kept, self.work.linear, wide)));
        } else {
            for (c, panels) in kept {
                figures.push((c.id.clone(), chart::drawn(c, panels, c.log && !self.work.linear, width)));
            }
        }
        let drawings: Vec<Div> = figures
            .iter()
            .map(|(id, drawn)| {
                let (id, svg) = (id.clone(), drawn.clone());
                div().flex().flex_col().gap_1().child(chart::figure_image(drawn, 1.0)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .children(["svg", "tiff", "png"].map(|kind| {
                            let (id, svg) = (id.clone(), svg.svg.clone());
                            Button::new(SharedString::from(format!("save-{id}-{kind}")))
                                .xsmall()
                                .ghost()
                                .label(kind.to_uppercase())
                                .tooltip(match kind {
                                    "svg" => "Save the figure as SVG: the one to send a journal",
                                    "tiff" => "Save the figure as TIFF at 300 dpi",
                                    _ => "Save the figure as PNG at 300 dpi",
                                })
                                .on_click(cx.listener(move |this, _, _, cx| this.save_figure(&id, &svg, kind, cx)))
                        }))
                        .child(
                            faint(cx)
                                .text_size(px(10.))
                                .child(SharedString::from(format!("{:.0} × {:.0} mm", drawn.width_mm, drawn.height_mm))),
                        ),
                )
            })
            .collect();
        let curves: Vec<Div> = out.charts.iter().filter(|c| c.curve.is_some()).map(|c| self.curve_with_slider(c, window, cx)).collect();
        let widths = [("Fit", None), ("85 mm", Some(85.0)), ("120 mm", Some(120.0)), ("180 mm", Some(180.0))];
        div()
            .flex()
            .flex_col()
            .gap_2()
            .when(!groups.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(faint(cx).text_size(px(11.)).child("Conditions"))
                        .children(chips)
                        .child(Button::new("panels-one").xsmall().label("All in one").on_click(cx.listener(|this, _, _, cx| {
                            let keys: Vec<String> = this.work.panels.keys().cloned().collect();
                            for k in keys {
                                this.work.panels.insert(k, 0);
                            }
                            cx.notify();
                        })))
                        .when(out.charts.iter().any(|c| c.log), |d| {
                            d.child(
                                Button::new("panels-scale")
                                    .xsmall()
                                    .label(if self.work.linear { "Straight scale" } else { "Powers of ten" })
                                    .tooltip("How a fold change is drawn")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.work.linear = !this.work.linear;
                                        cx.notify();
                                    })),
                            )
                        })
                        .when(out.charts.iter().filter(|c| c.curve.is_none()).count() > 1, |d| {
                            d.child(
                                Button::new("panels-together")
                                    .xsmall()
                                    .label(if self.work.together { "One figure" } else { "A figure each" })
                                    .tooltip("Draw every graph into one lettered figure, under one caption")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.work.together = !this.work.together;
                                        cx.notify();
                                    })),
                            )
                        })
                        .child(Button::new("panels-each").xsmall().label("One each").on_click(cx.listener(|this, _, _, cx| {
                            let keys: Vec<String> = this.work.panels.keys().cloned().collect();
                            for (i, k) in keys.into_iter().enumerate() {
                                this.work.panels.insert(k, i);
                            }
                            cx.notify();
                        }))),
                )
            })
            .when(!figures.is_empty(), |d| {
                d.child(div().flex().items_center().gap_2().child(faint(cx).text_size(px(11.)).child("Figure width")).children(widths.map(
                    |(name, mm)| {
                        Button::new(SharedString::from(format!("width-{name}")))
                            .xsmall()
                            .label(name)
                            .selected(self.work.width_mm == mm)
                            .tooltip("85 mm is one column of a journal, 180 mm is two")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.work.width_mm = mm;
                                cx.notify();
                            }))
                    },
                )))
            })
            .when_some(self.work.saved.clone(), |d, where_| d.child(faint(cx).text_size(px(11.)).child(SharedString::from(where_))))
            .child(div().flex().flex_col().gap_3().children(drawings).children(curves))
    }

    /// The standard curve, with a slider along its concentration axis: pick a concentration and it says how much
    /// of each lysate, and how much buffer, makes it.
    fn curve_with_slider(&mut self, chart: &Chart, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let Some(c) = &chart.curve else { return div() };
        let (lo, hi) = {
            let xs: Vec<f64> = c.points.iter().chain(c.unknowns.iter()).chain(c.fit.iter()).map(|d| d.x).collect();
            (xs.iter().cloned().fold(f64::MAX, f64::min).max(0.0), xs.iter().cloned().fold(f64::MIN, f64::max))
        };
        if self.work.slider.is_none() {
            let start = self.work.want.unwrap_or((lo + hi) / 2.0).clamp(lo, hi);
            let step = ((hi - lo) / 200.0).max(0.1);
            let state = cx.new(|_| {
                SliderState::new().min(lo as f32).max(hi as f32).step(step as f32).default_value(SliderValue::Single(start as f32))
            });
            let watch = cx.subscribe(&state, |this, _, event: &SliderEvent, cx| {
                let (SliderEvent::Change(v) | SliderEvent::Release(v)) = event;
                this.work.want = Some(v.start() as f64);
                cx.notify();
            });
            self.keep(watch);
            // Typed in instead, the number is held to the curve's own range.
            let (low, high) = (lo, hi);
            let box_watch = cx.observe(&self.work.want_box, move |this, state, cx| {
                let typed = state.read(cx).value().to_string();
                if let Ok(v) = typed.trim().parse::<f64>() {
                    let held = v.clamp(low, high);
                    if this.work.want != Some(held) {
                        this.work.want = Some(held);
                        cx.notify();
                    }
                }
            });
            self.keep(box_watch);
            self.work.want = Some(start);
            self.work.want_box.update(cx, |s, cx| s.set_value(format!("{start:.1}"), window, cx));
            self.work.slider = Some(state);
        }
        let want = self.work.want.unwrap_or((lo + hi) / 2.0).clamp(lo, hi);
        let unit = self.work.settings.get("unit").cloned().unwrap_or_else(|| "µg/mL".into());
        let volume: f64 = self.work.settings.get("target_volume").and_then(|v| v.parse().ok()).unwrap_or(30.0);
        // What each lysate came to, from the analysis's own table, so that nothing is worked out twice.
        let lysates: Vec<(String, f64)> = self
            .work
            .outcome
            .as_ref()
            .and_then(|o| o.tables.iter().find(|t| t.id == "lysates"))
            .map(|t| {
                let at = |name: &str| t.columns.iter().position(|c| c.starts_with(name));
                match (at("Lysate"), at("Concentration")) {
                    (Some(code), Some(conc)) => {
                        t.rows.iter().filter_map(|r| Some((r.get(code)?.clone(), r.get(conc)?.parse::<f64>().ok()?))).collect()
                    }
                    _ => vec![],
                }
            })
            .unwrap_or_default();
        // One row per lysate: C1V1 = C2V2, and what is left is buffer.
        let mut seen: Vec<String> = vec![];
        let rows: Vec<Div> = lysates
            .into_iter()
            .filter(|(code, _)| {
                seen.iter().all(|s| s != code) && {
                    seen.push(code.clone());
                    true
                }
            })
            .map(|(code, have)| {
                let says = match analysis::to_make(have, want, volume) {
                    Some((take, buffer)) => format!("{take:.1} µL + {buffer:.1} µL buffer"),
                    None => format!("not enough: it is under {want:.0} {unit} itself"),
                };
                div()
                    .flex()
                    .gap_2()
                    .text_size(px(11.))
                    .child(div().w(px(80.)).flex_none().child(SharedString::from(code)))
                    .child(
                        div()
                            .w(px(110.))
                            .flex_none()
                            .text_color(cx.theme().muted_foreground)
                            .child(SharedString::from(format!("{have:.0} {unit}"))),
                    )
                    .child(div().child(SharedString::from(says)))
            })
            .collect();
        let slider = self.work.slider.clone();
        div().flex().flex_col().gap_2().child(chart::curve(chart, Some(want), cx)).child(
            div()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().font_weight(FontWeight::MEDIUM).text_size(px(12.)).child("To make a concentration"))
                        .child(div().w(px(90.)).flex_none().child(Input::new(&self.work.want_box).id("want-box")))
                        .child(
                            faint(cx).text_size(px(11.)).child(SharedString::from(format!(
                                "{unit} · {lo:.0} to {hi:.0}, the curve's own range · in {volume:.0} µL"
                            ))),
                        ),
                )
                .when_some(slider, |d, state| d.child(div().w(px(420.)).child(Slider::new(&state).horizontal())))
                .children(rows),
        )
    }

    /// Write a figure next to the data, and say where it went.
    fn save_figure(&mut self, id: &str, svg: &str, kind: &str, cx: &mut Context<Self>) {
        let code = self
            .work
            .run
            .and_then(|(t, n)| self.store.track(t).and_then(|t| t.node(n)).map(|n| n.code.clone()))
            .unwrap_or_else(|| "figure".into());
        let folder = self.folder.join("figures");
        let name = format!("{code} {id}.{kind}");
        let dpi = 300.0;
        let written = std::fs::create_dir_all(&folder)
            .map_err(labtrack_core::Error::from)
            .and_then(|()| labtrack_core::figure::bytes_for(&name, svg, dpi))
            .and_then(|bytes| std::fs::write(folder.join(&name), bytes).map_err(labtrack_core::Error::from));
        self.work.saved = Some(match written {
            Ok(()) => format!("Saved {name} in {}", folder.display()),
            Err(e) => format!("It couldn't be saved: {e}"),
        });
        cx.notify();
    }
}
