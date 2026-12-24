//! The fixed organoid inventory worksheet, filled in from the entries, and every other sample.

use crate::form::value;
use crate::look::{self, faint};
use crate::sheet::Ask;
use crate::shell::Shell;
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{ActiveTheme, Disableable, Selectable, Sizable, button::Button, checkbox::Checkbox, input::Input};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::report::{self, Row};
use std::rc::Rc;

const COLUMNS: [(&str, f32); 8] = [
    ("Code", 78.),
    ("Type", 116.),
    ("Age", 46.),
    ("Collected", 96.),
    ("Fixed", 96.),
    ("Conditions", 0.),
    ("Left", 46.),
    ("Stored in", 140.),
];

impl Shell {
    fn sample_rows(&self, cx: &App) -> Vec<Row> {
        let find = value(&self.find_sample, cx).to_lowercase();
        let words: Vec<&str> = find.split_whitespace().collect();
        let fits = |r: &Row| {
            let text = format!("{} {} {} {} {} {} {}", r.code, r.label, r.kind_name, r.track_name, r.conditions, r.location, r.stains)
                .to_lowercase();
            self.studies.has(r.completed)
                && (self.gone || r.active)
                && self.kind.as_ref().is_none_or(|k| *k == r.kind)
                && words.iter().all(|w| text.contains(w))
        };
        report::rows(self.store.tracks()).into_iter().filter(fits).collect()
    }

    /// A new run with the ticked samples, where all of them can go into one.
    pub fn run_button(&self, rows: &[Row], cx: &Context<Self>) -> Option<Button> {
        let ticked: Vec<&Row> = rows.iter().filter(|r| r.active && self.ticked.contains(&r.node)).collect();
        let kind = self.lib.tracks.iter().find(|k| !ticked.is_empty() && ticked.iter().all(|r| k.inputs.contains(&r.kind)))?;
        let (id, nodes) = (kind.id.clone(), ticked.iter().map(|r| r.node).collect::<Vec<_>>());
        let label = format!("New {} run ({})", kind.name, nodes.len());
        Some(
            Button::new("run-ticked")
                .small()
                .outline()
                .label(label)
                .on_click(cx.listener(move |this, _, window, cx| this.ask(Ask::Run(id.clone(), nodes.clone()), window, cx))),
        )
    }

