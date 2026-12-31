//! Looking for things: the filter above a graph, and the Search screen, which looks through everything.
//! Both fill in a `labtrack_core::query::Filter`.

use crate::form::{date_input, date_value, menu, pick, text_input, value};
use crate::look::{faint, labelled};
use crate::shell::Shell;
use chrono::NaiveDate;
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Sizable,
    button::{Button, ButtonVariants},
    date_picker::{DatePicker, DatePickerState},
    input::{Input, InputState},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::condition::{Asked, Asks, Condition, FieldKind, VALUE};
use labtrack_core::library::Library;
use labtrack_core::query::{self, Count, Day, Filter, Having, Op, Part, Status, Studies};
use labtrack_core::report::{self, Row};
use std::rc::Rc;
use uuid::Uuid;

/// The filter above a graph: conditions, days and codes.
pub struct GraphFilter {
    pub open: bool,
    codes: Entity<InputState>,
    from: Entity<DatePickerState>,
    to: Entity<DatePickerState>,
    /// Conditions as they are in the graph: (id, text). All of them have to hold.
    pub conditions: Vec<(String, String)>,
}

impl GraphFilter {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            open: false,
            codes: text_input("", "e.g. RL-1 to RL-6, CV", window, cx),
            from: date_input(None, window, cx),
            to: date_input(None, window, cx),
            conditions: vec![],
        }
    }
    pub fn watch(&self, cx: &mut Context<Shell>) -> Vec<Subscription> {
        vec![
            cx.observe(&self.codes, |_, _, cx| cx.notify()),
            cx.observe(&self.from, |_, _, cx| cx.notify()),
            cx.observe(&self.to, |_, _, cx| cx.notify()),
        ]
    }
    /// Closing it shows the whole graph again.
    pub fn toggle(&mut self, window: &mut Window, cx: &mut App) {
        let open = !self.open;
        if !open {
            *self = Self::clear(self, window, cx);
        }
        self.open = open;
    }
    fn clear(&self, window: &mut Window, cx: &mut App) -> Self {
        // (The same inputs, emptied: they are being watched.)
        self.codes.update(cx, |s, cx| s.set_value("", window, cx));
        set_day(&self.from, None, window, cx);
        set_day(&self.to, None, window, cx);
        Self { open: self.open, codes: self.codes.clone(), from: self.from.clone(), to: self.to.clone(), conditions: vec![] }
    }
    /// What it asks of a graph; an error says what can't be read.
    pub fn read(&self, graph: Uuid, cx: &App) -> Result<Filter, String> {
        if !self.open {
            return Ok(Filter::default());
        }
        let having = |(condition, text): &(String, String)| Having { condition: condition.clone(), text: text.clone(), parts: vec![] };
        let f = Filter {
            graph: Some(graph),
            codes: value(&self.codes, cx),
            from: date_value(&self.from, cx),
            to: date_value(&self.to, cx),
            conditions: self.conditions.iter().map(having).collect(),
            ..Default::default()
        };
        query::check(&f).map_err(|e| e.to_string())?;
        Ok(f)
    }
}

fn set_day(state: &Entity<DatePickerState>, day: Option<NaiveDate>, window: &mut Window, cx: &mut App) {
    use chrono::Datelike;
    let day = day.and_then(|d| jiff::civil::Date::new(d.year() as i16, d.month() as i8, d.day() as i8).ok());
    state.update(cx, |s, cx| match day {
        Some(d) => s.set_date(d, window, cx),
        None => s.set_date(gpui_kit::component::calendar::Date::Single(None), window, cx),
    });
}

