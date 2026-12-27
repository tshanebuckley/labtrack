//! The panel on the right: the selected vessel or sample, what can be done with it, what it was
//! exposed to and when, and its history.

use crate::look::{self, faint};
use crate::sheet::Ask;
use crate::shell::{Screen, Shell};
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Disableable, Sizable,
    button::{Button, ButtonVariants},
    scroll::ScrollableElement,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::event::{Action, Class, Target, When};
use labtrack_core::report::{row, says};
use labtrack_core::state::{Body, Exposure};
use std::collections::HashMap;

impl Shell {
    pub fn detail(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let panel = div().w(px(348.)).flex_none().h_full().border_l_1().border_color(cx.theme().border).bg(cx.theme().sidebar);
        let Some((t, n)) = self.selected() else {
            return panel.p_4().child(faint(cx).child("Select a vessel or sample to see it here.")).into_any_element();
        };
        let targets = self.targets();
        let plate = matches!(n.body, Body::Wells(_));
        let vessel = n.class == Class::Vessel;
        let sample = self.lib.sample(&n.kind);
        let ready = !targets.is_empty();
        let from = if vessel { "vessel" } else { &n.kind };
        // (`t` is the graph as it will be, where what is selected is only planned.)
        let real = self.store.track(t.id).unwrap_or(t);
        let choices = self.lib.template(&t.kind, t.template).map(|k| k.samples_from(from)).unwrap_or_default();
        let run = !n.inputs.is_empty();
        let line = |name: &str, v: String| {
            (!v.is_empty()).then(|| {
                div()
                    .flex()
                    .gap_2()
                    .text_sm()
                    .child(div().w(px(92.)).flex_none().text_color(cx.theme().muted_foreground).child(name.to_string()))
                    .child(div().flex_1().min_w_0().child(v))
            })
        };
        let now = When::now();
        let today = now.date;
        let open = t.completed.is_none();
        let r = row(t, n);
        let count = n.count().map(|c| {
            let placed: Option<u32> = n.spots().iter().map(|(_, s)| s.placed).sum();
            format!("{c} of {}", placed.unwrap_or(c))
        });
        let ended = n.spots().iter().filter_map(|(_, s)| s.ended.clone()).max_by_key(|e| e.when).filter(|_| !n.active());
        let parents: Vec<_> = n.from.iter().map(|s| (s.target.node, t.code(&s.target))).collect();

        // Exposures: of the chosen wells, or of the whole.
        let shown: Vec<&Exposure> = match plate && ready {
            true => {
                let mut seen = vec![];
                targets.iter().filter_map(|x| t.spot(x)).flat_map(|s| &s.exposures).for_each(|x| {
                    if !seen.iter().any(|y: &&Exposure| y.event == x.event) {
                        seen.push(x);
                    }
                });
                seen
            }
            false => n.exposures(),
        };
        let mut on_wells: HashMap<_, Vec<String>> = HashMap::new();
        for (w, s) in n.spots() {
            for x in &s.exposures {
                on_wells.entry(x.event).or_default().extend(w.map(String::from));
            }
        }
        let all_wells = n.spots().len();
        let exposures = shown.iter().map(|x| {
            let days = match x.until {
                None if vessel && n.active() => format!("{} · {} so far", x.from, now.span_since(x.from)),
                None => x.from.to_string(),
                Some(u) => format!("{} to {} ({})", x.from, u, u.span_since(x.from)),
            };
            let wells =
                on_wells.get(&x.event).filter(|w| plate && w.len() < all_wells).map(|w| labtrack_core::wells::short(w)).unwrap_or_default();
            let event = x.event;
            div()
                .py_1p5()
                .border_b_1()
                .border_color(cx.theme().border)
                .flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div().text_sm().when(x.until.is_some(), |d| d.text_color(cx.theme().muted_foreground)).child(x.detail.clone()),
                        )
                        .child(faint(cx).child([days, wells].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "))),
                )
                .when(vessel && ready && open && !n.planned && x.until.is_none(), |d| {
                    d.child(
                        Button::new(SharedString::from(format!("withdraw-{event}")))
                            .ghost()
                            .xsmall()
                            .label("Withdraw")
                            .on_click(cx.listener(move |this, _, window, cx| this.ask(Ask::Withdraw(event), window, cx))),
                    )
                })
        });
        let exposures: Vec<Div> = exposures.collect();

        let act = |id: &'static str, label: &str, on: bool, ask: fn(&Shell) -> Ask| {
            Button::new(id).small().outline().label(label.to_string()).disabled(!on).on_click(cx.listener(move |this, _, window, cx| {
                let ask = ask(this);
                this.ask(ask, window, cx)
            }))
        };
        let mut actions = div().flex().flex_wrap().gap_2();
        if vessel {
            actions = actions.child(act("do-apply", "Apply condition", ready && open, |_| Ask::Apply)).child(act(
                "do-passage",
                "Passage",
                ready && open,
                |_| Ask::Passage,
            ));
        }
        if sample.is_some_and(|s| s.seeds) {
            actions = actions.child(act("do-passage", "Thaw", ready && open, |_| Ask::Passage));
        }
        if !choices.is_empty() {
            actions = actions
                .child(act("do-take", if vessel { "Fix / take sample" } else { "Embed / section" }, ready && open, |_| Ask::Take(None)));
        }
        if sample.is_some_and(|s| s.stain.is_some()) {
            actions =
                actions.child(act("do-stain", "Stain", ready && open, |this| Ask::Stain(this.track.zip(this.node).into_iter().collect())));
        }
        if run && n.planned {
            actions = actions.child(act("do-run", "Record the run", true, |_| Ask::RunDone));
        }
        let into: Vec<(String, String)> = match n.active() {
            true => self.lib.tracks.iter().filter(|k| k.inputs.contains(&n.kind)).map(|k| (k.id.clone(), k.name.clone())).collect(),
            false => vec![],
        };
        for (kind, name) in into {
            let node = n.id;
            actions = actions.child(
                Button::new(SharedString::from(format!("do-run-{kind}")))
                    .small()
                    .outline()
                    .label(format!("New {name} run"))
                    .on_click(cx.listener(move |this, _, window, cx| this.ask(Ask::Run(kind.clone(), vec![node]), window, cx))),
            );
        }
        if self.has_label(n) && !n.planned {
            let one = (t.id, n.id);
            actions = actions.child(
                Button::new("do-label")
                    .small()
                    .outline()
                    .label("Label")
                    .on_click(cx.listener(move |this, _, window, cx| this.labels(&[one], window, cx))),
            );
        }
        if !n.planned && targets.len() == 1 && t.spot(&targets[0]).is_some_and(|s| s.count.is_some()) {
            actions = actions.child(act("do-count", "Count again", open, |_| Ask::Count));
        }
        // Only for a step that measures something: the rest have an initial phase and nothing else.
        if !n.planned && targets.len() == 1 && sample.is_some_and(|s| !s.data.is_empty()) {
            let label = if n.data.is_empty() { "Record readings" } else { "Edit readings" };
            actions = actions.child(act("do-record", label, open, |_| Ask::Record));
        }
        if sample.is_none_or(|s| s.stored) && !n.planned {
            actions = actions.child(act("do-store", "Store", n.active(), |_| Ask::Store));
        }
        if !n.planned {
            actions =
                actions.child(act("do-note", "Note", true, |_| Ask::Note)).child(act("do-discard", "Discard", ready, |_| Ask::Discard));
        }
        if self.screen != Screen::Tracking {
            let (track, node) = (t.id, n.id);
            actions = actions.child(Button::new("show-in-graph").small().outline().label("Show in its graph").on_click(cx.listener(
                move |this, _, _, cx| {
                    this.screen = Screen::Tracking;
                    this.show_kind(track);
                    this.select(track, Some(node), cx);
                },
            )));
        }
        let plans: Vec<Div> = real
            .plans_about(n.id)
            .into_iter()
            .map(|p| {
                let (event, problem) = (p.event, p.problem.clone());
                let text = real.events.iter().find(|e| e.id == event).map(|e| says(real, e)).unwrap_or_default();
                div()
                    .py_1p5()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_sm().child(text))
                    .when(!p.note.is_empty(), |d| d.child(div().text_sm().italic().child(p.note.clone())))
                    .when_some(problem, |d, e| {
                        d.child(div().text_xs().text_color(rgb(0x9B1C1C)).child(format!("It no longer fits what was done: {e}")))
                    })
                    .child(self.plan_buttons(event, cx))
            })
            .collect();
        // What went into a run, and the runs this went into.
        let linked: Vec<_> = n
            .inputs
            .iter()
            .map(|l| (l.track, l.node, format!("{} · {}", l.code, l.study)))
            .chain(self.store.runs_of(n.id).into_iter().filter_map(|r| {
                let run = r.nodes.first()?;
                Some((r.id, run.id, format!("{}{} · {}", run.code, if run.planned { " (planned)" } else { "" }, r.name)))
            }))
            .collect();

        let mut history = real.history(n.id);
        history.retain(|e| !real.plans.iter().any(|p| p.event == e.id)); // (they are above)
        history.reverse();
        let more = history.len().saturating_sub(6);
        if !self.all_history {
            history.truncate(6);
        }
        let node = n.id;
        let track = t.id;
        let history: Vec<Div> = history
            .into_iter()
            .map(|e| {
                let fix = t.voided.get(&e.id).and_then(|c| t.events.iter().find(|x| x.id == *c));
                let id = e.id;
                div()
                    .py_1p5()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(div().flex().items_center().child(faint(cx).flex_1().child(format!("{}  {}", e.when(), e.by))).when(
                        fix.is_none() && !matches!(e.action, Action::TrackStarted { .. }),
                        |d| {
                            d.child(
                                Button::new(SharedString::from(format!("void-{id}")))
                                    .ghost()
                                    .xsmall()
                                    .label("Correct")
                                    .on_click(cx.listener(move |this, _, window, cx| this.ask(Ask::Void(id), window, cx))),
                            )
                        },
                    ))
                    .child(
                        div().text_sm().when(fix.is_some(), |d| d.line_through().text_color(cx.theme().muted_foreground)).child(says(t, e)),
                    )
                    .when(!e.note.is_empty(), |d| d.child(div().text_sm().italic().child(e.note.clone())))
                    .when_some(fix, |d, c| d.child(faint(cx).child(format!("Taken back {} {}: {}", c.when(), c.by, c.note))))
            })
            .collect();
        let heading = |text: &str| div().pt_2().font_semibold().text_sm().child(text.to_string());

        let content = div()
            .p_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().gap_3().items_center().child(self.picture(t, n, 48.)).child(
                div().min_w_0().child(div().text_lg().font_bold().child(n.code.clone())).child(
                    div().text_sm().child(
                        [n.kind_name.clone(), n.label.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · "),
                    ),
                ),
            ))
            .when_some(ended, |d, e| {
                d.child(div().px_2().py_1().rounded_md().bg(cx.theme().muted).text_sm().child(format!(
                    "{} on {}",
                    if e.discarded { "Discarded" } else { "Used up" },
                    e.when
                )))
            })
            .children(line("Remaining", count.unwrap_or_default()))
            .children(line(
                "Day today",
                if vessel && n.active() { t.age(today).map(|a| a.to_string()).unwrap_or_default() } else { String::new() },
            ))
            .children(line("Age", if vessel { String::new() } else { r.age.map(|a| format!("day {a}")).unwrap_or_default() }))
            .children(line("Fixed", r.fixed.map(|f| f.to_string()).unwrap_or_default()))
            .children(line(if n.planned { "Planned for" } else { "Made" }, format!("{}, {}", n.created, n.by)))
            .children(line("Passage", n.passage.map(|p| p.to_string()).unwrap_or_default()))
            .children(line(
                "Stored in",
                n.place.as_ref().map_or(n.location.clone(), |p| {
                    [p.text(), p.unit_name.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
                }),
            ))
            .when_some(t.completed, |d, w| d.child(faint(cx).child(format!("This study was completed on {w}. Reopen it to record more."))))
            .children(line("Details", n.detail.clone()))
            // The step's own data fields give these their labels and units; an unmeasured sample shows no row.
            .children(line(
                "Readings",
                self.lib
                    .sample_version(&n.kind, n.version)
                    .filter(|s| !s.data.is_empty())
                    .map(|s| labtrack_core::condition::render_fields(&s.data, &n.data, &self.lib))
                    .unwrap_or_default(),
            ))
            .children(line("Study", if run { t.name.clone() } else { String::new() }))
            .children(line("Of", t.about.values().map(|a| a.text.clone()).collect::<Vec<_>>().join(", ")))
            .when(!parents.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_sm()
                        .child(div().w(px(92.)).flex_none().text_color(cx.theme().muted_foreground).child("From"))
                        .child(div().flex().flex_wrap().gap_1().children(parents.into_iter().map(|(id, code)| {
                            Button::new(SharedString::from(format!("from-{id}-{code}"))).xsmall().outline().label(code).on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.screen = Screen::Tracking;
                                    this.select(track, Some(id), cx)
                                }),
                            )
                        }))),
                )
            })
            .when(plate, |d| {
                let grid = matches!(self.screen, Screen::Plates);
                let chosen: Vec<String> = targets.iter().filter_map(|x| x.well.clone()).collect();
                let d = if grid { d } else { d.child(div().pt_1().child(self.well_grid(t, n, 304., cx))) };
                d.child(div().text_sm().font_semibold().text_color(rgb(look::TEAL)).child(match chosen.is_empty() {
                    true => "Choose wells on the plate to work with them".to_string(),
                    false => format!("Chosen: {}", labtrack_core::wells::short(&chosen)),
                }))
            })
            .child(div().pt_1().child(actions))
            .when(!plans.is_empty(), |d| d.child(heading("Planned")).children(plans))
            .when(!linked.is_empty(), |d| {
                d.child(heading(if run { "In this run" } else { "In runs" })).children(linked.into_iter().map(|(track, node, text)| {
                    div()
                        .id(SharedString::from(format!("linked-{node}")))
                        .text_sm()
                        .cursor_pointer()
                        .hover(|s| s.text_color(rgb(look::TEAL)))
                        .child(text)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.show_kind(track);
                            this.select(track, Some(node), cx)
                        }))
                }))
            })
            .when(!run, |d| d.child(heading(if plate && ready { "Exposed to (chosen wells)" } else { "Exposed to" })))
            .when(exposures.is_empty() && !run, |d| d.child(faint(cx).child("Nothing recorded.")))
            .children(exposures)
            .when(plate, |d| d.children(self.taken_from(t, n, &targets, cx)))
            .child(heading("History"))
            .children(history)
            .when(more > 0 && !self.all_history, |d| {
                d.child(Button::new("more-history").ghost().xsmall().label(format!("Show {more} more")).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.all_history = true;
                        cx.notify();
                    },
                )))
            })
            .when(t.nodes.first().is_some_and(|f| f.id == node) && !t.note.is_empty(), |d| {
                d.child(heading("Notes at the start")).child(div().text_sm().child(t.note.clone()))
            });
        panel.child(div().size_full().overflow_y_scrollbar().child(content)).into_any_element()
    }

    /// Record a planned step as done, or drop it.
    pub fn plan_buttons(&self, event: uuid::Uuid, cx: &Context<Self>) -> Div {
        let track = self.store.tracks().iter().find(|t| t.plans.iter().any(|p| p.event == event)).map(|t| t.id);
        let button = |id: &str, label: &str, ask: fn(uuid::Uuid) -> Ask| {
            Button::new(SharedString::from(format!("{id}-{event}"))).xsmall().outline().label(label.to_string()).on_click(cx.listener(
                move |this, _, window, cx| {
                    // (From a list of plans: of the graph the plan is in.)
                    if let Some(t) = track.filter(|t| this.track != Some(*t)) {
                        this.track = Some(t);
                        this.node = this.store.track(t).and_then(|t| t.nodes.first()).map(|n| n.id);
                    }
                    this.ask(ask(event), window, cx)
                },
            ))
        };
        div().flex().gap_2().child(button("carry-out", "Record it as done…", Ask::CarryOut)).child(button(
            "drop",
            "Drop the plan…",
            Ask::Void,
        ))
    }

    /// What was taken from the chosen wells (or the whole plate), to go to.
    fn taken_from(
        &self,
        t: &labtrack_core::state::Track,
        n: &labtrack_core::state::Node,
        chosen: &[Target],
        cx: &Context<Self>,
    ) -> Option<Div> {
        // (Wells that are used up can't be chosen as targets, but what came from them is what one looks for.)
        let wells: Vec<&String> = self.wells.iter().collect();
        let fits = |w: &Option<String>| wells.is_empty() && chosen.is_empty() || w.as_ref().is_some_and(|w| wells.contains(&w));
        let taken: Vec<_> = t.children(n.id).filter(|c| c.from.iter().any(|s| s.target.node == n.id && fits(&s.target.well))).collect();
        let track = t.id;
        (!taken.is_empty()).then(|| {
            div().child(div().pt_2().pb_1().font_semibold().text_sm().child("Taken from it")).child(
                div().flex().flex_col().gap_1().children(taken.into_iter().map(|c| {
                    let wells: Vec<String> = c.from.iter().filter_map(|s| s.target.well.clone()).collect();
                    let id = c.id;
                    let text = format!("{}  {}  {}  {}", c.code, c.kind_name, labtrack_core::wells::short(&wells), c.created.date);
                    div()
                        .id(SharedString::from(format!("taken-{id}")))
                        .text_xs()
                        .cursor_pointer()
                        .hover(|s| s.text_color(rgb(look::TEAL)))
                        .child(text)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.select(track, Some(id), cx);
                            if this.screen == Screen::Plates {
                                this.screen = Screen::Tracking;
                            }
                        }))
                })),
            )
        })
    }

    pub fn picture(&self, t: &labtrack_core::state::Track, n: &labtrack_core::state::Node, side: f32) -> Div {
        match n.class {
            Class::Vessel => look::vessel(
                self.lib.vessel(&n.kind).map(|v| v.form).unwrap_or_default(),
                n.count(),
                t.nodes.first().is_some_and(|f| f.id == n.id),
                !n.active(),
                side,
            ),
            Class::Sample => {
                let parts = n.stains().last().map_or(0, |x| labtrack_core::report::stain_regions(x).len().max(1));
                look::sample(self.lib.sample(&n.kind).map_or("tube", |s| &s.form), parts, !n.active(), side)
            }
        }
    }
}
