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
    input::{Input, InputState},
    scroll::ScrollableElement,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::analysis;
use labtrack_core::event::Class;
use labtrack_core::make::Entry;
use labtrack_core::plugin::{Field, FieldKind, Mark, Outcome, Plugin, Plugins, Role};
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
            .filter(|(_, n)| n.class == Class::Sample && !self.work.plugins.for_kind(&n.kind).is_empty())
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
                self.note_conditions();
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
    fn work_out(&mut self, cx: &mut Context<Self>) {
        let (Some((track, node)), Some(sheet)) = (self.work.run, self.work.sheet().cloned()) else { return };
        let Some(plugin) = self.work.plugin(&self.work.plugins).cloned() else { return };
        let Some(run) = self.store.track(track).and_then(|t| t.node(node)) else { return };
        let job = analysis::job(&self.store, run, &sheet, &self.work.marks, &self.work.settings);
        match labtrack_core::plugin::run(&plugin, &job) {
            Ok(outcome) => {
                self.work.outcome = Some(outcome);
                self.work.panels.clear();
                self.note_conditions();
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

    /// Every condition the charts have, each in the first graph to begin with.
    fn note_conditions(&mut self) {
        let Some(out) = &self.work.outcome else { return };
        let groups: Vec<String> = out.charts.iter().flat_map(|c| c.bars.iter().map(|b| b.group.clone())).collect();
        for g in groups {
            self.work.panels.entry(g).or_insert(0);
        }
    }

    /// Record it: the plate, the marks and the answer go in as one entry.
    fn keep_analysis(&mut self, cx: &mut Context<Self>) {
        let (Some((track, node)), Some(sheet)) = (self.work.run, self.work.sheet().cloned()) else { return };
        let Some(plugin) = self.work.plugin(&self.work.plugins).cloned() else { return };
        let entry = Entry { at: chrono::Local::now().fixed_offset(), by: value(&self.initials, cx), ..Default::default() };
        let marked = analysis::Marked { sheet, marks: self.work.marks.clone(), settings: self.work.settings.clone() };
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
                    ),
            )
            .when_some(plugin.clone(), |d, p| {
                d.child(div().max_w(px(860.)).child(faint(cx).text_size(px(12.)).child(SharedString::from(p.description.clone()))))
            });
        let body = match (self.work.sheet().is_some().then_some(()), plugin) {
            (Some(_), Some(p)) => {
                div().flex().flex_col().gap_3().child(self.table(cx)).child(self.annotate(&p, &inputs, window, cx)).child(self.results(cx))
            }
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
    fn table(&mut self, cx: &mut Context<Self>) -> Div {
        let Some(sheet) = self.work.sheet().cloned() else { return div() };
        let roles = self.roles();
        let colour = |role: &str| roles.iter().find(|r| r.id == role).map(|r| look::GROUPS[r.color % look::GROUPS.len()]);
        let columns = sheet.rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let head = div().flex().gap(px(2.)).child(div().w(px(34.)).flex_none()).children((0..columns).map(|c| {
            div()
                .w(px(96.))
                .flex_none()
                .text_size(px(10.))
                .text_color(cx.theme().muted_foreground)
                .child(SharedString::from(Sheet::column_name(c)))
        }));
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
                div()
                    .id(SharedString::from(format!("cell-{}", Sheet::cell_name(r, c))))
                    .test_support()
                    .w(px(96.))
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
                    .child(SharedString::from(text))
                    .when_some(tip, |d, t| d.child(div().absolute().child(SharedString::from(String::new())).id(SharedString::from(t))))
                    .on_click(cx.listener(move |this, e: &ClickEvent, _, cx| {
                        let span = e.modifiers().shift;
                        this.pick(r, c, span, cx);
                    }))
            });
            div()
                .flex()
                .gap(px(2.))
                .child(
                    div()
                        .w(px(34.))
                        .flex_none()
                        .text_size(px(10.))
                        .text_color(cx.theme().muted_foreground)
                        .child(SharedString::from((r + 1).to_string())),
                )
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
                            .on_click(cx.listener(|this, _, _, cx| this.work_out(cx))),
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
    fn results(&mut self, cx: &mut Context<Self>) -> Div {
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
            .child(self.charts(&out, cx))
            .when(!out.tables.is_empty(), |d| d.child(div().flex().flex_col().gap_3().children(tables)))
    }

    /// The charts, with the conditions' own controls: one graph, a graph each, or some together.
    fn charts(&mut self, out: &Outcome, cx: &mut Context<Self>) -> Div {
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
                    .child(div().text_size(px(11.)).child(SharedString::from(name)))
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
                                // Round the graphs it can go in, one more than there are now.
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
        let wide = shown.len() == 1;
        let into = self.work.panels.clone();
        let mut panels: Vec<Div> = vec![];
        for c in out.charts.iter().filter(|c| c.curve.is_none()) {
            for p in &shown {
                let bars: Vec<&labtrack_core::plugin::Bar> =
                    c.bars.iter().filter(|b| into.get(&b.group).copied().unwrap_or(0) == *p).collect();
                if !bars.is_empty() {
                    panels.push(chart::panel(c, bars, wide, c.log && !self.work.linear, cx));
                }
            }
        }
        let curves = out.charts.iter().filter(|c| c.curve.is_some()).map(|c| chart::curve(c, cx)).collect::<Vec<_>>();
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
                        .child(Button::new("panels-each").xsmall().label("One each").on_click(cx.listener(|this, _, _, cx| {
                            let keys: Vec<String> = this.work.panels.keys().cloned().collect();
                            for (i, k) in keys.into_iter().enumerate() {
                                this.work.panels.insert(k, i);
                            }
                            cx.notify();
                        }))),
                )
            })
            .child(div().flex().flex_wrap().gap_3().children(panels).children(curves))
    }
}