impl Shell {
    pub fn filter_bar(&self, graph: Uuid, error: Option<String>, counts: Option<Vec<Count>>, cx: &Context<Self>) -> Div {
        let there = query::conditions(&self.store, Some(graph)).unwrap_or_default();
        let choices: Vec<(String, String)> = there
            .iter()
            .enumerate()
            .filter(|(_, c)| !self.filter.conditions.iter().any(|(id, text)| *id == c.0 && *text == c.2))
            .map(|(i, c)| (i.to_string(), format!("{}: {}", c.1, c.2)))
            .collect();
        let me = cx.entity();
        let add = menu("filter-condition", "Choose", choices, move |i, _, cx| {
            let chosen = i.parse::<usize>().ok().and_then(|i| there.get(i)).map(|c| (c.0.clone(), c.2.clone()));
            me.update(cx, |this, cx| {
                this.filter.conditions.extend(chosen);
                cx.notify();
            })
        });
        let chips = self.filter.conditions.iter().enumerate().map(|(i, (_, text))| {
            Button::new(("filter-chip", i)).small().outline().label(format!("{text}  ×")).on_click(cx.listener(move |this, _, _, cx| {
                this.filter.conditions.remove(i);
                cx.notify();
            }))
        });
        let said = match (&error, &counts) {
            (Some(e), _) => e.clone(),
            (_, None) => "Choose a condition, days or IDs. The rest of the graph fades.".into(),
            (_, Some(c)) if c.is_empty() => "Nothing here fits.".into(),
            (_, Some(c)) => query::in_words(c),
        };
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
                    .flex_wrap()
                    .gap_3()
                    .items_end()
                    .child(labelled("Condition", add, cx).w(px(180.)))
                    .child(labelled("Made from", DatePicker::new(&self.filter.from).cleanable(true).w_full(), cx).w(px(150.)))
                    .child(labelled("to", DatePicker::new(&self.filter.to).cleanable(true).w_full(), cx).w(px(150.)))
                    .child(
                        labelled("IDs", Input::new(&self.filter.codes).id("filter-codes").cleanable(true), cx).w(px(200.)).flex_grow(1.),
                    ),
            )
            .when(!self.filter.conditions.is_empty(), |d| d.child(div().flex().flex_wrap().gap_2().children(chips)))
            .child(
                div()
                    .id("filter-counts")
                    .test_support()
                    .text_sm()
                    .when(counts.is_some(), |d| d.font_semibold())
                    .when(error.is_some(), |d| d.text_color(rgb(0x9B1C1C)))
                    .child(said),
            )
    }
}

/// A line of "Condition [field] [is] [value]".
struct Line {
    condition: String,
    key: String,
    op: Op,
    value: Entity<InputState>,
}

/// The Search screen's inputs.
pub struct Search {
    graph_kind: String,
    studies: Studies,
    kind: String,
    codes: Entity<InputState>,
    conditions: Vec<Line>,
    fields: Vec<Line>,
    day: Day,
    from: Entity<DatePickerState>,
    to: Entity<DatePickerState>,
    status: Status,
    unit: String,
    box_name: Entity<InputState>,
    by: Entity<InputState>,
    words: Entity<InputState>,
    name: Entity<InputState>,
    lines: Vec<Subscription>,
}

const OPS: [(Op, &str); 4] = [(Op::Contains, "contains"), (Op::Is, "is"), (Op::AtLeast, "at least"), (Op::AtMost, "at most")];
const DAYS: [(Day, &str); 5] = [
    (Day::Made, "Made"),
    (Day::Collected, "Collected"),
    (Day::Fixed, "Fixed"),
    (Day::Stained, "Stained"),
    (Day::Exposed, "Under the condition"),
];
const STATUS: [(Status, &str); 4] =
    [(Status::Any, "In use or gone"), (Status::InUse, "In use"), (Status::Gone, "Used up or discarded"), (Status::Planned, "Planned")];
const STUDIES: [(Studies, &str); 3] =
    [(Studies::All, "Active and completed"), (Studies::Active, "Active"), (Studies::Completed, "Completed")];

