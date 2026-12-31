//! Input fields made from the library's definitions: a condition's or sample's fields become the form,
//! so a field added in a JSON file shows up here without a change to the app.

use crate::look::{faint, labelled};
use chrono::NaiveDate;
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    Sizable,
    button::{Button, ButtonVariants},
    date_picker::{DatePicker, DatePickerState},
    input::{Input, InputState},
    menu::{DropdownMenu, PopupMenuItem},
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::Record;
use labtrack_core::condition::{Asked, Asks, Condition, Field, FieldKind, items, text};
use labtrack_core::library::Library;
use serde_json::Value;
use std::rc::Rc;

pub fn text_input(value: &str, placeholder: &str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    let (value, placeholder) = (value.to_string(), placeholder.to_string());
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value))
}

/// A definition's example, said to be one: a grey "10" could be taken for a value.
pub fn example(placeholder: Option<&str>) -> String {
    match placeholder.unwrap_or("") {
        p if p.parse::<f64>().is_ok() => format!("e.g. {p}"),
        p => p.into(),
    }
}

pub fn value(state: &Entity<InputState>, cx: &App) -> String {
    state.read(cx).value().trim().to_string()
}

pub fn date_input(date: Option<NaiveDate>, window: &mut Window, cx: &mut App) -> Entity<DatePickerState> {
    use chrono::Datelike;
    cx.new(|cx| {
        let mut state = DatePickerState::new(window, cx).date_format("%Y-%m-%d");
        if let Some(d) = date
            && let Ok(d) = jiff::civil::Date::new(d.year() as i16, d.month() as i8, d.day() as i8)
        {
            state.set_date(d, window, cx);
        }
        state
    })
}

pub fn date_value(state: &Entity<DatePickerState>, cx: &App) -> Option<NaiveDate> {
    state.read(cx).date().format("%Y-%m-%d")?.parse().ok()
}

/// A text box with a list to pick from; only what is in the list when `closed`.
pub fn pick(id: impl Into<ElementId>, state: &Entity<InputState>, options: Vec<String>, closed: bool) -> AnyElement {
    let id = id.into();
    let input = Input::new(state).id(id.clone()).readonly(closed);
    if options.is_empty() {
        return input.into_any_element();
    }
    let state = state.clone();
    let button = Button::new(ElementId::from((id, "pick")))
        .ghost()
        .xsmall()
        .tab_stop(false)
        .dropdown_caret(true)
        .tooltip("Choose")
        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
            options.iter().fold(menu.scrollable(true).max_h(px(280.)), |menu, option| {
                let (state, option) = (state.clone(), option.clone());
                menu.item(
                    PopupMenuItem::new(option.clone())
                        .on_click(move |_, window, cx| state.update(cx, |s, cx| s.set_value(option.clone(), window, cx))),
                )
            })
        });
    input.suffix(button).into_any_element()
}

enum Kind {
    Text { state: Entity<InputState>, unit: Option<Entity<InputState>> },
    Date(Entity<DatePickerState>),
    Items { child: Box<Condition>, forms: Vec<Entity<RecordForm>> },
}

/// The fields of one record, with any lists of records inside it.
pub struct RecordForm {
    lib: Rc<Library>,
    fields: Vec<(Field, Kind)>,
    depth: usize,
}

/// The fields of a condition, carrying what this person or this lab fills in for them.
///
/// Put on the fields rather than threaded through the form, because a field already knows how to
/// start from a default and there is one place that builds them. The order is this person's own
/// answer, then the lab's from the server, then whatever the module file suggests — most specific
/// first, so nobody's own choice is overruled by the lab's.
pub fn with_defaults(
    fields: Vec<labtrack_core::condition::Field>,
    condition: &str,
    store: &labtrack_core::store::Store,
) -> Vec<labtrack_core::condition::Field> {
    fields
        .into_iter()
        .map(|mut f| {
            if let Some(theirs) = store.default_for(condition, &f.key) {
                f.start = Some(theirs);
            }
            f
        })
        .collect()
}

