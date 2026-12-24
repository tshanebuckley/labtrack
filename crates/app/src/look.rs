//! Colors and small drawings, after the paper worksheets: teal and blue dishes, peach organoids,
//! lilac sections.

#[allow(unused_imports)]
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{ActiveTheme, Theme, ThemeMode};
use gpui_kit::*;
use labtrack_core::library::Form;

pub const TEAL: u32 = 0x0F8E92;
pub const TEAL_PALE: u32 = 0xE3F3F3;
const RIM: u32 = 0xA9BFD6;
const MEDIUM: u32 = 0xDCE6F1;
const ORGANOID: u32 = 0xF6BFAE;
const ORGANOID_RIM: u32 = 0xD98C77;
const TISSUE: u32 = 0xCDBCE0;
const TISSUE_RIM: u32 = 0xA68CC4;
const GREY: u32 = 0xD5DADF;

/// Colors that tell groups of wells apart (told apart by the common kinds of color blindness too).
pub const GROUPS: [u32; 8] = [0xA9CDEB, 0xF3C38B, 0xA8D8BE, 0xE6B3D1, 0xF1E08F, 0xC3B7E6, 0xEDA79C, 0xB9C4CC];

pub fn theme(cx: &mut App) {
    Theme::change(ThemeMode::Light, None, cx);
    Theme::update(cx, |t| {
        t.font_size = px(14.);
        t.primary = rgb(TEAL).into();
        t.primary_hover = rgb(0x0C7B7F).into();
        t.primary_active = rgb(0x0A686B).into();
        t.button_primary = rgb(TEAL).into();
        t.button_primary_hover = rgb(0x0C7B7F).into();
        t.button_primary_active = rgb(0x0A686B).into();
        t.ring = rgb(TEAL).into();
        t.sidebar = rgb(0xF5F8FA).into();
    });
}

/// Small grey text.
pub fn faint(cx: &App) -> Div {
    div().text_xs().text_color(cx.theme().muted_foreground)
}

/// A field with its name above.
pub fn labelled(label: impl Into<SharedString>, field: impl IntoElement, cx: &App) -> Div {
    div().flex().flex_col().gap_1().min_w_0().child(faint(cx).child(label.into())).child(field)
}

fn dot(x: f32, y: f32, d: f32, fill: u32, rim: u32) -> Div {
    div().absolute().left(px(x - d / 2.)).top(px(y - d / 2.)).size(px(d)).rounded_full().bg(rgb(fill)).border_1().border_color(rgb(rim))
}

fn organoids(count: Option<u32>, side: f32) -> Vec<Div> {
    const AT: [(f32, f32, f32); 9] = [
        (0.5, 0.3, 0.2),
        (0.28, 0.45, 0.17),
        (0.7, 0.42, 0.15),
        (0.42, 0.7, 0.16),
        (0.62, 0.65, 0.18),
        (0.5, 0.5, 0.12),
        (0.3, 0.62, 0.1),
        (0.63, 0.24, 0.1),
        (0.77, 0.58, 0.1),
    ];
    AT.iter().take(count.unwrap_or(0) as usize).map(|(x, y, d)| dot(x * side, y * side, d * side, ORGANOID, ORGANOID_RIM)).collect()
}

/// A vessel, about `side` wide. The first of a graph has the worksheet's teal rim.
pub fn vessel(form: Form, count: Option<u32>, source: bool, gone: bool, side: f32) -> Div {
    let rim = rgb(if gone {
        GREY
    } else if source {
        TEAL
    } else {
        RIM
    });
    let fill = rgb(if gone { 0xF3F5F7 } else { MEDIUM });
    let count = if gone { None } else { count };
    let base = div().relative().flex_none().size(px(side));
    match form {
        Form::Dish => base.rounded_full().border_3().border_color(rim).bg(fill).children(organoids(count, side - 6.)),
        Form::Flask => {
            base.child(div().absolute().left(px(side * 0.36)).top_0().w(px(side * 0.28)).h(px(side * 0.2)).rounded_sm().bg(rim)).child(
                div()
                    .absolute()
                    .left(px(side * 0.12))
                    .top(px(side * 0.2))
                    .w(px(side * 0.76))
                    .h(px(side * 0.78))
                    .rounded_lg()
                    .border_2()
                    .border_color(rim)
                    .bg(fill),
            )
        }
        Form::Plate => base.pt(px(side * 0.14)).child(
            div()
                .w(px(side))
                .h(px(side * 0.72))
                .rounded_md()
                .border_2()
                .border_color(rim)
                .bg(fill)
                .p(px(3.))
                .flex()
                .flex_col()
                .justify_between()
                .children((0..2).map(|_| {
                    let well = |_| div().size(px(side * 0.2)).rounded_full().bg(rgb(0xFFFFFF)).border_1().border_color(rim);
                    div().flex().justify_between().children((0..3).map(well))
                })),
        ),
    }
}