/// The name of a choice, and all of them for a menu.
fn named<T: PartialEq + Copy>(all: &[(T, &'static str)], now: T) -> (&'static str, Vec<(String, String)>) {
    let name = all.iter().find(|c| c.0 == now).map_or("", |c| c.1);
    (name, all.iter().enumerate().map(|(i, c)| (i.to_string(), c.1.to_string())).collect())
}

/// Every field of a condition, those of the lists inside it too: its key and what it is called.
fn fields_of(c: &Condition, lib: &Library, depth: usize) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    for f in c.fields() {
        match f.kind {
            FieldKind::Items => {
                let child = f.condition.as_deref().and_then(|id| lib.condition(id)).filter(|_| depth < 4);
                out.extend(child.map(|c| fields_of(c, lib, depth + 1)).unwrap_or_default());
            }
            _ if f.key == VALUE => {}
            _ => out.push((f.key.clone(), f.label().to_string())),
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|(k, _)| seen.insert(k.clone()));
    out
}

impl Search {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            graph_kind: String::new(),
            studies: Studies::All,
            kind: String::new(),
            codes: text_input("", "e.g. RL-1 to RL-6, CV", window, cx),
            conditions: vec![],
            fields: vec![],
            day: Day::Made,
            from: date_input(None, window, cx),
            to: date_input(None, window, cx),
            status: Status::Any,
            unit: String::new(),
            box_name: text_input("", "", window, cx),
            by: text_input("", "", window, cx),
            words: text_input("", "Any text", window, cx),
            name: text_input("", "Name, to save this search", window, cx),
            lines: vec![],
        }
    }
    pub fn watch(&self, cx: &mut Context<Shell>) -> Vec<Subscription> {
        let mut all: Vec<Subscription> =
            [&self.codes, &self.box_name, &self.by, &self.words].map(|i| cx.observe(i, |_, _, cx| cx.notify())).into();
        all.extend([&self.from, &self.to].map(|d| cx.observe(d, |_, _, cx| cx.notify())));
        all
    }
    fn line(&mut self, condition: &str, p: &Part, window: &mut Window, cx: &mut Context<Shell>) -> Line {
        let value = text_input(&p.value, "", window, cx);
        self.lines.push(cx.observe(&value, |_, _, cx| cx.notify()));
        Line { condition: condition.into(), key: p.key.clone(), op: p.op, value }
    }

    fn read(&self, cx: &App) -> Filter {
        let part = |l: &Line| Part { key: l.key.clone(), op: l.op, value: value(&l.value, cx) };
        let mut conditions: Vec<Having> = vec![];
        for l in &self.conditions {
            // Lines of the same condition are about the same one: that virus at that MOI.
            match conditions.iter_mut().find(|h| h.condition == l.condition) {
                Some(h) => h.parts.push(part(l)),
                None => conditions.push(Having { condition: l.condition.clone(), text: String::new(), parts: vec![part(l)] }),
            }
        }
        Filter {
            graph: None,
            graph_kind: self.graph_kind.clone(),
            studies: self.studies,
            kinds: Some(self.kind.clone()).filter(|k| !k.is_empty()).into_iter().collect(),
            codes: value(&self.codes, cx),
            conditions,
            day: self.day,
            from: date_value(&self.from, cx),
            to: date_value(&self.to, cx),
            status: self.status,
            unit: self.unit.clone(),
            box_name: value(&self.box_name, cx),
            by: value(&self.by, cx),
            fields: self.fields.iter().map(part).collect(),
            words: value(&self.words, cx),
        }
    }

    fn set(&mut self, f: &Filter, window: &mut Window, cx: &mut Context<Shell>) {
        self.lines.clear();
        (self.graph_kind, self.studies, self.day, self.status) = (f.graph_kind.clone(), f.studies, f.day, f.status);
        self.kind = f.kinds.first().cloned().unwrap_or_default();
        self.unit = f.unit.clone();
        for (input, v) in [(&self.codes, &f.codes), (&self.box_name, &f.box_name), (&self.by, &f.by), (&self.words, &f.words)] {
            let v = v.clone();
            input.update(cx, |s, cx| s.set_value(v, window, cx));
        }
        set_day(&self.from, f.from, window, cx);
        set_day(&self.to, f.to, window, cx);
        self.conditions = vec![];
        for h in &f.conditions {
            for p in &h.parts {
                let line = self.line(&h.condition, p, window, cx);
                self.conditions.push(line);
            }
        }
        self.fields = vec![];
        for p in &f.fields {
            let line = self.line("", p, window, cx);
            self.fields.push(line);
        }
    }
}

impl Shell {
    #[cfg(test)]
    pub fn search_filter(&self, cx: &App) -> Filter {
        self.search.read(cx)
    }

