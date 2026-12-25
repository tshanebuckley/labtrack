//! Charts on the screen.
//!
//! A bar chart is the very SVG that *Save the figure* writes, drawn here as a picture: there is one drawing, so
//! nothing can look right on screen and come out wrong in a paper. The standard curve is drawn here instead,
//! because its slider has to be taken hold of.

use crate::look;
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::figure::{self, Drawn, Look, Panel};
use labtrack_core::plugin::{Bar, Chart};
use std::sync::Arc;

/// A millimetre, in the pixels a figure is laid out in.
const MM: f32 = 96.0 / 25.4;

/// The figure for one chart, drawn as it will be saved. The bars are owned because a condition may be shown
/// under a name a person gave it, which is not the condition's own words.
pub fn drawn(chart: &Chart, panels: Vec<(String, Vec<Bar>)>, log: bool, width_mm: Option<f64>) -> Drawn {
    let held = panels;
    let panels: Vec<Panel> = held.iter().map(|(name, bars)| Panel { name: name.clone(), bars: bars.iter().collect() }).collect();
    let mut series: Vec<&str> = panels.iter().flat_map(|p| &p.bars).map(|b| b.series.as_str()).collect();
    series.sort_unstable();
    series.dedup();
    let look = Look { log, width_mm: width_mm.unwrap_or_else(|| Look::fits(&panels, series.len())), ..Look::of(chart) };
    figure::draw(&panels, &look)
}

/// The figure, as a picture on the screen. Its id follows its bytes, so a change is drawn at once.
pub fn figure_image(drawn: &Drawn, zoom: f32) -> Div {
    let id = {
        use std::hash::{Hash as _, Hasher as _};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        drawn.svg.hash(&mut h);
        h.finish()
    };
    let image = Arc::new(Image { format: ImageFormat::Svg, bytes: drawn.svg.clone().into_bytes(), id });
    div()
        .p_2()
        .bg(rgb(0xFFFFFF))
        .rounded_lg()
        .border_1()
        .border_color(rgb(0xD9E2EC))
        .child(img(image).w(px(drawn.width_mm as f32 * MM * zoom)).h(px(drawn.height_mm as f32 * MM * zoom)))
}

