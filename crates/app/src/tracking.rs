//! The tracking worksheet: the graphs on the left, and the selected one from its source plate through
//! passages to fixation and samples.

use crate::form::value;
use crate::look::{self, faint};
use crate::sheet::Ask;
use crate::shell::{Shell, Studies};
use chrono::NaiveDate;
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Sizable,
    button::{Button, ButtonVariants},
    input::Input,
    scroll::ScrollableElement,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::event::Class;
use labtrack_core::state::{Node, Track, in_short};
use std::collections::HashMap;
use uuid::Uuid;

const CARD: (f32, f32) = (188., 92.);
const GAP: (f32, f32) = (44., 14.);

/// A box of the graph: a node, or several like samples taken together.
struct Card {
    nodes: Vec<Uuid>,
    group: Option<(Uuid, String, NaiveDate)>,
    from: Option<usize>,
    col: usize,
    y: f32,
}

/// Where everything goes: what came from a node is one column on, at its height.
fn place(t: &Track, opened: &std::collections::HashSet<(Uuid, String, NaiveDate)>) -> (Vec<Card>, usize, f32) {
    let mut children: HashMap<Option<Uuid>, Vec<&Node>> = HashMap::new();
    for n in &t.nodes {
        children.entry(n.from.first().map(|s| s.target.node)).or_default().push(n);
    }
    let mut cards: Vec<Card> = vec![];
    let mut y = 0.;
    // Depth first: a card's height is that of its first child, and siblings go below one another.
    fn put(
        at: Option<Uuid>,
        from: Option<usize>,
        col: usize,
        y: &mut f32,
        cards: &mut Vec<Card>,
        children: &HashMap<Option<Uuid>, Vec<&Node>>,
        opened: &std::collections::HashSet<(Uuid, String, NaiveDate)>,
    ) {
        let mut done: Vec<Uuid> = vec![];
        let list = children.get(&at).map(Vec::as_slice).unwrap_or_default();
        for (i, n) in list.iter().enumerate() {
            if done.contains(&n.id) {
                continue;
            }
            if i > 0 {
                *y += CARD.1 + GAP.1;
            }
            let alike: Vec<Uuid> = list
                .iter()
                .filter(|m| {
                    m.class == Class::Sample && m.kind == n.kind && m.created.date == n.created.date && !children.contains_key(&Some(m.id))
                })
                .map(|m| m.id)
                .collect();
            let key = at.map(|a| (a, n.kind.clone(), n.created.date));
            let index = cards.len();
            if alike.len() > 2 && alike.contains(&n.id) && !key.as_ref().is_some_and(|k| opened.contains(k)) {
                done.extend(&alike);
                cards.push(Card { nodes: alike, group: key, from, col, y: *y });
                continue;
            }
            cards.push(Card { nodes: vec![n.id], group: None, from, col, y: *y });
            put(Some(n.id), Some(index), col + 1, y, cards, children, opened);
        }
    }
    put(None, None, 0, &mut y, &mut cards, &children, opened);
    let cols = cards.iter().map(|c| c.col + 1).max().unwrap_or(1);
    (cards, cols, y + CARD.1)
}

impl Shell {
    pub fn tracking(&mut self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .size_full()
            .flex()
            .child(self.track_list(cx))
            .child(div().flex_1().min_w_0().h_full().child(self.graph(cx)))
            .into_any_element()
    }