    fn found(&self, cx: &App) -> Result<(Vec<Row>, Vec<Count>), String> {
        let found = query::find(&self.store, &self.search.read(cx)).map_err(|e| e.to_string())?;
        let counts = query::count(&found);
        let rows = found.iter().filter_map(|f| {
            let t = self.store.track(f.graph)?;
            let (t, n) = t.node(f.node).map(|n| (t, n)).or_else(|| Some((t.ahead(), t.ahead().node(f.node)?)))?;
            let mut r = report::row(t, n);
            if !f.wells.is_empty() {
                r.label = [r.label, format!("wells {}", labtrack_core::wells::short(&f.wells))]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · ");
            }
            Some(r)
        });
        Ok((rows.collect(), counts))
    }

    /// One line of what a condition (or a sample's fields) has to be.
    fn line(&self, i: usize, l: &Line, of_sample: bool, cx: &Context<Self>) -> Div {
        let id = if of_sample { "field" } else { "having" };
        let change = |cx: &Context<Self>, set: fn(&mut Line, String)| {
            let me = cx.entity();
            move |v: String, _: &mut Window, cx: &mut App| {
                me.update(cx, |this, cx| {
                    let lines = if of_sample { &mut this.search.fields } else { &mut this.search.conditions };
                    if let Some(l) = lines.get_mut(i) {
                        set(l, v);
                    }
                    cx.notify();
                })
            }
        };
        let (mut fields, mut options) = (vec![], vec![]);
        if of_sample {
            for v in self.lib.versions_of(&self.search.kind) {
                for f in &v.fields {
                    if !fields.iter().any(|(k, _)| *k == f.key) {
                        fields.push((f.key.clone(), f.label().to_string()));
                    }
                    if f.key == l.key {
                        options = f.options.iter().map(|o| o.value.clone()).collect();
                    }
                }
            }
        } else if let Some(c) = self.lib.condition(&l.condition) {
            fields = vec![(String::new(), "Any of it".to_string())];
            fields.extend(fields_of(c, &self.lib, 0));
            options = self.lib.options(&l.condition, &l.key);
        }
        let field = fields.iter().find(|f| f.0 == l.key).map_or("Choose", |f| &f.1).to_string();
        let (op, ops) = named(&OPS, l.op);
        let name = self.lib.condition(&l.condition).map_or(String::new(), |c| c.name.clone());
        div()
            .flex()
            .gap_2()
            .items_center()
            .when(!of_sample, |d| d.child(div().w(px(130.)).flex_none().text_sm().child(name)))
            .child(div().w(px(170.)).child(menu(
                (SharedString::from(format!("{id}-key")), i),
                &field,
                fields,
                change(cx, |l, v| l.key = v),
            )))
            .child(div().w(px(110.)).child(menu(
                (SharedString::from(format!("{id}-op")), i),
                op,
                ops,
                change(cx, |l, v| l.op = v.parse::<usize>().ok().and_then(|i| OPS.get(i)).map_or(Op::Contains, |o| o.0)),
            )))
            .child(div().w(px(230.)).child(pick((SharedString::from(format!("{id}-value")), i), &l.value, options, false)))
            .child(Button::new((SharedString::from(format!("{id}-remove")), i)).ghost().small().label("Remove").on_click(cx.listener(
                move |this, _, _, cx| {
                    let lines = if of_sample { &mut this.search.fields } else { &mut this.search.conditions };
                    lines.remove(i);
                    cx.notify();
                },
            )))
    }