    /// A table of samples (and vessels), with boxes to tick those that can have a label; and what is ticked.
    pub fn sample_table(
        &self,
        id: &'static str,
        rows: Rc<Vec<Row>>,
        cx: &mut Context<Self>,
    ) -> (Div, AnyElement, Vec<(uuid::Uuid, uuid::Uuid)>) {
        let sized = |i: usize| {
            let w = COLUMNS[i].1;
            let d = div().px_2().min_w_0();
            if w == 0. { d.flex_1() } else { d.w(px(w)).flex_none() }
        };
        let count = rows.len();
        let ticked: Vec<(uuid::Uuid, uuid::Uuid)> =
            rows.iter().filter(|r| r.active && self.ticked.contains(&r.node)).rev().map(|r| (r.track, r.node)).collect();
        let marks = self.ticked.clone();
        // (An image has no label.)
        let things: Vec<String> = self.lib.samples.iter().filter(|s| s.stored).map(|s| s.id.clone()).collect();
        let all: Vec<uuid::Uuid> = rows.iter().filter(|r| r.active && things.contains(&r.kind)).map(|r| r.node).collect();
        let every = !all.is_empty() && all.iter().all(|n| marks.contains(n));
        let head = div()
            .flex()
            .py_2()
            .bg(rgb(0xEAF1FB))
            .text_sm()
            .font_semibold()
            .child(div().w(px(34.)).flex_none().pl_3().child(Checkbox::new("tick-all").checked(every).accessibility_label("All").on_click(
                cx.listener(move |this, on: &bool, _, cx| {
                    this.ticked = if *on { all.iter().copied().collect() } else { Default::default() };
                    cx.notify();
                }),
            )))
            .children(COLUMNS.iter().enumerate().map(|(i, c)| sized(i).child(c.0)));
        let shown = rows.clone();
        let me = cx.entity();
        let selected = self.node;
        let list = uniform_list(id, count, move |range, _, cx| {
            range
                .map(|i| {
                    let r = &shown[i];
                    let day = |d: Option<chrono::NaiveDate>| d.map(|d| d.to_string()).unwrap_or_default();
                    let conditions =
                        [r.conditions.clone(), r.label.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                    let cells = [
                        r.code.clone(),
                        r.kind_name.clone(),
                        r.age.map(|a| a.to_string()).unwrap_or_default(),
                        day(r.collected),
                        day(r.fixed.map(|f| f.date)),
                        conditions,
                        r.remaining.map(|n| n.to_string()).unwrap_or_default(),
                        r.location.clone(),
                    ];
                    let (track, node, me) = (r.track, r.node, me.clone());
                    div()
                        .id(("row", i))
                        .test_support()
                        .h(px(46.))
                        .w_full()
                        .flex()
                        .items_center()
                        .text_sm()
                        .cursor_pointer()
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .when(i % 2 == 1, |d| d.bg(rgb(0xF6F6F6)))
                        .when(!r.active, |d| d.text_color(cx.theme().muted_foreground))
                        .when(selected == Some(node), |d| d.bg(rgb(look::TEAL_PALE)))
                        .child(div().w(px(34.)).flex_none().pl_3().when(r.active && things.contains(&r.kind), |d| {
                            let me = me.clone();
                            d.child(Checkbox::new(("tick", i)).checked(marks.contains(&node)).accessibility_label(r.code.clone()).on_click(
                                move |on: &bool, _, cx| {
                                    cx.stop_propagation();
                                    let on = *on;
                                    me.update(cx, |this, cx| {
                                        if on {
                                            this.ticked.insert(node);
                                        } else {
                                            this.ticked.remove(&node);
                                        }
                                        cx.notify();
                                    })
                                },
                            ))
                        }))
                        .children(cells.into_iter().enumerate().map(|(i, text)| {
                            let w = COLUMNS[i].1;
                            let d = div().px_2().min_w_0().line_clamp(2).text_ellipsis();
                            if w == 0. { d.flex_1().child(text) } else { d.w(px(w)).flex_none().child(text) }
                        }))
                        .on_click(move |_, _, cx| me.update(cx, |this, cx| this.select(track, Some(node), cx)))
                })
                .collect::<Vec<_>>()
        });
        (head, list.flex_1().min_h_0().into_any_element(), ticked)
    }

    pub fn samples(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rows = Rc::new(self.sample_rows(cx));
        let count = rows.len();
        let (head, list, ticked) = self.sample_table("sample-rows", rows.clone(), cx);
        let choice = |id: Option<String>, name: String| {
            let on = self.kind == id;
            let button =
                Button::new(SharedString::from(format!("kind-{}", id.as_deref().unwrap_or("all")))).small().label(name).selected(on);
            button.on_click(cx.listener(move |this, _, _, cx| {
                this.kind = id.clone();
                cx.notify();
            }))
        };
        let kinds =
            std::iter::once(choice(None, "All".into())).chain(self.lib.samples.iter().map(|s| choice(Some(s.id.clone()), s.name.clone())));
        let kinds: Vec<Button> = kinds.collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(div().flex_1().text_xl().font_semibold().child("Fixed & samples"))
                            .child(div().w(px(260.)).child(Input::new(&self.find_sample).id("find-sample").cleanable(true)))
                            .child(
                                Button::new("labels")
                                    .small()
                                    .outline()
                                    .label(if ticked.is_empty() { "Labels".into() } else { format!("Labels ({})", ticked.len()) })
                                    .disabled(ticked.is_empty())
                                    .on_click(cx.listener(move |this, _, window, cx| this.labels(&ticked, window, cx))),
                            )
                            .children(self.run_button(&rows, cx))
                            .child(Button::new("export-csv").small().outline().label("Export these as CSV").on_click(cx.listener(
                                |this, _, window, cx| match report::csv(&this.sample_rows(cx)) {
                                    Ok(text) => this.export("samples", &text, window, cx),
                                    Err(e) => this.warn(e.to_string(), window, cx),
                                },
                            ))),
                    )
                    .child(div().flex().flex_wrap().gap_2().children(kinds))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(Checkbox::new("gone").label("Show used up and discarded").checked(self.gone).on_click(cx.listener(
                                |this, on: &bool, _, cx| {
                                    this.gone = *on;
                                    cx.notify();
                                },
                            )))
                            .child(faint(cx).child("Studies"))
                            .child(self.choose_studies(true, cx))
                            .child(faint(cx).child(format!("{count} shown"))),
                    ),
            )
            .child(head)
            .child(if count == 0 {
                div()
                    .p_6()
                    .child(faint(cx).child("Nothing here. Samples show up when they are fixed or taken from a culture."))
                    .into_any_element()
            } else {
                list
            })
            .into_any_element()
    }
}