    fn track_list(&self, cx: &mut Context<Self>) -> Div {
        let find = value(&self.find_track, cx).to_lowercase();
        let about = |t: &Track| t.about.values().map(|a| a.text.clone()).collect::<Vec<_>>().join(", ");
        let words: Vec<&str> = find.split_whitespace().collect();
        let done = self.studies == Studies::Completed;
        let (shown, others): (Vec<&Track>, Vec<&Track>) =
            self.store.tracks().iter().filter(|t| labtrack_core::report::is_about(t, &words)).partition(|t| t.completed.is_some() == done);
        let nothing = shown.is_empty();
        let others = if words.is_empty() { 0 } else { others.len() };
        let items: Vec<_> = shown
            .into_iter()
            .map(|t| {
                let (id, first) = (t.id, t.nodes.first().map(|n| n.id));
                let on = self.track == Some(id);
                let growing = t.nodes.iter().filter(|n| n.class == Class::Vessel && n.active()).count();
                let growing = match (t.completed, growing) {
                    (Some(_), _) => String::new(),
                    (_, 0) => "nothing in culture".into(),
                    (_, n) => format!("{n} in culture"),
                };
                let dates = match t.completed {
                    Some(w) => format!("{} to {} {}", t.started, w.date, t.by),
                    None => format!("Started {} {}", t.started, t.by),
                };
                div()
                    .id(SharedString::from(format!("track-{id}")))
                    .p_2p5()
                    .rounded_md()
                    .cursor_pointer()
                    .border_1()
                    .border_color(if on { rgb(look::TEAL).into() } else { cx.theme().transparent })
                    .when(on, |d| d.bg(rgb(look::TEAL_PALE)))
                    .when(!on, |d| d.hover(|s| s.bg(cx.theme().muted)))
                    .child(div().text_sm().font_semibold().child(t.name.clone()))
                    .child(faint(cx).child([about(t), growing].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")))
                    .child(faint(cx).child(dates))
                    .on_click(cx.listener(move |this, _, _, cx| this.select(id, first, cx)))
            })
            .collect();
        div()
            .w(px(236.))
            .flex_none()
            .h_full()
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
                    .child(
                        Button::new("new-track")
                            .primary()
                            .w_full()
                            .label("New tracking graph")
                            .on_click(cx.listener(|this, _, window, cx| this.ask(Ask::Start, window, cx))),
                    )
                    .child(self.choose_studies(false, cx))
                    .child(Input::new(&self.find_track).id("find-track").cleanable(true)),
            )
            .child(
                div().flex_1().min_h_0().overflow_y_scrollbar().child(
                    div()
                        .px_3()
                        .pb_3()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .when(nothing, |d| {
                            d.child(faint(cx).p_2().child(if words.is_empty() { "None yet." } else { "Nothing found here." }))
                        })
                        .children(items)
                        .when(others > 0, |d| {
                            let (to, name) = if done { (Studies::Active, "active") } else { (Studies::Completed, "completed") };
                            d.child(
                                Button::new("found-elsewhere")
                                    .ghost()
                                    .small()
                                    .label(format!("{others} found in {name} studies"))
                                    .on_click(cx.listener(move |this, _, _, cx| this.show_studies(to, cx))),
                            )
                        }),
                ),
            )
    }

    fn graph(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(t) = self.track.and_then(|id| self.store.track(id)) else {
            return div()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_2()
                .child(look::vessel(labtrack_core::library::Form::Dish, Some(9), true, false, 96.))
                .child(div().text_lg().font_semibold().child("Nothing is tracked yet"))
                .child(faint(cx).child("Start with a source plate of organoids, or a flask or plate of cells."))
                .into_any_element();
        };
        let (cards, cols, height) = place(t, &self.opened);
        let x = |col: usize| col as f32 * (CARD.0 + GAP.0);
        let width = x(cols) - GAP.0;

        let lines: Vec<(Point<f32>, Point<f32>)> = cards
            .iter()
            .filter_map(|c| {
                let from = &cards[c.from?];
                Some((point(x(from.col) + CARD.0, from.y + CARD.1 / 2.), point(x(c.col), c.y + CARD.1 / 2.)))
            })
            .collect();
        let edges = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                for (a, b) in &lines {
                    let at = |p: Point<f32>| bounds.origin + point(px(p.x), px(p.y));
                    let mid = (a.x + b.x) / 2.;
                    let mut line = PathBuilder::stroke(px(1.5));
                    line.move_to(at(*a));
                    line.cubic_bezier_to(at(point(b.x - 5., b.y)), at(point(mid, a.y)), at(point(mid, b.y)));
                    let mut head = PathBuilder::fill();
                    head.add_polygon(&[at(*b), at(point(b.x - 8., b.y - 4.)), at(point(b.x - 8., b.y + 4.))], true);
                    for path in [line.build(), head.build()].into_iter().flatten() {
                        window.paint_path(path, rgb(0x7B8794));
                    }
                }
            },
        )
        .absolute()
        .size_full();