/// What a date field's default means: a date as written, or `today`.
///
/// Dates ignored their default until now, which left the one date worth defaulting — the day
/// something was collected, almost always the day it is written down — starting empty on every
/// form. `today` has to be a word rather than a date because a date written in a module file is
/// right for one day and wrong afterwards.
fn a_day(default: Option<&str>) -> Option<chrono::NaiveDate> {
    match default?.trim() {
        "today" => Some(chrono::Local::now().date_naive()),
        written => written.parse().ok(),
    }
}

impl RecordForm {
    pub fn new(fields: Vec<Field>, lib: Rc<Library>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        Self::nested(fields, None, lib, 0, window, cx)
    }

    /// With the values of a record in it, to change them.
    pub fn filled(fields: Vec<Field>, record: &Record, lib: Rc<Library>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        Self::nested(fields, Some(record), lib, 0, window, cx)
    }

    fn nested(
        fields: Vec<Field>,
        record: Option<&Record>,
        lib: Rc<Library>,
        depth: usize,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        let now = |key: &str| record.map(|r| text(r, key).to_string());
        let mut out = vec![];
        for f in fields {
            let kind = match f.kind {
                FieldKind::Date => {
                    let filled = now(&f.key).and_then(|d| d.parse().ok());
                    Kind::Date(date_input(filled.or_else(|| a_day(f.start.as_deref())), window, cx))
                }
                FieldKind::Items => {
                    let Some(child) = f.condition.as_deref().and_then(|c| lib.condition(c)).filter(|_| depth < 4).cloned() else {
                        continue;
                    };
                    let records = record.map(|r| items(r, &f.key)).unwrap_or_default();
                    let forms = (0..records.len().max(f.min_items as usize))
                        .map(|i| Self::nested(child.fields(), records.get(i), lib.clone(), depth + 1, window, cx))
                        .collect();
                    Kind::Items { child: Box::new(child), forms }
                }
                _ => {
                    let state =
                        text_input(&now(&f.key).or(f.start.clone()).unwrap_or_default(), &example(f.placeholder.as_deref()), window, cx);
                    let unit = f.units.first().map(|u| {
                        let unit = now(&f.unit_key()).filter(|u| !u.is_empty()).unwrap_or(u.value.clone());
                        text_input(&unit, "", window, cx)
                    });
                    Kind::Text { state, unit }
                }
            };
            out.push((f, kind));
        }
        cx.new(|_| Self { lib, fields: out, depth })
    }

    /// What is typed, as the core stores it: empty fields are left out.
    pub fn record(&self, cx: &App) -> Record {
        let mut out = Record::new();
        for (f, kind) in &self.fields {
            match kind {
                Kind::Text { state, unit } => {
                    let v = value(state, cx);
                    if !v.is_empty() {
                        out.insert(f.key.clone(), Value::String(v));
                        if let Some(u) = unit {
                            out.insert(f.unit_key(), Value::String(value(u, cx)));
                        }
                    }
                }
                Kind::Date(state) => {
                    if let Some(d) = date_value(state, cx) {
                        out.insert(f.key.clone(), Value::String(d.to_string()));
                    }
                }
                Kind::Items { forms, .. } => {
                    out.insert(f.key.clone(), Value::Array(forms.iter().map(|r| Value::Object(r.read(cx).record(cx))).collect()));
                }
            }
        }
        out
    }
}