    pub fn search_screen(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let result = self.found(cx);
        let s = &self.search;
        let me = cx.entity();
        // A menu that sets one thing of the search.
        let choose = |id: &'static str, now: &str, choices: Vec<(String, String)>, set: fn(&mut Search, String)| {
            let me = me.clone();
            menu(id, now, choices, move |v, _, cx| {
                me.update(cx, |this, cx| {
                    set(&mut this.search, v);
                    cx.notify();
                })
            })
        };
        let first = |name: &str| (String::new(), name.to_string());
        let mut graphs = vec![first("All types")];
        graphs.extend(self.lib.tracks.iter().map(|k| (k.id.clone(), k.name.clone())));
        let mut kinds = vec![first("Everything"), ("sample".into(), "All samples".into()), ("vessel".into(), "All vessels".into())];
        kinds.extend(self.lib.samples.iter().map(|k| (k.id.clone(), k.name.clone())));
        kinds.extend(self.lib.vessels.iter().map(|k| (k.id.clone(), k.name.clone())));
        let mut units = vec![first("Anywhere")];
        units.extend(self.lib.storage.iter().map(|u| (u.id.clone(), u.title())));
        let name_of = |list: &[(String, String)], id: &str| list.iter().find(|c| c.0 == id).map_or(id.to_string(), |c| c.1.clone());
        let (graph, kind, unit) = (name_of(&graphs, &s.graph_kind), name_of(&kinds, &s.kind), name_of(&units, &s.unit));
        let ((studies, all_studies), (status, all_status), (day, days)) =
            (named(&STUDIES, s.studies), named(&STATUS, s.status), named(&DAYS, s.day));
        let conditions: Vec<(String, String)> =
            self.lib.conditions.iter().filter(|c| !self.lib.is_part(&c.id)).map(|c| (c.id.clone(), c.name.clone())).collect();
        let me_too = cx.entity();
        let add = menu("add-condition", "Add a condition", conditions, move |id, window, cx| {
            me_too.update(cx, |this, cx| {
                let line = this.search.line(&id, &Part::default(), window, cx);
                this.search.conditions.push(line);
                cx.notify();
            })
        });
        // Either phase makes a step worth searching by field: a reading is as much a field as a volume.
        let has_fields = self.lib.versions_of(&s.kind).iter().any(|v| !v.fields.is_empty() || !v.data.is_empty());
        let saved: Vec<Button> = query::saved(&self.store)
            .into_iter()
            .enumerate()
            .map(|(i, q)| {
                Button::new(("saved", i)).small().outline().label(q.name.clone()).on_click(cx.listener(move |this, _, window, cx| {
                    let mut search = std::mem::replace(&mut this.search, Search::new(window, cx));
                    search.set(&q.filter, window, cx);
                    let name = q.name.clone();
                    search.name.update(cx, |s, cx| s.set_value(name, window, cx));
                    this.search = search;
                    this.ticked.clear();
                    cx.notify();
                }))
            })
            .collect();
        let named_now = value(&s.name, cx);
        let is_saved = query::saved(&self.store).iter().any(|q| q.name.eq_ignore_ascii_case(&named_now));
        let w = |label: &'static str, width: f32, field: AnyElement| labelled(label, field, cx).w(px(width));
        let form = div()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_xl().font_semibold().pr_2().child("Search"))
                    .child(div().flex_1().flex().flex_wrap().gap_2().children(saved))
                    .child(Button::new("search-clear").small().ghost().label("Clear").on_click(cx.listener(|this, _, window, cx| {
                        let mut search = std::mem::replace(&mut this.search, Search::new(window, cx));
                        search.set(&Filter::default(), window, cx);
                        search.name.update(cx, |s, cx| s.set_value("", window, cx));
                        this.search = search;
                        cx.notify();
                    }))),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .child(w(
                        "Look for",
                        160.,
                        choose("search-kind", &kind, kinds, |s, v| {
                            s.kind = v;
                            s.fields.clear();
                        })
                        .into_any_element(),
                    ))
                    .child(w("In graphs of type", 150., choose("search-graph", &graph, graphs, |s, v| s.graph_kind = v).into_any_element()))
                    .child(w(
                        "Studies",
                        190.,
                        choose("search-studies", studies, all_studies, |s, v| {
                            s.studies = v.parse::<usize>().ok().and_then(|i| STUDIES.get(i)).map_or(Studies::All, |c| c.0)
                        })
                        .into_any_element(),
                    ))
                    .child(w(
                        "Status",
                        190.,
                        choose("search-status", status, all_status, |s, v| {
                            s.status = v.parse::<usize>().ok().and_then(|i| STATUS.get(i)).map_or(Status::Any, |c| c.0)
                        })
                        .into_any_element(),
                    ))
                    .child(w("IDs", 190., Input::new(&s.codes).id("search-codes").cleanable(true).into_any_element()).flex_grow(1.))
                    .child(w("Words", 160., Input::new(&s.words).id("search-words").cleanable(true).into_any_element()).flex_grow(1.)),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_3()
                    .child(w(
                        "Days",
                        150.,
                        choose("search-day", day, days, |s, v| {
                            s.day = v.parse::<usize>().ok().and_then(|i| DAYS.get(i)).map_or(Day::Made, |c| c.0)
                        })
                        .into_any_element(),
                    ))
                    .child(w("from", 140., DatePicker::new(&s.from).cleanable(true).w_full().into_any_element()))
                    .child(w("to", 140., DatePicker::new(&s.to).cleanable(true).w_full().into_any_element()))
                    .child(w("Stored in", 180., choose("search-unit", &unit, units, |s, v| s.unit = v).into_any_element()))
                    .child(w("Box", 100., Input::new(&s.box_name).id("search-box").into_any_element()))
                    .child(w("Initials", 70., Input::new(&s.by).id("search-by").into_any_element())),
            )
            .children(s.conditions.iter().enumerate().map(|(i, l)| self.line(i, l, false, cx)).collect::<Vec<_>>())
            .children(s.fields.iter().enumerate().map(|(i, l)| self.line(i, l, true, cx)).collect::<Vec<_>>())
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(div().w(px(170.)).child(add))
                    .when(has_fields, |d| {
                        d.child(Button::new("add-field").outline().label(format!("Add a field of {kind}")).on_click(cx.listener(
                            |this, _, window, cx| {
                                let line = this.search.line("", &Part::default(), window, cx);
                                this.search.fields.push(line);
                                cx.notify();
                            },
                        )))
                    })
                    .child(div().flex_1())
                    .child(div().w(px(220.)).child(Input::new(&s.name).id("search-name")))
                    .child(Button::new("search-save").outline().label("Save").on_click(cx.listener(|this, _, window, cx| {
                        let (name, filter) = (value(&this.search.name, cx), this.search.read(cx));
                        match query::save(&this.store, &name, Some(filter)) {
                            Ok(()) => this.say(format!("Saved the search {name}"), window, cx),
                            Err(e) => this.warn(e.to_string(), window, cx),
                        }
                        cx.notify();
                    })))
                    .when(is_saved, |d| {
                        d.child(Button::new("search-forget").ghost().label("Forget it").on_click(cx.listener(|this, _, window, cx| {
                            let name = value(&this.search.name, cx);
                            if let Err(e) = query::save(&this.store, &name, None) {
                                this.warn(e.to_string(), window, cx);
                            }
                            cx.notify();
                        })))
                    }),
            );
        let screen = div().size_full().flex().flex_col().child(form);
        let (rows, counts) = match result {
            Ok(r) => r,
            Err(e) => {
                return screen
                    .child(div().id("search-error").test_support().p_4().text_sm().text_color(rgb(0x9B1C1C)).child(e))
                    .into_any_element();
            }
        };
        let rows = Rc::new(rows);
        let none = rows.is_empty();
        let (head, list, ticked) = self.sample_table("search-rows", rows.clone(), cx);
        let run = self.run_button(&rows, cx);
        screen
            .child(
                div()
                    .px_4()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().id("search-counts").test_support().flex_1().min_w_0().text_sm().font_semibold().child(if none {
                        "Nothing fits.".into()
                    } else {
                        query::in_words(&counts)
                    }))
                    .when(!ticked.is_empty(), |d| {
                        d.child(
                            Button::new("search-labels")
                                .small()
                                .outline()
                                .label(format!("Labels ({})", ticked.len()))
                                .on_click(cx.listener(move |this, _, window, cx| this.labels(&ticked, window, cx))),
                        )
                    })
                    .children(run)
                    .child(Button::new("search-csv").small().outline().label("Export these as CSV").on_click(cx.listener(
                        move |this, _, window, cx| match report::csv(&rows) {
                            Ok(text) => this.export("search", &text, window, cx),
                            Err(e) => this.warn(e.to_string(), window, cx),
                        },
                    ))),
            )
            .child(head)
            .child(if none {
                div().p_6().child(faint(cx).child("Take something out of the search to find more.")).into_any_element()
            } else {
                list
            })
            .into_any_element()
    }
}
