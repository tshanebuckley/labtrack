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
    ActiveTheme, Selectable, Sizable,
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

/// A box of the graph: a node, or several like samples taken together; or something of another graph.
struct Card {
    nodes: Vec<Uuid>,
    group: Option<(Uuid, String, NaiveDate)>,
    from: Vec<usize>,
    col: usize,
    y: f32,
    /// Another graph's: a run these samples went into, or a run's samples.
    other: Option<Other>,
}
struct Other {
    track: Uuid,
    title: String,
    text: String,
    /// The picture's shape.
    form: String,
    planned: bool,
}

/// Where everything goes: what came from a node is one column on, at its height.
fn place(t: &Track, runs: &[&Track], opened: &std::collections::HashSet<(Uuid, String, NaiveDate)>) -> (Vec<Card>, usize, f32) {
    // Counting something again makes another node for the same dish, under the same code. On the
    // graph they are one thing: one card showing the latest count, with the earlier ones in its
    // history, rather than a column for every time somebody looked.
    let mut root_of: HashMap<Uuid, Uuid> = HashMap::new();
    let mut newest_of: HashMap<Uuid, Uuid> = HashMap::new();
    for n in t.nodes.iter() {
        let parent = n.from.first().map(|s| s.target.node);
        let recount = parent.and_then(|p| t.node(p)).is_some_and(|p| p.code == n.code);
        let root = match (recount, parent) {
            (true, Some(p)) => root_of.get(&p).copied().unwrap_or(p),
            _ => n.id,
        };
        root_of.insert(n.id, root);
        // t.nodes is in the order things happened, so the last one seen is the latest count.
        newest_of.insert(root, n.id);
    }
    // The card for a dish is its latest count. The earlier ones are in its history, where somebody
    // looking at that dish will find them, rather than strung across the graph as a column each.
    let shown = |id: Uuid| {
        let root = root_of.get(&id).copied().unwrap_or(id);
        newest_of.get(&root).copied().unwrap_or(id)
    };
    let stands_for = shown;

    let mut children: HashMap<Option<Uuid>, Vec<&Node>> = HashMap::new();
    // (What is done, and what is planned to come of it.)
    for n in t.nodes.iter().chain(t.ahead().nodes.iter().filter(|n| t.node(n.id).is_none())) {
        // Only the latest count gets a card; the earlier ones are the same dish.
        if stands_for(n.id) != n.id {
            continue;
        }
        // Where it hangs is where the first of them hung: a later count came from the one before
        // it, and that one has no card to hang from.
        let began = root_of.get(&n.id).and_then(|r| t.node(*r)).unwrap_or(n);
        children.entry(began.from.first().map(|s| stands_for(s.target.node))).or_default().push(n);
    }
    let mut cards: Vec<Card> = vec![];
    let (mut y, mut height) = (0., 0_f32);
    // Depth first: a card's height is that of its first child, and siblings go below one another.
    type Children<'a> = HashMap<Option<Uuid>, Vec<&'a Node>>;
    /// The same for samples that are alike, and have the same made of them, on the same days.
    fn likeness(n: &Node, children: &Children) -> Option<String> {
        let mut below = vec![];
        for c in children.get(&Some(n.id)).into_iter().flatten() {
            below.push(likeness(c, children)?);
        }
        below.sort();
        (n.class == Class::Sample).then(|| format!("{} {} {} [{}]", n.kind, n.created.date, n.planned, below.join(",")))
    }
    #[allow(clippy::too_many_arguments)]
    fn put(
        // What it came from: one, or a group of like ones.
        at: &[Uuid],
        from: Option<usize>,
        col: usize,
        y: &mut f32,
        cards: &mut Vec<Card>,
        children: &Children,
        opened: &std::collections::HashSet<(Uuid, String, NaiveDate)>,
    ) {
        let mut done: Vec<Uuid> = vec![];
        let list: Vec<&Node> = match at {
            [] => children.get(&None).cloned().unwrap_or_default(),
            several => several.iter().flat_map(|a| children.get(&Some(*a)).cloned().unwrap_or_default()).collect(),
        };
        let mut first = true;
        for n in &list {
            if done.contains(&n.id) {
                continue;
            }
            if !std::mem::take(&mut first) {
                *y += CARD.1 + GAP.1;
            }
            let key = at.first().map(|a| (*a, n.kind.clone(), n.created.date));
            let like = likeness(n, children).filter(|_| !key.as_ref().is_some_and(|k| opened.contains(k)));
            let alike: Vec<Uuid> = match like {
                Some(_) => list.iter().filter(|m| likeness(m, children) == like).map(|m| m.id).collect(),
                None => vec![],
            };
            let index = cards.len();
            let (nodes, group) = if alike.len() > 2 { (alike, key) } else { (vec![n.id], None) };
            done.extend(&nodes);
            cards.push(Card { nodes: nodes.clone(), group, from: from.into_iter().collect(), col, y: *y, other: None });
            put(&nodes, Some(index), col + 1, y, cards, children, opened);
        }
    }
    put(&[], None, 0, &mut y, &mut cards, &children, opened);
    // A run's samples stand before it, by study; the runs that samples of this graph went into, after them.
    if let Some(run) = t.nodes.first().filter(|n| !n.inputs.is_empty()) {
        let mut studies: Vec<(Uuid, Vec<&labtrack_core::event::Link>)> = vec![];
        for l in &run.inputs {
            match studies.iter_mut().find(|(t, _)| *t == l.track) {
                Some((_, list)) => list.push(l),
                None => studies.push((l.track, vec![l])),
            }
        }
        cards.iter_mut().for_each(|c| c.col += 1);
        for (i, (track, links)) in studies.into_iter().enumerate() {
            let title = match links.as_slice() {
                [one] => one.code.clone(),
                l => format!("{} to {}", l[0].code, l[l.len() - 1].code.rsplit('-').next().unwrap_or_default()),
            };
            let other = Other { track, title, text: links[0].study.clone(), form: "tube".into(), planned: false };
            let y = i as f32 * (CARD.1 + GAP.1);
            cards.push(Card { nodes: links.iter().map(|l| l.node).collect(), group: None, from: vec![], col: 0, y, other: Some(other) });
            let me = cards.len() - 1;
            cards[0].from.push(me);
            height = height.max(y + CARD.1);
        }
    }
    for run in runs {
        let Some(node) = run.nodes.first() else { continue };
        let has = |c: &Card| c.other.is_none() && c.nodes.iter().any(|n| node.inputs.iter().any(|l| l.node == *n));
        let from: Vec<usize> = (0..cards.len()).filter(|i| has(&cards[*i])).collect();
        let Some(first) = from.first().map(|i| (cards[*i].col + 1, cards[*i].y)) else { continue };
        let (col, mut y) = (from.iter().map(|i| cards[*i].col + 1).max().unwrap_or(first.0), first.1);
        while let Some(c) = cards.iter().find(|c| c.col == col && (c.y - y).abs() < CARD.1 + GAP.1) {
            y = c.y + CARD.1 + GAP.1;
        }
        let other = Other { track: run.id, title: node.code.clone(), text: run.name.clone(), form: "run".into(), planned: node.planned };
        cards.push(Card { nodes: vec![node.id], group: None, from, col, y, other: Some(other) });
        height = height.max(y + CARD.1);
    }
    let cols = cards.iter().map(|c| c.col + 1).max().unwrap_or(1);
    (cards, cols, height.max(y + CARD.1))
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
        let kinds: Vec<(String, String)> = std::iter::once((String::new(), "All types".to_string()))
            .chain(self.lib.tracks.iter().map(|k| (k.id.clone(), k.name.clone())))
            .collect();
        let kind = self.graph_kind.clone().unwrap_or_default();
        let kind_name = kinds.iter().find(|k| k.0 == kind).map_or("All types", |k| &k.1).to_string();
        let me = cx.entity();
        let choose = crate::form::menu("graph-kind", &kind_name, kinds, move |id, _, cx| {
            me.update(cx, |this, cx| this.show_graph_kind(Some(id).filter(|i| !i.is_empty()), cx))
        });
        let of_kind = |t: &&Track| self.graph_kind.as_ref().is_none_or(|k| *k == t.kind);
        let about = |t: &Track| t.about.values().map(|a| a.text.clone()).collect::<Vec<_>>().join(", ");
        let plans = |t: &Track| if t.plans.is_empty() { String::new() } else { format!("{} planned", t.plans.len()) };
        let words: Vec<&str> = find.split_whitespace().collect();
        let done = self.studies == Studies::Completed;
        let (shown, others): (Vec<&Track>, Vec<&Track>) = self
            .store
            .tracks()
            .iter()
            .filter(of_kind)
            .filter(|t| labtrack_core::report::is_about(t, &words))
            .partition(|t| t.completed.is_some() == done);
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
                    (_, 0) if t.nodes.first().is_some_and(|n| !n.inputs.is_empty()) => {
                        let n = &t.nodes[0];
                        format!("{} samples", n.inputs.len())
                    }
                    (_, 0) => "nothing in culture".into(),
                    (_, n) => format!("{n} in culture"),
                };
                let dates = match t.completed {
                    Some(w) => format!("{} to {} {}", t.started, w.date, t.by),
                    None => match t.nodes.first().filter(|n| n.planned) {
                        Some(n) => format!("Planned for {} {}", n.created.date, t.by),
                        None => format!("Started {} {}", t.started, t.by),
                    },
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
                    .child(
                        faint(cx)
                            .child([about(t), growing, plans(t)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")),
                    )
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
                    .child(choose)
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
        // The runs samples of this graph went into, or are planned for.
        let mut runs: Vec<&Track> = t.ahead().nodes.iter().flat_map(|n| self.store.runs_of(n.id)).collect();
        runs.sort_by_key(|r| r.id);
        runs.dedup_by_key(|r| r.id);
        let (cards, cols, height) = place(t, &runs, &self.opened);
        let filter = self.filter.read(t.id, cx);
        let found = filter.as_ref().ok().filter(|f| !f.is_empty()).map(|f| {
            // What is planned is looked through as well.
            let mut all = labtrack_core::query::find(&self.store, f).unwrap_or_default();
            let ahead = labtrack_core::query::Filter { status: labtrack_core::query::Status::Planned, ..f.clone() };
            let counts = labtrack_core::query::count(&all);
            all.extend(labtrack_core::query::find(&self.store, &ahead).unwrap_or_default());
            (all.into_iter().map(|f| f.node).collect::<std::collections::HashSet<Uuid>>(), counts)
        });
        let x = |col: usize| col as f32 * (CARD.0 + GAP.0);
        let width = x(cols) - GAP.0;

        let planned = |c: &Card| match &c.other {
            Some(o) => o.planned,
            None => t.node(c.nodes[0]).is_none_or(|n| n.planned),
        };
        let lines: Vec<(Point<f32>, Point<f32>, bool)> = cards
            .iter()
            .flat_map(|c| {
                let line = |i: &usize| {
                    let from = &cards[*i];
                    (point(x(from.col) + CARD.0, from.y + CARD.1 / 2.), point(x(c.col), c.y + CARD.1 / 2.), planned(c))
                };
                c.from.iter().map(line).collect::<Vec<_>>()
            })
            .collect();
        let edges = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                for (a, b, planned) in &lines {
                    let at = |p: Point<f32>| bounds.origin + point(px(p.x), px(p.y));
                    let mid = (a.x + b.x) / 2.;
                    let mut line = PathBuilder::stroke(px(1.5));
                    if *planned {
                        line = line.dash_array(&[px(5.), px(4.)]);
                    }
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
            let here: Vec<&Node> = cards.iter().filter(|k| k.col == c).filter_map(|k| t.node_or_planned(k.nodes[0])).collect();
            let other = cards.iter().any(|k| k.col == c && k.other.is_some());
            let name = if other && here.is_empty() {
                if c == 0 { "Samples" } else { "Runs" }
            } else if t.nodes.first().is_some_and(|n| !n.inputs.is_empty()) {
                "Run"
            } else if c == 0 {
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
                let faded = found.as_ref().is_some_and(|(all, _)| c.other.is_some() || !c.nodes.iter().any(|n| all.contains(n)));
                let card = div().when(faded, |d| d.opacity(0.25)).absolute().left(px(x(c.col))).top(px(c.y)).w(px(CARD.0)).h(px(CARD.1));
                if let Some(o) = &c.other {
                    return Some(card.child(self.other_card(o, c.nodes[0], cx)));
                }
                let matched = found.as_ref().map(|(all, _)| c.nodes.iter().filter(|n| all.contains(n)).count());
                Some(card.child(self.card(t, t.node_or_planned(c.nodes[0])?, c, matched, cx)))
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
        let newer = self.lib.track(&t.kind).map(|k| k.version).filter(|v| *v > t.template && t.completed.is_none());
        let lost = t.plans.iter().filter(|p| p.problem.is_some()).count();
        // Who has it, so a person sees it before they are refused rather than after.
        let mine = crate::settings::computer_name(&self.store);
        let now = self.store.now().fixed_offset();
        let held = self.holder.clone().filter(|l| l.track == t.id && l.live(now)).map(|l| {
            let until = l.until.with_timezone(&chrono::Local).format("%H:%M");
            let (words, colour) = match l.computer == mine {
                true => (format!("Yours until {until}"), cx.theme().muted_foreground),
                false => (format!("{} has this until {until}", l.holder), rgb(0x9B1C1C).into()),
            };
            div().text_sm().min_w_0().truncate().text_color(colour).child(words)
        });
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
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_baseline()
                                    .gap_3()
                                    // The name keeps its room; it is what the person came to read.
                                    .child(div().flex_none().text_xl().font_semibold().child(t.name.clone()))
                                    .children(held),
                            )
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
                            .when_some(newer, |d, v| {
                                d.child(
                                    Button::new("retemplate")
                                        .small()
                                        .outline()
                                        .label(format!("Update to template v{v}…"))
                                        .on_click(cx.listener(move |this, _, window, cx| this.ask(Ask::Retemplate(v), window, cx))),
                                )
                            })
                            .child(Button::new("filter").small().outline().label("Filter").selected(self.filter.open).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.filter.toggle(window, cx);
                                    cx.notify();
                                }),
                            ))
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
                            )
                            // Only while there is something of this session's to take back, so the
                            // button is never there to be refused.
                            .when(self.store.last_of_mine().is_some(), |d| {
                                d.child(
                                    Button::new("take-back")
                                        .small()
                                        .ghost()
                                        .label("Undo")
                                        .on_click(cx.listener(|this, _, window, cx| this.take_back(&crate::TakeBack, window, cx))),
                                )
                            }),
                    )
                    .child(header)
                    .children(self.share_bar(t, cx))
                    .when(lost > 0, |d| {
                        d.child(div().px_3().py_1().rounded_md().bg(rgb(0xFFF4E0)).text_sm().child(format!(
                            "{lost} planned step{} no longer fit{} what was done: select what it is about to see why.",
                            if lost == 1 { "" } else { "s" },
                            if lost == 1 { "s" } else { "" }
                        )))
                    })
                    .when(self.filter.open, |d| d.child(self.filter_bar(id, filter.err(), found.map(|f| f.1), cx))),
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

    /// Something of another graph, to go to.
    fn other_card(&self, o: &Other, node: Uuid, cx: &Context<Self>) -> AnyElement {
        let track = o.track;
        div()
            .id(SharedString::from(format!("other-{node}")))
            .test_support()
            .size_full()
            .p_2()
            .rounded_lg()
            .border_1()
            .when(o.planned, |d| d.border_dashed())
            .border_color(rgb(0x9FB3C8))
            .bg(rgb(0xF4F8FC))
            .cursor_pointer()
            .overflow_hidden()
            .hover(|s| s.border_color(rgb(look::TEAL)))
            .flex()
            .gap_2()
            .items_center()
            .child(look::sample(&o.form, 0, false, 46.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_sm().font_semibold().truncate().child(o.title.clone()))
                    .child(div().text_xs().line_clamp(2).text_ellipsis().child(o.text.clone()))
                    .child(faint(cx).child(if o.planned { "Planned" } else { "" })),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.show_kind(track);
                this.select(track, Some(node), cx)
            }))
            .into_any_element()
    }

    /// `matched`: how many of it the filter found.
    fn card(&self, t: &Track, n: &Node, c: &Card, matched: Option<usize>, cx: &Context<Self>) -> AnyElement {
        let on = self.node.is_some_and(|id| c.nodes.contains(&id));
        let gone = c.nodes.iter().all(|id| t.node(*id).is_some_and(|n| !n.active()));
        let due = t.plan_of(n.id).map(|p| p.due).or(n.planned.then_some(n.created));
        let several = c.nodes.len() > 1;
        // What it has that its source didn't: the source's own is a click away.
        let own: Vec<_> = n.exposures().into_iter().filter(|x| !x.inherited).collect();
        let state = match (several, n.count(), n.class) {
            (true, ..) => format!("{} to {}", n.code, t.node_or_planned(c.nodes[c.nodes.len() - 1]).map_or("", |n| &n.code)),
            (_, Some(count), Class::Vessel) => format!("{count} remaining"),
            (_, Some(0), Class::Sample) => "used up".into(),
            (_, Some(count), Class::Sample) => format!("{count} organoid{}", if count == 1 { "" } else { "s" }),
            _ => {
                n.spots().iter().map(|(_, s)| s.active() as usize).sum::<usize>().to_string()
                    + &format!(" of {} wells in use", n.spots().len())
            }
        };
        let state = if several || n.count().is_some() || n.spots().len() > 1 { state } else { String::new() };
        let state = match due {
            Some(d) => format!("Planned {}", d.date.format("%m-%d")),
            None => state,
        };
        let state = match matched.filter(|m| several && *m > 0 && *m < c.nodes.len()) {
            Some(m) => format!("{m} of them found"),
            None => state,
        };
        let title = if several { format!("{} × {}", c.nodes.len(), n.kind_name) } else { n.code.clone() };
        let name = if several {
            String::new()
        } else if n.label.is_empty() {
            n.kind_name.clone()
        } else {
            n.label.clone()
        };
        let (track, node, group) = (t.id, c.nodes[0], c.group.clone());
        // What is planned for it, by the graph as it will be.
        let next: Vec<String> = match (several, n.planned) {
            (false, false) => {
                t.ahead().node(n.id).into_iter().flat_map(|a| a.exposures()).filter(|x| x.planned).map(|x| x.name.clone()).collect()
            }
            _ => vec![],
        };
        let mut conditions = if several { String::new() } else { in_short(&own) };
        if !next.is_empty() {
            conditions =
                [conditions, format!("Planned: {}", next.join(", "))].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; ");
        }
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
            .when(n.planned, |d| d.border_dashed().when(!on, |d| d.border_color(rgb(0x8FA3B5))))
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
