//! Multi-well plates: every well by what it was exposed to and what was taken from it.

use crate::look::{self, faint};
use crate::shell::Shell;
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Sizable,
    button::{Button, ButtonVariants},
    scroll::ScrollableElement,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::state::{Body, Node, Track, in_short};
use labtrack_core::wells;

/// Wells in groups: what a group's wells are under now that not all wells of the plate are.
fn groups(n: &Node) -> Vec<(String, Vec<String>)> {
    let spots = n.spots();
    let common = |event| spots.iter().all(|(_, s)| s.exposures.iter().any(|x| x.event == event && x.until.is_none()));
    let mut out: Vec<(String, Vec<String>)> = vec![];
    for (w, s) in &spots {
        let own: Vec<String> =
            s.exposures.iter().filter(|x| !x.stain && x.until.is_none() && !common(x.event)).map(|x| x.text.clone()).collect();
        let name = own.join(" + ");
        let well = w.unwrap_or_default().to_string();
        match out.iter_mut().find(|g| g.0 == name) {
            Some(g) => g.1.push(well),
            None => out.push((name, vec![well])),
        }
    }
    out
}

impl Shell {
    pub fn plates(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let is_plate = |n: &&Node| matches!(n.body, Body::Wells(_));
        let all: Vec<(&Track, &Node)> =
            self.store.tracks().iter().flat_map(|t| t.nodes.iter().filter(is_plate).map(move |n| (t, n))).collect();
        if all.is_empty() {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(div().text_lg().font_semibold().child("No plates yet"))
                .child(faint(cx).child("Start a tracking graph with a plate, or passage into one."))
                .into_any_element();
        }
        let list: Vec<_> = all
            .iter()
            .map(|(t, n)| {
                let (track, id, on) = (t.id, n.id, self.node == Some(n.id));
                let used = n.spots().iter().filter(|(_, s)| s.active()).count();
                div()
                    .id(SharedString::from(format!("plate-{id}")))
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .border_1()
                    .border_color(if on { rgb(look::TEAL).into() } else { cx.theme().border })
                    .when(on, |d| d.bg(rgb(look::TEAL_PALE)))
                    .child(div().text_sm().font_semibold().child(format!("{}  {}", n.code, n.label)))
                    .child(faint(cx).child(format!("{} · {used} of {} wells in use", n.kind_name, n.spots().len())))
                    .on_click(cx.listener(move |this, _, _, cx| this.select(track, Some(id), cx)))
            })
            .collect();
        let wide = (f32::from(window.viewport_size().width) - 176. - 348. - 50.).clamp(404., 660.);
        let now = self.selected().filter(|(_, n)| is_plate(n));
        let plate = now.map(|(t, n)| {
            let exposures = n.exposures();
            let spots = n.spots();
            let shared: Vec<_> = exposures.into_iter().filter(|x| x.until.is_none() && spots.iter().all(|(_, s)| s.exposures.iter().any(|y| y.event == x.event && y.until.is_none()))).collect();
            let shared = in_short(&shared);
            let legend = groups(n).into_iter().enumerate().filter(|(_, g)| !g.0.is_empty()).map(|(i, (name, wells_))| {
                let pick: Vec<String> = wells_.iter().filter(|w| n.spot(Some(w.as_str())).is_some_and(|s| s.active())).cloned().collect();
                div().flex().items_center().gap_2()
                    .child(div().size(px(16.)).rounded_full().bg(rgb(look::GROUPS[i % look::GROUPS.len()])))
                    .child(div().text_sm().child(name))
                    .child(faint(cx).child(wells::short(&wells_)))
                    .child(Button::new(("choose-group", i)).ghost().xsmall().label("Choose").on_click(cx.listener(move |this, _, _, cx| {
                        this.wells = pick.iter().cloned().collect();
                        cx.notify();
                    })))
            });
            let legend: Vec<Div> = legend.collect();
            div().flex().flex_col().gap_4()
                .child(div().child(div().text_xl().font_semibold().child(format!("{}  {}", n.code, n.label))).child(faint(cx).child(format!("{} · {}", n.kind_name, t.name))))
                .child(self.well_grid(t, n, wide, cx))
                .child(faint(cx).child("Click a well, a row letter or a column number to choose; click again to undo. A square is a coverslip; a grey well is used up, with what it went into."))
                .child(
                    div().flex().gap_2()
                        .child(Button::new("choose-all").small().outline().label("Choose all in use").on_click(cx.listener(|this, _, _, cx| {
                            let all = this.selected().map(|(_, n)| n.targets()).unwrap_or_default();
                            this.wells = all.into_iter().filter_map(|t| t.well).collect();
                            cx.notify();
                        })))
                        .child(Button::new("choose-none").small().outline().label("Choose none").on_click(cx.listener(|this, _, _, cx| {
                            this.wells.clear();
                            cx.notify();
                        }))),
                )
                .when(!shared.is_empty(), |d| d.child(div().text_sm().child(format!("All wells: {shared}"))))
                .child(div().flex().flex_col().gap_1().children(legend))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().p_4().flex().flex_wrap().gap_2().border_b_1().border_color(cx.theme().border).children(list))
            .child(div().flex_1().min_h_0().overflow_y_scrollbar().child(div().p_4().map(|d| match plate {
                Some(p) => d.child(p),
                None => d.child(faint(cx).child("Select a plate above.")),
            })))
            .into_any_element()
    }

    /// The plate with its wells to choose from, `width` wide.
    pub fn well_grid(&self, t: &Track, n: &Node, width: f32, cx: &Context<Self>) -> Div {
        let (rows, cols) = match self.lib.vessel(&n.kind) {
            Some(v) if v.rows > 0 => (v.rows, v.cols),
            // (Its definition is gone from the library: as large as its wells need.)
            _ => n
                .spots()
                .iter()
                .filter_map(|(w, _)| wells::parse(w.unwrap_or_default()))
                .fold((1, 1), |(r, c), (x, y)| (r.max(x + 1), c.max(y + 1))),
        };
        let edge = if width > 400. { 26. } else { 16. };
        let gap = if width > 400. { 8. } else { 4. };
        let side = ((width - edge - 24. - gap * (cols - 1) as f32) / cols as f32).min(110.);
        let small = side < 44.;
        let groups = groups(n);
        let header = |id: String, text: String, names: Vec<String>| {
            let names: Vec<String> = names.into_iter().filter(|w| n.spot(Some(w)).is_some_and(|s| s.active())).collect();
            div()
                .id(SharedString::from(id))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .cursor_pointer()
                .hover(|s| s.text_color(rgb(look::TEAL)))
                .child(text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let on = !names.iter().all(|w| this.wells.contains(w));
                    for w in &names {
                        if on {
                            this.wells.insert(w.clone());
                        } else {
                            this.wells.remove(w);
                        }
                    }
                    cx.notify();
                }))
        };
        let top =
            (0..cols).map(|c| header(format!("col-{c}"), (c + 1).to_string(), (0..rows).map(|r| wells::name(r, c)).collect()).w(px(side)));
        let top = div().flex().gap(px(gap)).pl(px(edge)).children(top.collect::<Vec<_>>());
        let lines: Vec<Div> = (0..rows)
            .map(|r| {
                let first = header(format!("row-{r}"), wells::name(r, 0)[..1].into(), (0..cols).map(|c| wells::name(r, c)).collect())
                    .w(px(edge - gap))
                    .h(px(side));
                let cells: Vec<AnyElement> = (0..cols)
                    .map(|c| {
                        let name = wells::name(r, c);
                        let Some(s) = n.spot(Some(&name)) else {
                            return div()
                                .size(px(side))
                                .flex_none()
                                .rounded_full()
                                .border_1()
                                .border_dashed()
                                .border_color(cx.theme().border)
                                .into_any_element();
                        };
                        let group = groups.iter().position(|g| g.1.contains(&name)).filter(|g| !groups[*g].0.is_empty());
                        let on = self.wells.contains(&name);
                        let taken: Vec<&Node> = t
                            .children(n.id)
                            .filter(|k| k.from.iter().any(|x| x.target.node == n.id && x.target.well.as_deref() == Some(&name)))
                            .collect();
                        let prefixes: Vec<&str> = taken.iter().map(|k| k.code.split('-').next().unwrap_or_default()).collect();
                        let fill = match (s.active(), group) {
                            (false, _) => rgb(0xE3E6E9),
                            (_, Some(g)) => rgb(look::GROUPS[g % look::GROUPS.len()]),
                            _ => rgb(0xF4F8FC),
                        };
                        let id = name.clone();
                        div()
                            .id(SharedString::from(format!("well-{name}")))
                            .size(px(side))
                            .flex_none()
                            .relative()
                            .rounded_full()
                            .cursor_pointer()
                            .bg(fill)
                            .test_support()
                            .map(|d| if on { d.border_3().border_color(rgb(look::TEAL)) } else { d.border_1().border_color(rgb(0x9FB3C8)) })
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .when(s.coverslip, |d| {
                                let w = side * 0.62;
                                let at = (side - w) / 2. - if on { 3. } else { 1. };
                                d.child(
                                    div()
                                        .absolute()
                                        .left(px(at))
                                        .top(px(at))
                                        .size(px(w))
                                        .border_1()
                                        .border_color(rgb(0x5B7088))
                                        .rounded_sm(),
                                )
                            })
                            .child(
                                div()
                                    .text_size(px(if small { 10. } else { 13. }))
                                    .when(!s.active(), |d| d.text_color(cx.theme().muted_foreground))
                                    .child(name),
                            )
                            .when(!small, |d| {
                                d.child(
                                    div().text_size(px(10.)).child(
                                        s.count
                                            .map(|c| format!("{c} org."))
                                            .into_iter()
                                            .chain(prefixes.into_iter().map(String::from))
                                            .collect::<Vec<_>>()
                                            .join(" "),
                                    ),
                                )
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.wells.remove(&id) {
                                    this.wells.insert(id.clone());
                                }
                                cx.notify();
                            }))
                            .into_any_element()
                    })
                    .collect();
                div().flex().gap(px(gap)).child(first).children(cells)
            })
            .collect();
        let used = edge + side * cols as f32 + gap * (cols - 1) as f32 + 26.;
        div()
            .w(px(used))
            .p_3()
            .rounded_xl()
            .border_1()
            .border_color(rgb(0x9FB3C8))
            .bg(rgb(0xFBFCFE))
            .flex()
            .flex_col()
            .gap(px(gap))
            .child(top)
            .children(lines)
    }
}
