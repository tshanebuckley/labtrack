//! The staining worksheet: slides and coverslips to stain, and the stained ones with what is on each
//! part, where they are, and a metadata file for their images.

use crate::look::{self, faint};
use crate::sheet::{Ask, region_letter};
use crate::shell::{Shell, Stains};
#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{
    ActiveTheme, Disableable, Selectable, Sizable,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    scroll::ScrollableElement,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::condition::text;
use labtrack_core::event::Action;
use labtrack_core::report::{row, stain_regions};
use labtrack_core::share;
use labtrack_core::state::{Node, Plan, Track};
use uuid::Uuid;

impl Shell {
    /// Slides and coverslips in use, stained or not, the latest first.
    fn to_stain(&self, stained: bool) -> Vec<(&Track, &Node)> {
        let fits = |t: &Track, n: &Node| {
            n.active()
                && self.lib.sample(&n.kind).is_some_and(|s| s.stain.is_some())
                && n.stains().is_empty() != stained
                && (stained || t.ahead().node(n.id).is_none_or(|a| a.stains().is_empty()))
        };
        let mut all: Vec<_> = self.active().flat_map(|t| t.nodes.iter().filter(move |n| fits(t, n)).map(move |n| (t, n))).collect();
        all.sort_by(|a, b| (b.1.created, &a.1.code).cmp(&(a.1.created, &b.1.code)));
        all
    }

