//! Bar charts drawn from what an analysis worked out: a bar for each condition, its error bar, and a point for
//! every biological replicate behind it.
//!
//! The bars lie on their side by default, so that a condition's name can be read straight off the y axis. The
//! numbers are the analysis's own: nothing here works anything out, it only places it.

use crate::look;
use gpui_kit::component::ActiveTheme;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use labtrack_core::plugin::{Bar, Chart};

/// How wide a bar's track is, in pixels. A panel is this and its labels.
const TRACK: f32 = 360.;
const SHORT: f32 = 200.;
const ROW: f32 = 22.;

/// The span the bars, their error bars and their points all fit in, with zero always on it.
fn span(bars: &[&Bar]) -> (f64, f64) {
    let (mut lo, mut hi) = (0.0f64, 0.0f64);
    for b in bars {
        let err = b.error.unwrap_or(0.0);
        for v in [b.value - err, b.value + err].into_iter().chain(b.points.iter().map(|p| p.value)) {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    if (hi - lo).abs() < f64::EPSILON {
        hi = lo + 1.0;
    }
    let room = (hi - lo) * 0.06;
    (lo - if lo < 0.0 { room } else { 0.0 }, hi + room)
}

/// The same span, in powers of ten: only values above zero can be drawn, and the baseline is always on it.
fn span_log(bars: &[&Bar]) -> (f64, f64) {
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for b in bars {
        let err = b.error.unwrap_or(0.0);
        for v in [b.value, b.value - err, b.value + err].into_iter().chain(b.points.iter().map(|p| p.value)).filter(|v| *v > 0.0) {
            lo = lo.min(v.log10());
            hi = hi.max(v.log10());
        }
    }
    (lo.min(0.0) - 0.15, hi.max(0.0) + 0.15)
}

fn tidy(v: f64) -> String {
    // Arithmetic leaves a zero as 5.9e-16; it is a zero.
    if v.abs() < 1e-9 {
        return "0".into();
    }
    let s = match v.abs() {
        x if x >= 100.0 => format!("{v:.0}"),
        x if x >= 10.0 => format!("{v:.1}"),
        x if x >= 0.01 || x == 0.0 => format!("{v:.2}"),
        _ => format!("{v:.2e}"),
    };
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// One chart: every bar of it that is to be shown, under its name. `log` draws it in powers of ten, which is
/// how a fold change is read; a bar then grows from the baseline (one) rather than from zero.
pub fn panel(chart: &Chart, bars: Vec<&Bar>, wide: bool, log: bool, cx: &App) -> Div {
    let track = if wide { TRACK } else { SHORT };
    let scale = move |v: f64| if log { v.max(f64::MIN_POSITIVE).log10() } else { v };
    let (lo, hi) = match log {
        false => span(&bars),
        true => {
            let (a, b) = span_log(&bars);
            (a, b)
        }
    };
    let at = move |v: f64| ((scale(v) - lo) / (hi - lo) * track as f64) as f32;
    let foot = if log { chart.baseline.unwrap_or(1.0) } else { 0.0 };
    let zero = at(foot);
    // The genes (or whatever the series are), in the order they first appear, for the colours and the key.
    let mut series: Vec<&str> = vec![];
    for b in &bars {
        if !b.series.is_empty() && !series.contains(&b.series.as_str()) {
            series.push(&b.series);
        }
    }
    let colour = |s: &str| {
        let i = series.iter().position(|x| *x == s).unwrap_or(0);
        look::GROUPS[i % look::GROUPS.len()]
    };
    // A row for each bar, under the heading of the group it belongs to.
    let mut rows: Vec<AnyElement> = vec![];
    let mut group = String::new();
    for b in &bars {
        if b.group != group {
            group = b.group.clone();
            rows.push(
                div()
                    .mt(px(if rows.is_empty() { 0. } else { 6. }))
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(SharedString::from(b.group.clone()))
                    .into_any_element(),
            );
        }
        if log && b.value <= 0.0 {
            rows.push(div().text_size(px(11.)).child(SharedString::from(format!("{}: not on a log axis", b.series))).into_any_element());
            continue;
        }
        let (from, to) = (zero.min(at(b.value)), zero.max(at(b.value)));
        let body = div()
            .relative()
            .w(px(track))
            .h(px(ROW))
            .flex_none()
            // The bar itself, growing from zero.
            .child(div().absolute().left(px(from)).top(px(5.)).w(px((to - from).max(1.))).h(px(ROW - 10.)).bg(rgb(colour(&b.series))))
            // Zero, so that a bar going the other way can be read.
            .child(div().absolute().left(px(zero)).top(px(0.)).w(px(1.)).h(px(ROW)).bg(rgb(0x9FB3C8)))
            .when(b.error.is_some_and(|e| e > 0.0 && (!log || b.value - e > 0.0)), |d| {
                let e = b.error.unwrap_or(0.0);
                let (a, z) = (at(b.value - e), at(b.value + e));
                d.child(div().absolute().left(px(a)).top(px(ROW / 2. - 1.)).w(px((z - a).max(1.))).h(px(1.5)).bg(rgb(0x334E68)))
                    .child(div().absolute().left(px(a)).top(px(4.)).w(px(1.5)).h(px(ROW - 8.)).bg(rgb(0x334E68)))
                    .child(div().absolute().left(px(z - 1.5)).top(px(4.)).w(px(1.5)).h(px(ROW - 8.)).bg(rgb(0x334E68)))
            })
            // One point for each biological replicate.
            .children(b.points.iter().filter(|p| !log || p.value > 0.0).map(|p| {
                div()
                    .absolute()
                    .left(px(at(p.value) - 3.))
                    .top(px(ROW / 2. - 3.))
                    .size(px(6.))
                    .rounded_full()
                    .bg(rgb(0xFFFFFF))
                    .border_1()
                    .border_color(rgb(0x243B53))
            }));
        rows.push(
            div()
                .flex()
                .items_center()
                .gap_2()
                .when(!b.series.is_empty(), |d| {
                    d.child(
                        div()
                            .w(px(76.))
                            .flex_none()
                            .text_size(px(11.))
                            .text_color(cx.theme().muted_foreground)
                            .child(SharedString::from(b.series.clone())),
                    )
                })
                .child(body)
                .child(div().text_size(px(11.)).child(SharedString::from(match b.error {
                    Some(e) if e > 0.0 => format!("{} ± {}", tidy(b.value), tidy(e)),
                    _ => tidy(b.value),
                })))
                .into_any_element(),
        );
    }
    let axis = div()
        .flex()
        .gap_2()
        .text_size(px(10.))
        .text_color(cx.theme().muted_foreground)
        .when(!series.is_empty(), |d| d.child(div().w(px(76.)).flex_none()))
        .child(
            div()
                .w(px(track))
                .flex_none()
                .flex()
                .justify_between()
                .child(SharedString::from(if log { tidy(10f64.powf(lo)) } else { tidy(lo) }))
                .child(SharedString::from(match log {
                    true => format!("{} · in powers of ten", chart.value_name),
                    false => chart.value_name.clone(),
                }))
                .child(SharedString::from(if log { tidy(10f64.powf(hi)) } else { tidy(hi) })),
        );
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
        .when(!chart.note.is_empty(), |d| {
            d.child(div().text_size(px(11.)).text_color(cx.theme().muted_foreground).child(SharedString::from(chart.note.clone())))
        })
        .children(rows)
        .child(axis)
        .when_some(chart.baseline, |d, b| {
            d.child(
                div()
                    .text_size(px(10.))
                    .text_color(cx.theme().muted_foreground)
                    .child(SharedString::from(format!("The control group sits at {}.", tidy(b)))),
            )
        })
        .when(!chart.error_name.is_empty(), |d| {
            d.child(div().text_size(px(10.)).text_color(cx.theme().muted_foreground).child(SharedString::from(chart.error_name.clone())))
        })
}

/// The standard curve: the standards as dots, the fit as a line, and the samples read off it.
pub fn curve(chart: &Chart, cx: &App) -> Div {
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