fn tidy(v: f64) -> String {
    if v.abs() < 1e-9 {
        return "0".into();
    }
    let s = match v.abs() {
        x if x >= 100.0 => format!("{v:.0}"),
        x if x >= 10.0 => format!("{v:.1}"),
        x if x >= 0.01 => format!("{v:.2}"),
        _ => format!("{v:.2e}"),
    };
    // Only after a decimal point: 2160 must not become 216.
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// The standard curve: the standards as dots, the fit as a line, and the samples read off it.
pub fn curve(chart: &Chart, mark: Option<f64>, cx: &App) -> Div {
    let Some(c) = &chart.curve else { return div() };
    let (w, h) = (300.0f32, 180.0f32);
    let all: Vec<(f64, f64)> = c.points.iter().chain(c.unknowns.iter()).chain(c.fit.iter()).map(|d| (d.x, d.y)).collect();
    let bounds = |f: fn(&(f64, f64)) -> f64| {
        let vals: Vec<f64> = all.iter().map(f).collect();
        let (lo, hi) = (vals.iter().cloned().fold(f64::MAX, f64::min), vals.iter().cloned().fold(f64::MIN, f64::max));
        let (mut lo, hi) = match (hi - lo).abs() < f64::EPSILON {
            true => (lo - 0.5, hi + 0.5),
            false => (lo - (hi - lo) * 0.08, hi + (hi - lo) * 0.08),
        };
        // Nothing here is ever negative, so the axis shouldn't start below zero.
        if lo < 0.0 && vals.iter().all(|v| *v >= 0.0) {
            lo = 0.0;
        }
        (lo, hi)
    };
    let ((x0, x1), (y0, y1)) = (bounds(|p| p.0), bounds(|p| p.1));
    let px_of = move |x: f64, y: f64| (((x - x0) / (x1 - x0) * w as f64) as f32, (h - ((y - y0) / (y1 - y0) * h as f64) as f32));
    let dot = |x: f64, y: f64, fill: u32, size: f32| {
        let (l, t) = px_of(x, y);
        div()
            .absolute()
            .left(px(l - size / 2.))
            .top(px(t - size / 2.))
            .size(px(size))
            .rounded_full()
            .bg(rgb(fill))
            .border_1()
            .border_color(rgb(0x243B53))
    };
    // The fit, as short straight pieces of the curve it describes.
    let line: Vec<Div> = c
        .fit
        .windows(2)
        .map(|w| {
            let ((l1, t1), (l2, t2)) = (px_of(w[0].x, w[0].y), px_of(w[1].x, w[1].y));
            div()
                .absolute()
                .left(px(l1.min(l2)))
                .top(px(t1.min(t2)))
                .w(px((l2 - l1).abs().max(1.)))
                .h(px((t2 - t1).abs().max(1.5)))
                .bg(rgb(look::TEAL))
        })
        .collect();
    div()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(rgb(0x9FB3C8))
        .bg(rgb(0xFBFCFE))
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(SharedString::from(chart.name.clone())))
        .when(!c.fit_text.is_empty(), |d| {
            d.child(div().text_size(px(11.)).text_color(cx.theme().muted_foreground).child(SharedString::from(c.fit_text.clone())))
        })
        .child(
            div()
                .relative()
                .w(px(w))
                .h(px(h))
                .border_1()
                .border_color(rgb(0xD9E2EC))
                .children(line)
                .when_some(mark.filter(|m| *m >= x0 && *m <= x1), |d, m| {
                    let (l, _) = px_of(m, y0);
                    d.child(div().absolute().left(px(l)).top(px(0.)).w(px(1.5)).h(px(h)).bg(rgb(0xD55E00)))
                })
                .children(c.points.iter().map(|d| dot(d.x, d.y, 0xFFFFFF, 7.)))
                .children(c.unknowns.iter().map(|d| dot(d.x, d.y, look::TEAL, 7.))),
        )
        .child(
            div()
                .w(px(w))
                .flex()
                .justify_between()
                .text_size(px(10.))
                .text_color(cx.theme().muted_foreground)
                .child(SharedString::from(tidy(x0)))
                .child(SharedString::from(c.x_name.clone()))
                .child(SharedString::from(tidy(x1))),
        )
        .child(div().text_size(px(10.)).text_color(cx.theme().muted_foreground).child(SharedString::from(format!(
            "{} · {} to {} · filled dots are the samples",
            c.y_name,
            tidy(y0),
            tidy(y1)
        ))))
}

/// A graph and the panels of it that are shown, ready to be drawn.
pub type Shown<'a> = (&'a Chart, Vec<(String, Vec<Bar>)>);

/// Every graph in one lettered figure, under one caption: fold change beside the ΔΔCt it came from.
///
/// Each keeps its own value axis, because they do not share one — a fold change counts in powers of ten
/// from 1, a ΔΔCt linearly from 0. What they do share, a heading and the note about the error bars, is
/// said once by [`figure::compose`]. The caption names what each letter is, from the graphs themselves.
pub fn together(charts: &[Shown], linear: bool, width_mm: f64) -> Drawn {
    const LETTERS: [char; 8] = ['A', 'B', 'C', 'D', 'E', 'F', 'G', 'H'];
    let held: Vec<(Vec<Panel>, Look, char, String)> = charts
        .iter()
        .take(LETTERS.len())
        .enumerate()
        .map(|(i, (chart, panels))| {
            let panels: Vec<Panel> = panels.iter().map(|(name, bars)| Panel { name: name.clone(), bars: bars.iter().collect() }).collect();
            let look = Look { log: chart.log && !linear, ..Look::of(chart) };
            let says = if chart.value_name.is_empty() { chart.name.clone() } else { chart.value_name.clone() };
            (panels, look, LETTERS[i], says)
        })
        .collect();
    let caption =
        held.iter().map(|(_, _, letter, says)| format!("{letter}, {}.", says.trim_end_matches('.'))).collect::<Vec<_>>().join(" ");
    let mut parts: Vec<figure::Part> = held.into_iter().map(|(panels, look, letter, _)| figure::Part { letter, panels, look }).collect();
    figure::compose(&mut parts, &caption, width_mm, Look::default().font_pt)
}