/// A sample: tube, block, slide, coverslip or image; `stained`: how many parts of it are.
pub fn sample(form: &str, stained: usize, gone: bool, side: f32) -> Div {
    let base = div().relative().flex_none().size(px(side)).flex().items_center().justify_center();
    let (organoid, organoid_rim) = if gone { (GREY, 0xBCC3CA) } else { (ORGANOID, ORGANOID_RIM) };
    let (tissue, tissue_rim) = if gone { (GREY, 0xBCC3CA) } else { (TISSUE, TISSUE_RIM) };
    let blob = |fill, rim| div().w(px(side * 0.17)).h(px(side * 0.22)).rounded_full().bg(rgb(fill)).border_1().border_color(rgb(rim));
    let regions: Vec<Div> = match stained > 0 && !gone {
        true => [(0xA9DDB6, 0x5BA772), (0xF2A7A0, 0xCB6A60), (0xB9BDF0, 0x7E84CF)]
            .into_iter()
            .cycle()
            .take(stained)
            .map(|(a, b)| blob(a, b))
            .collect(),
        false => (0..3).map(|_| blob(tissue, tissue_rim)).collect(),
    };
    match form {
        "slide" => base.child(
            div()
                .w(px(side))
                .h(px(side * 0.4))
                .rounded_sm()
                .border_1()
                .border_color(rgb(RIM))
                .bg(rgb(0xEDF4FB))
                .flex()
                .items_center()
                .overflow_hidden()
                .child(div().w(px(side * 0.22)).h_full().bg(rgb(GREY)))
                .child(div().flex_1().flex().justify_around().items_center().children(regions)),
        ),
        "coverslip" => base.child(
            div()
                .size(px(side * 0.62))
                .rounded_full()
                .border_1()
                .border_color(rgb(RIM))
                .bg(rgb(0xEDF4FB))
                .flex()
                .items_center()
                .justify_center()
                .children(regions.into_iter().take(1)),
        ),
        "block" => base.child(
            div()
                .size(px(side * 0.7))
                .rounded_md()
                .border_1()
                .border_color(rgb(RIM))
                .bg(rgb(0xF4F7FA))
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(side * 0.3)).rounded_full().bg(rgb(organoid)).border_1().border_color(rgb(organoid_rim))),
        ),
        "run" => base.child(
            div()
                .w(px(side * 0.86))
                .h(px(side * 0.6))
                .rounded_sm()
                .border_1()
                .border_color(rgb(RIM))
                .bg(rgb(0xF4F7FA))
                .p(px(3.))
                .flex()
                .flex_col()
                .justify_between()
                .children((0..3).map(|r| {
                    let well = |c: usize| {
                        let fill = if gone || (r + c) % 3 == 2 { 0xFFFFFF } else { [0xA9DDB6, 0x7FE0A0][(r + c) % 2] };
                        div().size(px(side * 0.13)).rounded_full().border_1().border_color(rgb(RIM)).bg(rgb(fill))
                    };
                    div().flex().justify_between().children((0..4).map(well))
                })),
        ),
        "image" => base.child(
            div()
                .w(px(side * 0.8))
                .h(px(side * 0.6))
                .rounded_sm()
                .bg(rgb(if gone { GREY } else { 0x2F3A46 }))
                .flex()
                .items_center()
                .justify_center()
                .child(div().size(px(side * 0.24)).rounded_full().bg(rgb(0x7FE0A0))),
        ),
        _ => base
            .flex_col()
            .child(div().w(px(side * 0.42)).h(px(side * 0.14)).rounded_sm().bg(rgb(GREY)).border_1().border_color(rgb(RIM)))
            .child(
                div()
                    .w(px(side * 0.36))
                    .h(px(side * 0.76))
                    .rounded_b(px(side * 0.18))
                    .border_1()
                    .border_color(rgb(RIM))
                    .bg(rgb(0xF8FAFC))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .overflow_hidden()
                    .child(div().w_full().h(px(side * 0.5)).bg(rgb(organoid)).rounded_b(px(side * 0.16))),
            ),
    }
}