        // The worksheet's headings, by what each column holds.
        let headings = (0..cols).map(|c| {
            let here: Vec<&Node> = cards.iter().filter(|k| k.col == c).filter_map(|k| t.node(k.nodes[0])).collect();
            let name = if c == 0 {
                "Source"
            } else if here.iter().any(|n| n.class == Class::Vessel) {
                "Passage"
            } else if here.iter().any(|n| n.fixes) {
                "Fixation"
            } else {
                "Samples"
            };
            div().w(px(CARD.0)).mr(px(GAP.0)).flex_none().text_center().text_lg().child(name)
        });
        let headings: Vec<Div> = headings.collect();

        let boxes: Vec<_> = cards
            .iter()
            .filter_map(|c| {
                let n = t.node(c.nodes[0])?;
                let card = div().absolute().left(px(x(c.col))).top(px(c.y)).w(px(CARD.0)).h(px(CARD.1));
                Some(card.child(self.card(t, n, c, cx)))
            })
            .collect();

        let today = chrono::Local::now().date_naive();
        let first = t.nodes.first();
        let head = |label: &str, v: String| {
            div()
                .flex_1()
                .min_w(px(96.))
                .flex()
                .flex_col()
                .justify_between()
                .gap_1()
                .child(div().text_sm().text_center().child(label.to_string()))
                .child(
                    div()
                        .px_2()
                        .py_1()
                        .min_h(px(34.))
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(cx.theme().background)
                        .text_center()
                        .text_sm()
                        .child(v),
                )
        };
        let placed: Option<u32> = t.nodes.iter().filter(|n| n.from.is_empty()).flat_map(|n| n.spots()).map(|(_, s)| s.placed).sum();
        let left: Option<u32> = t.nodes.iter().filter(|n| n.class == Class::Vessel).map(|n| n.count()).sum();
        let header = div()
            .flex()
            .flex_wrap()
            .gap_3()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar)
            .when(t.counted, |d| d.child(head("Number of organoids", format!("{} ({} left)", placed.unwrap_or(0), left.unwrap_or(0)))))
            .when_some(t.age(t.started), |d, a| {
                d.child(head(
                    "Day",
                    match t.age(today) {
                        Some(n) if n != a && t.completed.is_none() => format!("{a} (now {n})"),
                        _ => a.to_string(),
                    },
                ))
            })
            .child(head("Date", t.started.to_string()))
            .children(t.about.values().map(|a| head(&a.name, a.text.clone())).collect::<Vec<_>>())
            .children(first.and_then(|n| n.passage).map(|p| head("Passage", p.to_string())))
            .child(head("Signature", t.by.clone()));
        let id = t.id;
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_4()
                    .pt_4()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(div().flex_1().min_w_0().text_xl().font_semibold().child(t.name.clone()))
                            .when(!self.opened.is_empty(), |d| {
                                d.child(Button::new("close-groups").small().ghost().label("Close groups").on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.opened.clear();
                                        cx.notify();
                                    },
                                )))
                            })
                            .when_some(t.completed, |d, w| {
                                d.child(
                                    div()
                                        .px_2()
                                        .py_0p5()
                                        .rounded_md()
                                        .bg(cx.theme().muted)
                                        .text_sm()
                                        .child(format!("Completed {}", w.date)),
                                )
                            })
                            .child(match t.completed {
                                None => Button::new("complete")
                                    .small()
                                    .outline()
                                    .label("Complete…")
                                    .on_click(cx.listener(|this, _, window, cx| this.ask(Ask::Complete, window, cx))),
                                Some(_) => Button::new("reopen")
                                    .small()
                                    .outline()
                                    .label("Reopen…")
                                    .on_click(cx.listener(|this, _, window, cx| this.ask(Ask::Reopen, window, cx))),
                            })
                            .child(
                                Button::new("export-graph")
                                    .small()
                                    .outline()
                                    .label("Export graph")
                                    .on_click(cx.listener(move |this, _, window, cx| this.export_graphs(Some(id), window, cx))),
                            ),
                    )
                    .child(header),
            )
            .child(
                div().id("graph").flex_1().min_h_0().overflow_scrollbar().child(
                    div()
                        .p_4()
                        .w(px(width + 32.))
                        .child(div().flex().pb_3().children(headings))
                        .child(div().relative().w(px(width)).h(px(height)).child(edges).children(boxes)),
                ),
            )
            .into_any_element()
    }

    fn card(&self, t: &Track, n: &Node, c: &Card, cx: &Context<Self>) -> AnyElement {
        let on = self.node.is_some_and(|id| c.nodes.contains(&id));
        let gone = c.nodes.iter().all(|id| t.node(*id).is_some_and(|n| !n.active()));
        let several = c.nodes.len() > 1;
        // What it has that its source didn't: the source's own is a click away.
        let own: Vec<_> = n.exposures().into_iter().filter(|x| !x.inherited).collect();
        let state = match (several, n.count(), n.class) {
            (true, ..) => format!("{} to {}", n.code, t.node(c.nodes[c.nodes.len() - 1]).map_or("", |n| &n.code)),
            (_, Some(count), Class::Vessel) => format!("{count} remaining"),
            (_, Some(0), Class::Sample) => "used up".into(),
            (_, Some(count), Class::Sample) => format!("{count} organoid{}", if count == 1 { "" } else { "s" }),
            _ => {
                n.spots().iter().map(|(_, s)| s.active() as usize).sum::<usize>().to_string()
                    + &format!(" of {} wells in use", n.spots().len())
            }
        };
        let state = if several || n.count().is_some() || n.spots().len() > 1 { state } else { String::new() };
        let title = if several { format!("{} × {}", c.nodes.len(), n.kind_name) } else { n.code.clone() };
        let name = if several {
            String::new()
        } else if n.label.is_empty() {
            n.kind_name.clone()
        } else {
            n.label.clone()
        };
        let (track, node, group) = (t.id, c.nodes[0], c.group.clone());
        let conditions = if several { String::new() } else { in_short(&own) };
        div()
            .id(SharedString::from(format!("node-{}", c.nodes[0])))
            .size_full()
            .p_2()
            .rounded_lg()
            .border_1()
            .cursor_pointer()
            .overflow_hidden()
            .border_color(if on { rgb(look::TEAL).into() } else { cx.theme().border })
            .bg(if on { rgb(look::TEAL_PALE).into() } else { cx.theme().background })
            .when(gone, |d| d.bg(rgb(0xF6F7F8)).text_color(cx.theme().muted_foreground))
            .hover(|s| s.border_color(rgb(look::TEAL)))
            .flex()
            .gap_2()
            .items_center()
            .child(self.picture(t, n, 46.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_semibold().truncate().child(title))
                    .child(div().text_xs().truncate().child(name))
                    .child(div().text_xs().truncate().child(state))
                    .child(div().text_xs().text_color(rgb(look::TEAL)).line_clamp(2).text_ellipsis().child(conditions)),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(g) = &group {
                    this.opened.insert(g.clone());
                }
                this.select(track, Some(node), cx)
            }))
            .into_any_element()
    }
}