impl Render for RecordForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity_id();
        let mut row = div().id(("form", me.as_u64())).flex().flex_wrap().gap_3().w_full();
        for (i, (f, kind)) in self.fields.iter().enumerate() {
            let id = ElementId::from(SharedString::from(format!("field-{}", f.key)));
            let label = format!("{}{}", f.label(), if f.required { " *" } else { "" });
            let cell = match kind {
                Kind::Text { state, unit } => {
                    let options = f.options.iter().map(|o| o.value.clone()).collect();
                    let input = pick(id.clone(), state, options, f.closed());
                    let units = f.units.iter().map(|u| u.value.clone()).collect::<Vec<_>>();
                    let mut line = div().flex().gap_1().items_center();
                    if let Some(p) = f.prefix.as_ref().filter(|p| p.trim() != f.label()) {
                        line = line.child(faint(cx).child(p.clone()));
                    }
                    line = line.child(div().flex_1().min_w_0().child(input));
                    if let Some(u) = unit {
                        let wide = units.iter().any(|u| u.len() > 6);
                        line = line.child(div().w(px(if wide { 178. } else { 84. })).child(pick(
                            ElementId::from((id, "unit")),
                            u,
                            units,
                            true,
                        )));
                    }
                    let w = if unit.is_some() && f.units.iter().any(|u| u.value.len() > 6) { 290. } else { 220. };
                    labelled(label, line, cx).w(px(w)).flex_grow(1.)
                }
                Kind::Date(state) => labelled(label, DatePicker::new(state).cleanable(true).w_full(), cx).w(px(220.)).flex_grow(1.),
                Kind::Items { child, forms } => {
                    let full = f.max_items.is_some_and(|m| forms.len() >= m as usize);
                    let mut list = div().flex().flex_col().gap_2();
                    for (n, form) in forms.iter().enumerate() {
                        let line = div().flex().gap_2().items_end().child(div().flex_1().min_w_0().child(form.clone()));
                        list = list.child(line.when(forms.len() > f.min_items as usize, |l| {
                            l.child(Button::new(("remove", n + i * 100)).ghost().small().label("Remove").on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Kind::Items { forms, .. } = &mut this.fields[i].1 {
                                        forms.remove(n);
                                    }
                                    cx.notify();
                                },
                            )))
                        }));
                    }
                    let add = Button::new(("add", i)).small().outline().label(format!("Add {}", child.name.to_lowercase())).on_click(
                        cx.listener(move |this, _, window, cx| {
                            let (lib, depth) = (this.lib.clone(), this.depth + 1);
                            if let Kind::Items { child, forms } = &mut this.fields[i].1 {
                                forms.push(RecordForm::nested(child.fields(), None, lib, depth, window, cx));
                            }
                            cx.notify();
                        }),
                    );
                    labelled(label, list.when(!full, |l| l.child(div().flex().child(add))), cx).w_full()
                }
            };
            row = row.child(cell);
        }
        row
    }
}

/// A button that shows the choice made and opens a list of (id, name) to choose another.
pub fn menu(
    id: impl Into<ElementId>,
    now: &str,
    choices: Vec<(String, String)>,
    chosen: impl Fn(String, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let chosen = Rc::new(chosen);
    let button = Button::new(id).outline().dropdown_caret(true).label(now.to_string()).w_full();
    let button = button.dropdown_menu(move |menu, _, _| {
        choices.iter().fold(menu.scrollable(true).max_h(px(320.)), |menu, (id, name)| {
            let (id, chosen) = (id.clone(), chosen.clone());
            menu.item(PopupMenuItem::new(name.clone()).on_click(move |_, window, cx| chosen(id.clone(), window, cx)))
        })
    });
    button.into_any_element()
}

#[cfg(test)]
mod defaults {
    use super::a_day;

    /// `today` is a word, not a date, because a date written into a module file is right on the day
    /// it was written and wrong every day after.
    #[test]
    fn a_date_field_can_default_to_today_or_to_a_day() {
        assert_eq!(a_day(Some("today")), Some(chrono::Local::now().date_naive()));
        assert_eq!(a_day(Some("  today ")), Some(chrono::Local::now().date_naive()));
        assert_eq!(a_day(Some("2026-06-01")), "2026-06-01".parse().ok());
        assert_eq!(a_day(None), None);
        assert_eq!(a_day(Some("whenever")), None, "nonsense leaves the field empty rather than guessing");
    }
}