    /// Stainings planned: the plan, and the slides as they will be.
    fn planned_stains(&self) -> Vec<(&Track, &Plan, Vec<&Node>)> {
        let of = |t: &'_ Track, p: &Plan| -> Vec<Uuid> {
            match &p.step {
                Action::Applied { stain: true, targets, .. } => {
                    targets.iter().map(|x| x.node).filter(|n| t.node_or_planned(*n).is_some()).collect()
                }
                _ => vec![],
            }
        };
        let mut all: Vec<_> = self
            .active()
            .flat_map(|t| t.plans.iter().map(move |p| (t, p)))
            .map(|(t, p)| (t, p, of(t, p).into_iter().filter_map(|n| t.ahead().node(n)).collect::<Vec<_>>()))
            .filter(|(_, _, n)| !n.is_empty())
            .collect();
        all.sort_by_key(|(_, p, _)| p.due);
        all
    }

    pub fn staining(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let all = if self.stains == Stains::Planned { vec![] } else { self.to_stain(self.stains == Stains::Done) };
        let ids: Vec<(Uuid, Uuid)> = all.iter().map(|(t, n)| (t.id, n.id)).collect();
        let ticked: Vec<(Uuid, Uuid)> = ids.iter().copied().filter(|(_, n)| self.ticked.contains(n)).collect();
        let counts = (self.to_stain(false).len(), self.to_stain(true).len());
        let tab = |id: &'static str, name: String, which: Stains| {
            Button::new(id).small().label(name).selected(self.stains == which).on_click(cx.listener(move |this, _, _, cx| {
                this.stains = which;
                this.ticked.clear();
                cx.notify();
            }))
        };
        let plans = self.planned_stains();
        let tabs = div()
            .flex()
            .gap_2()
            .child(tab("to-stain", format!("To stain ({})", counts.0), Stains::ToDo))
            .child(tab("stains-planned", format!("Planned ({})", plans.iter().map(|p| p.2.len()).sum::<usize>()), Stains::Planned))
            .child(tab("stained", format!("Stained ({})", counts.1), Stains::Done));
        let none = ticked.is_empty();
        let to_label = ticked.clone();
        let label = Button::new("labels")
            .outline()
            .small()
            .label(if none { "Labels".into() } else { format!("Labels ({})", ticked.len()) })
            .disabled(none)
            .on_click(cx.listener(move |this, _, window, cx| this.labels(&to_label, window, cx)));
        let act = match self.stains != Stains::ToDo {
            false => {
                let label = if none { "Stain…".into() } else { format!("Stain {}…", ticked.len()) };
                Button::new("stain-ticked")
                    .primary()
                    .small()
                    .label(label)
                    .disabled(none)
                    .on_click(cx.listener(move |this, _, window, cx| this.ask(Ask::Stain(ticked.clone()), window, cx)))
            }
            true => {
                let label = if none { "Metadata file".into() } else { format!("Metadata file ({})", ticked.len()) };
                Button::new("metadata").primary().small().label(label).disabled(none).on_click(cx.listener(move |this, _, window, cx| {
                    let slides: Vec<(&Track, &Node)> = ticked
                        .iter()
                        .filter_map(|(t, n)| {
                            let t = this.store.track(*t)?;
                            Some((t, t.node(*n)?))
                        })
                        .collect();
                    match share::document(&slides, &this.lib) {
                        Ok(text) => this.export("metadata", &text, window, cx),
                        Err(e) => this.say(e.to_string(), window, cx),
                    }
                }))
            }
        };
        let everything = !ids.is_empty() && ids.iter().all(|(_, n)| self.ticked.contains(n));
        let every: Vec<Uuid> = ids.iter().map(|i| i.1).collect();
        let mut cards: Vec<Div> = all.iter().map(|(t, n)| self.slide_card(t, n, cx)).collect();
        let on_plans = self.stains == Stains::Planned;
        if on_plans {
            cards = plans
                .iter()
                .map(|(t, p, slides)| {
                    let head = [format!("Planned for {}", p.due), t.name.clone(), p.note.clone()];
                    let head = head.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(div().flex_1().min_w_0().text_sm().font_semibold().child(head))
                                .child(self.plan_buttons(p.event, cx)),
                        )
                        .when_some(p.problem.clone(), |d, e| d.child(div().text_sm().text_color(rgb(0x9B1C1C)).child(e)))
                        .children(slides.iter().map(|n| self.slide_card(t.ahead(), n, cx)))
                })
                .collect();
        }
        let hint = match (self.stains == Stains::Done, cards.is_empty()) {
            (false, true) if on_plans => "No staining is planned. Tick slides under To stain, press Stain… and choose Planned.",
            (false, false) if on_plans => "The sheets to stain by. Record one as done when it is: change there what was done otherwise.",
            (false, true) => "Nothing to stain. Slides show up here when a block is sectioned; coverslips when they are taken from a well.",
            (false, false) => "Tick the slides stained alike and fill in one sheet for all of them.",
            (true, true) => "Nothing stained in the active studies yet.",
            (true, false) => {
                "Put a slide's code in its images' file names (day79_SL-0004_01.tif): the metadata file then says which images each slide's details are for."
            }
        };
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
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(div().flex_1().text_xl().font_semibold().child("Staining"))
                            .when(!on_plans, |d| d.child(label).child(act)),
                    )
                    .child(div().flex().items_center().gap_4().child(tabs).when(!cards.is_empty() && !on_plans, |d| {
                        d.child(Checkbox::new("tick-all").label("All").checked(everything).on_click(cx.listener(
                            move |this, on: &bool, _, cx| {
                                this.ticked = if *on { every.iter().copied().collect() } else { Default::default() };
                                cx.notify();
                            },
                        )))
                    }))
                    .child(faint(cx).child(hint)),
            )
            .child(div().flex_1().min_h_0().overflow_y_scrollbar().child(div().p_4().flex().flex_col().gap_3().children(cards)))
            .into_any_element()
    }

    /// One slide of the worksheet: its picture, day, number per section, conditions, place, and stains.
    fn slide_card(&self, t: &Track, n: &Node, cx: &Context<Self>) -> Div {
        let (track, id, on) = (t.id, n.id, self.node == Some(n.id));
        let r = row(t, n);
        let border = cx.theme().border;
        let cell = |label: &str, v: String| {
            div()
                .px_2()
                .py_1()
                .min_w_0()
                .border_r_1()
                .border_color(border)
                .child(faint(cx).child(label.to_string()))
                .child(div().text_sm().line_clamp(3).text_ellipsis().child(v))
        };
        let facts = div()
            .flex()
            .rounded_t_md()
            .bg(cx.theme().muted)
            .border_1()
            .border_color(border)
            .child(cell("Day", r.age.map(|a| a.to_string()).unwrap_or("–".into())).w(px(54.)).flex_none())
            .child(
                cell("Per section", Some(text(&n.fields, "per_section").to_string()).filter(|s| !s.is_empty()).unwrap_or("–".into()))
                    .w(px(84.))
                    .flex_none(),
            )
            .child(cell("Conditions", r.conditions.clone()).flex_1())
            .child(cell("Stored in", r.location.clone()).w(px(150.)).flex_none().border_r_0());
        let stains = n.stains();
        let tables: Vec<Div> = stains
            .iter()
            .map(|x| {
                let regions = stain_regions(x);
                if regions.is_empty() {
                    return div().p_2().text_sm().child(x.detail.clone());
                }
                let rows =
                    [("Protein", "target"), ("Dilution", "dilution"), ("Host", "host"), ("Secondary", "secondary"), ("Color", "color")];
                let name = text(&x.record, "name");
                let lines = rows.iter().map(|(label, key)| {
                    div()
                        .flex()
                        .border_t_1()
                        .border_color(border)
                        .child(div().w(px(76.)).flex_none().px_2().py_0p5().child(faint(cx).child(*label)))
                        .children(regions.iter().map(|(_, stains)| {
                            div().flex_1().min_w_0().border_l_1().border_color(border).flex().children(stains.iter().map(|s| {
                                let v = text(s, key);
                                let v = if *key == "dilution" && !v.is_empty() { format!("1:{v}") } else { v.to_string() };
                                div().flex_1().min_w_0().px_2().py_0p5().text_xs().truncate().child(v)
                            }))
                        }))
                });
                let lines: Vec<Div> = lines.collect();
                div()
                    .border_1()
                    .border_t_0()
                    .border_color(border)
                    .child(
                        div()
                            .flex()
                            .text_xs()
                            .font_semibold()
                            .child(div().w(px(76.)).flex_none().px_2().py_0p5().child(x.from.date.format("%m-%d").to_string()))
                            .children(regions.iter().map(|(region, _)| {
                                div().flex_1().border_l_1().border_color(border).text_center().child(if region.is_empty() {
                                    name.to_string()
                                } else {
                                    region_letter(region)
                                })
                            })),
                    )
                    .children(lines)
            })
            .collect();
        div()
            .flex()
            .gap_3()
            .items_start()
            .when(!n.stains().iter().any(|x| x.planned), |d| {
                d.child(
                    Checkbox::new(SharedString::from(format!("tick-{}", n.code)))
                        .checked(self.ticked.contains(&id))
                        .accessibility_label(n.code.clone())
                        .on_click(cx.listener(move |this, on: &bool, _, cx| {
                            if *on {
                                this.ticked.insert(id);
                            } else {
                                this.ticked.remove(&id);
                            }
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .id(SharedString::from(format!("slide-{id}")))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap_3()
                    .p_2()
                    .rounded_lg()
                    .border_1()
                    .cursor_pointer()
                    .when(n.stains().iter().any(|x| x.planned), |d| d.border_dashed())
                    .border_color(if on { rgb(look::TEAL).into() } else { border })
                    .on_click(cx.listener(move |this, _, _, cx| this.select(track, Some(id), cx)))
                    .child(
                        div()
                            .w(px(104.))
                            .flex_none()
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(self.picture(t, n, 84.))
                            .child(div().text_sm().font_semibold().child(n.code.clone()))
                            .child(faint(cx).child(r.from.clone())),
                    )
                    .child(div().flex_1().min_w_0().child(facts).children(tables)),
            )
    }
}
