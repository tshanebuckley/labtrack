//! A chart drawn as SVG, for the screen and for a paper.
//!
//! One drawing serves both: what the Analyses screen shows is this SVG, and *Save the figure* writes the very
//! same bytes (or rasterises them for TIFF). So nothing can look right on screen and come out wrong in a figure.
//!
//! The style is meant for a journal: a plain white panel, black axes a third of a point thick, ticks outside,
//! no gridlines or boxes, and the Okabe–Ito colours, which hold up in greyscale and for colour-blind readers.
//! Sizes are in millimetres, so a figure made at 180 mm is 180 mm wide wherever it is placed.

use crate::plugin::{Bar, Chart};
use std::fmt::Write as _;

/// Okabe–Ito, which stays apart in greyscale and for the common colour blindnesses.
/// The ink of the figure: black axes and text, grey for a line that is only a reference.
const BLACK: &str = "#000000";
const GREY: &str = "#666666";
const FAINT: &str = "#444444";
const WHITE: &str = "#ffffff";

pub const SERIES: [&str; 8] = ["#0072B2", "#D55E00", "#009E73", "#CC79A7", "#E69F00", "#56B4E9", "#9C6D00", "#333333"];

/// One graph of a figure: a name (when there is more than one) and the bars in it.
pub struct Panel<'a> {
    pub name: String,
    pub bars: Vec<&'a Bar>,
}

/// How the figure is drawn.
#[derive(Debug, Clone)]
pub struct Look {
    pub title: String,
    /// What the value axis measures.
    pub value_name: String,
    /// The value axis counts in powers of ten.
    pub log: bool,
    /// A line across at this value (1 for a fold change, 0 for a ΔΔCt).
    pub baseline: Option<f64>,
    /// Said under the figure, if the bars have error bars.
    pub error_name: String,
    /// Draw a point for each biological replicate over its bar.
    pub points: bool,
    /// How wide the whole figure is, in millimetres. 85 is one column of a journal, 180 is two.
    pub width_mm: f64,
    /// How tall the plotting area of a panel is, in millimetres.
    pub height_mm: f64,
    pub font_pt: f64,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            title: String::new(),
            value_name: String::new(),
            log: false,
            baseline: None,
            error_name: String::new(),
            points: true,
            width_mm: 180.0,
            height_mm: 55.0,
            font_pt: 8.0,
        }
    }
}

impl Look {
    /// A width that suits what is being drawn, in millimetres: enough for the bars without stranding them in
    /// white space. 85 mm is one column of a journal and 180 mm is two, so it is held between them.
    pub fn fits(panels: &[Panel], series: usize) -> f64 {
        let bars: usize = panels
            .iter()
            .map(|p| {
                let mut groups: Vec<&str> = p.bars.iter().map(|b| b.group.as_str()).collect();
                groups.sort_unstable();
                groups.dedup();
                groups.len()
            })
            .sum();
        // A group's name has to fit under it, or the names run into each other.
        let longest =
            panels.iter().flat_map(|p| &p.bars).flat_map(|b| lines_of(&b.group, 16)).map(|l| l.chars().count()).max().unwrap_or(4) as f64;
        let each = (WIDEST_BAR * series.max(1) as f64 + 7.0).max(longest * 1.35);
        let room = bars as f64 * each + 22.0 + panels.len() as f64 * 6.0;
        room.clamp(60.0, 180.0)
    }

    /// What a chart says about itself, before anyone changes it.
    pub fn of(chart: &Chart) -> Self {
        Look {
            title: chart.name.clone(),
            value_name: chart.value_name.clone(),
            log: chart.log,
            baseline: chart.baseline,
            error_name: chart.error_name.clone(),
            ..Default::default()
        }
    }
}

/// A millimetre, in the user units the SVG is laid out in (96 to the inch).
const MM: f64 = 96.0 / 25.4;

/// No part of a composed figure is drawn narrower than this, in millimetres: a journal's narrow column.
/// Past it the parts wrap to another row rather than being squeezed until nothing can be read.
const NARROWEST_PART: f64 = 55.0;

/// How wide a bar may be, in millimetres.
const WIDEST_BAR: f64 = 7.0;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Roughly how wide a line of text is, there being no font to measure here. Enough for the margins.
fn width_of(text: &str, size: f64) -> f64 {
    text.chars().map(|c| if c.is_ascii_uppercase() || c.is_numeric() { 0.62 } else { 0.52 }).sum::<f64>() * size
}

fn tidy(v: f64) -> String {
    if v.abs() < 1e-9 {
        return "0".into();
    }
    let s = match v.abs() {
        x if x >= 1000.0 => format!("{v:.0}"),
        x if x >= 100.0 => format!("{v:.0}"),
        x if x >= 10.0 => format!("{v:.1}"),
        x if x >= 0.1 => format!("{v:.2}"),
        _ => format!("{v:.3}"),
    };
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// Where the ticks go on a straight axis: a round step, at most `most` of them.
fn ticks(lo: f64, hi: f64, most: usize) -> Vec<f64> {
    if hi <= lo || !hi.is_finite() || !lo.is_finite() {
        return vec![lo];
    }
    let rough = (hi - lo) / most.max(1) as f64;
    let power = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|m| m * power).find(|s| *s >= rough).unwrap_or(power * 10.0);
    let first = (lo / step).ceil() * step;
    let mut out = vec![];
    let mut v = first;
    while v <= hi + step * 1e-6 {
        out.push(if v.abs() < step * 1e-6 { 0.0 } else { v });
        v += step;
    }
    out
}

/// Where the ticks go in powers of ten: every decade, and the halfway marks when there are few.
fn log_ticks(lo: f64, hi: f64) -> Vec<f64> {
    let (a, b) = (lo.floor() as i32, hi.ceil() as i32);
    let decades: Vec<f64> = (a..=b).map(|d| d as f64).filter(|d| *d >= lo && *d <= hi).collect();
    if decades.len() > 6 || decades.len() >= 3 {
        return decades;
    }
    let mut out = vec![];
    for d in a..=b {
        for m in [1.0f64, 2.0, 5.0] {
            let v = d as f64 + m.log10();
            if v >= lo && v <= hi {
                out.push(v);
            }
        }
    }
    if out.len() < 2 { decades } else { out }
}

/// The span the bars, error bars and points need, with the baseline (or zero) always on it.
fn span(panels: &[Panel], look: &Look) -> (f64, f64) {
    let scale = |v: f64| if look.log { v.log10() } else { v };
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for b in panels.iter().flat_map(|p| &p.bars) {
        let err = b.error.unwrap_or(0.0);
        let values = [b.value, b.value - err, b.value + err].into_iter().chain(b.points.iter().map(|p| p.value));
        for v in values.filter(|v| !look.log || *v > 0.0) {
            lo = lo.min(scale(v));
            hi = hi.max(scale(v));
        }
    }
    if lo > hi {
        return (0.0, 1.0);
    }
    let foot = scale(look.baseline.filter(|_| look.log).unwrap_or(if look.log { 1.0 } else { 0.0 }));
    // A bar grows from the foot of the axis, so the foot is always on it.
    lo = lo.min(foot);
    hi = hi.max(foot);
    let room = (hi - lo).max(f64::MIN_POSITIVE) * 0.08;
    match look.log {
        true => (lo - room, hi + room),
        // A straight axis of positive values starts at zero: a bar cut off at the bottom misleads.
        false => (if lo >= 0.0 { 0.0 } else { lo - room }, hi + room),
    }
}

/// Lines of an x-axis label: long condition names are broken rather than run together.
fn lines_of(text: &str, most: usize) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for word in text.split_whitespace() {
        match out.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= most => {
                line.push(' ');
                line.push_str(word);
            }
            _ => out.push(word.to_string()),
        }
    }
    out.truncate(3);
    if out.is_empty() { vec![String::new()] } else { out }
}

/// How much room the group names need under the axis.
fn under_of(angled: bool, names: &[Vec<String>], small: f64, font: f64) -> f64 {
    let deepest = names.iter().map(|l| l.len()).max().unwrap_or(0);
    match angled {
        true => names.iter().map(|l| width_of(&l.join(" "), small)).fold(0.0, f64::max) * 0.71 + font * 1.2,
        false => font * (1.2 + 1.15 * deepest as f64),
    }
}

/// A figure: the SVG itself and how large it is, in millimetres.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawn {
    pub svg: String,
    pub width_mm: f64,
    pub height_mm: f64,
}

/// The figure, as SVG. Its width is `look.width_mm`; the panels share the height and the value axis.
pub fn svg(panels: &[Panel], look: &Look) -> String {
    draw(panels, look).svg
}

/// The figure and its size.
pub fn draw(panels: &[Panel], look: &Look) -> Drawn {
    let (body, width, height) = body(panels, look);
    Drawn { svg: wrap(&body, width, height, look.width_mm, look.font_pt * 96.0 / 72.0), width_mm: look.width_mm, height_mm: height / MM }
}

/// An SVG around a body already drawn in user units (there are [`MM`] of them to the millimetre).
fn wrap(body: &str, width: f64, height: f64, width_mm: f64, font: f64) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width_mm:.2}mm" height="{:.2}mm" viewBox="0 0 {width:.2} {height:.2}" font-family="Helvetica, Arial, sans-serif" font-size="{font:.2}">
<rect width="100%" height="100%" fill="{WHITE}"/>
{body}</svg>
"##,
        height / MM
    )
}

/// What goes inside the figure's SVG, and how big it is in user units. Several of these are put in one
/// figure by [`compose`]: every figure is drawn at the same scale, so placing one is only a translation.
fn body(panels: &[Panel], look: &Look) -> (String, f64, f64) {
    let font = look.font_pt * 96.0 / 72.0;
    let small = font * 0.9;
    let (lo, hi) = span(panels, look);
    let scale = |v: f64| if look.log { v.max(f64::MIN_POSITIVE).log10() } else { v };
    // The series, in the order they first appear: they share colours and one key across the panels.
    let mut series: Vec<String> = vec![];
    for b in panels.iter().flat_map(|p| &p.bars) {
        if !series.contains(&b.series) {
            series.push(b.series.clone());
        }
    }
    // A key is for telling series apart; with only one, the chart's own name says what the bars are.
    let keyed = series.len() > 1;

    // ---- the room each part needs
    let tick_values: Vec<f64> = if look.log { log_ticks(lo, hi) } else { ticks(lo, hi, 5) };
    let tick_text: Vec<String> = tick_values.iter().map(|t| tidy(if look.log { 10f64.powf(*t) } else { *t })).collect();
    let widest = tick_text.iter().map(|t| width_of(t, small)).fold(0.0, f64::max);
    let left = widest + font * 2.2;
    let right = font * 0.8;
    let lean = 0.0f64;
    let top = if look.title.is_empty() { font * 0.8 } else { font * 2.2 };
    // How much room one group's name has, which decides whether the names are wrapped or laid at an angle.
    let most_groups = panels
        .iter()
        .map(|p| {
            let mut g: Vec<&str> = p.bars.iter().map(|b| b.group.as_str()).collect();
            g.sort_unstable();
            g.dedup();
            g.len()
        })
        .max()
        .unwrap_or(1);
    let rough_slot = (look.width_mm * MM - font * 6.0) / (panels.len() * most_groups).max(1) as f64;
    let per_line = ((rough_slot / (small * 0.55)) as usize).max(5);
    let named = |p: &Panel| !p.name.is_empty() && p.bars.iter().all(|b| b.group == p.bars[0].group);
    let labelled: Vec<&Bar> = panels.iter().filter(|p| !named(p)).flat_map(|p| &p.bars).copied().collect();
    let names: Vec<Vec<String>> = labelled.iter().map(|b| lines_of(&b.group, per_line)).collect();
    let widest_line = names.iter().flatten().map(|l| width_of(l, small)).fold(0.0, f64::max);
    let angled = widest_line > rough_slot * 0.98;
    let heading = panels.iter().any(named);
    let head_lines: Vec<Vec<String>> = panels
        .iter()
        .map(|p| if p.name.is_empty() { vec![] } else { lines_of(&p.name, per_line.max(14)).into_iter().take(2).collect() })
        .collect();
    let head_deep = head_lines.iter().map(|l| l.len()).max().unwrap_or(0);
    let deepest = names.iter().map(|l| l.len()).max().unwrap_or(0);
    let under = match (angled, deepest) {
        (_, 0) => font * 0.8,
        _ => under_of(angled, &names, small, font),
    };
    let bottom = under;
    let key_height = if keyed { font * 1.8 } else { 0.0 };
    // What the error bars are, wrapped to the width of the figure rather than run off its edge.
    let foot_lines: Vec<String> = match look.error_name.is_empty() {
        true => vec![],
        false => lines_of(&look.error_name, ((look.width_mm * MM / (small * 0.52)) as usize).max(20)),
    };
    let foot_height = if foot_lines.is_empty() { 0.0 } else { font * 0.7 + small * 1.2 * foot_lines.len() as f64 };

    let head_height = if heading { font * 0.5 + small * 1.15 * head_deep as f64 } else { 0.0 };
    let top = top + head_height;
    let right = right + if angled { lean } else { 0.0 };
    let width = look.width_mm * MM;
    let plot_height = look.height_mm * MM;
    let height = top + plot_height + bottom + key_height + foot_height;
    let gap = font * 1.6;
    let each = (width - left - right - gap * (panels.len() - 1) as f64) / panels.len() as f64;

    let mut s = String::new();
    if !look.title.is_empty() {
        // Above the panels' own headings.
        let _ = write!(
            s,
            r#"<text x="{:.2}" y="{:.2}" font-size="{:.2}" font-weight="600">{}</text>"#,
            left,
            top - head_height - font * 0.9,
            font * 1.05,
            esc(&look.title)
        );
        s.push('\n');
    }
    let at = |v: f64| top + plot_height - (scale(v) - lo) / (hi - lo) * plot_height;
    // In powers of ten there is no zero to grow from, so a bar grows from the foot of the axis and the control
    // is marked by a line across. On a straight axis a bar grows from zero, as it must.
    let foot = if look.log { 10f64.powf(lo) } else { 0.0 };

    for (p, panel) in panels.iter().enumerate() {
        let x0 = left + (each + gap) * p as f64;
        // ---- the value axis: only the first panel carries the numbers, the rest share them
        let _ = write!(
            s,
            r#"<line x1="{x0:.2}" y1="{:.2}" x2="{x0:.2}" y2="{:.2}" stroke="{BLACK}" stroke-width="0.8"/>"#,
            top,
            top + plot_height
        );
        s.push('\n');
        for (t, text) in tick_values.iter().zip(&tick_text) {
            let y = top + plot_height - (t - lo) / (hi - lo) * plot_height;
            let _ = write!(
                s,
                r#"<line x1="{:.2}" y1="{y:.2}" x2="{x0:.2}" y2="{y:.2}" stroke="{BLACK}" stroke-width="0.8"/>"#,
                x0 - font * 0.35
            );
            if p == 0 {
                let _ = write!(
                    s,
                    r#"<text x="{:.2}" y="{:.2}" font-size="{small:.2}" text-anchor="end">{}</text>"#,
                    x0 - font * 0.55,
                    y + small * 0.35,
                    esc(text)
                );
            }
            s.push('\n');
        }
        if p == 0 && !look.value_name.is_empty() {
            let (x, y) = (font * 0.95, top + plot_height / 2.0);
            let _ = write!(
                s,
                r#"<text x="{x:.2}" y="{y:.2}" text-anchor="middle" transform="rotate(-90 {x:.2} {y:.2})">{}</text>"#,
                esc(&look.value_name)
            );
            s.push('\n');
        }
        // ---- the bars
        let groups: Vec<&String> = {
            let mut seen: Vec<&String> = vec![];
            for b in &panel.bars {
                if !seen.contains(&&b.group) {
                    seen.push(&b.group);
                }
            }
            seen
        };
        let slot = each / groups.len().max(1) as f64;
        // Wide bars read as blocks of colour rather than as measurements, so they are capped.
        let per = ((slot * 0.74) / series.len().max(1) as f64).min(WIDEST_BAR * MM);
        let base = at(foot);
        for (g, group) in groups.iter().enumerate() {
            let middle = x0 + slot * (g as f64 + 0.5);
            let mine: Vec<&&Bar> = panel.bars.iter().filter(|b| b.group == **group).collect();
            for b in &mine {
                let i = series.iter().position(|x| *x == b.series).unwrap_or(0);
                let shift = (i as f64 - (series.len() as f64 - 1.0) / 2.0) * per;
                let x = middle + shift - per / 2.0;
                if look.log && b.value <= 0.0 {
                    continue;
                }
                let y = at(b.value);
                let mid = x + per / 2.0;
                let (ytop, tall) = (y.min(base), (y - base).abs().max(0.4));
                let _ = write!(
                    s,
                    r#"<rect x="{x:.2}" y="{ytop:.2}" width="{per:.2}" height="{tall:.2}" fill="{}"/>"#,
                    SERIES[i % SERIES.len()]
                );
                s.push('\n');
                // the error bar: a whisker with caps, only where it means something
                if let Some(e) = b.error.filter(|e| *e > 0.0 && (!look.log || b.value - *e > 0.0)) {
                    let (a, z) = (at(b.value - e), at(b.value + e));
                    let cap = per * 0.34;
                    let _ = write!(
                        s,
                        r#"<path d="M{mid:.2} {a:.2} L{mid:.2} {z:.2} M{:.2} {a:.2} L{:.2} {a:.2} M{:.2} {z:.2} L{:.2} {z:.2}" stroke="{BLACK}" stroke-width="0.8" fill="none"/>"#,
                        mid - cap,
                        mid + cap,
                        mid - cap,
                        mid + cap
                    );
                    s.push('\n');
                }
                // a point for each biological replicate, spread out so that they don't sit on top of each other
                if look.points {
                    let drawn: Vec<&crate::plugin::Point> = b.points.iter().filter(|p| !look.log || p.value > 0.0).collect();
                    for (k, point) in drawn.iter().enumerate() {
                        let spread = if drawn.len() > 1 { (k as f64 / (drawn.len() - 1) as f64 - 0.5) * per * 0.5 } else { 0.0 };
                        let _ = write!(
                            s,
                            r#"<circle cx="{:.2}" cy="{:.2}" r="{:.2}" fill="{WHITE}" stroke="{BLACK}" stroke-width="0.6"/>"#,
                            mid + spread,
                            at(point.value),
                            font * 0.17
                        );
                        s.push('\n');
                    }
                }
            }
            // ---- the group's name, under the axis: wrapped where there is room, at an angle where there isn't
            if named(panel) {
                continue;
            }
            match angled {
                true => {
                    let (x, y) = (middle, top + plot_height + font * 0.95);
                    let _ = write!(
                        s,
                        r#"<text x="{x:.2}" y="{y:.2}" font-size="{small:.2}" text-anchor="end" transform="rotate(-45 {x:.2} {y:.2})">{}</text>"#,
                        esc(&lines_of(group, 60).join(" "))
                    );
                    s.push('\n');
                }
                false => {
                    for (l, line) in lines_of(group, per_line).iter().enumerate() {
                        let _ = write!(
                            s,
                            r#"<text x="{middle:.2}" y="{:.2}" font-size="{small:.2}" text-anchor="middle">{}</text>"#,
                            top + plot_height + font * (1.1 + 1.15 * l as f64),
                            esc(line)
                        );
                        s.push('\n');
                    }
                }
            }
        }
        // ---- the foot of the axis, and the baseline if it is elsewhere
        let _ =
            write!(s, r#"<line x1="{x0:.2}" y1="{base:.2}" x2="{:.2}" y2="{base:.2}" stroke="{BLACK}" stroke-width="0.8"/>"#, x0 + each);
        s.push('\n');
        if let Some(line) = look.baseline.filter(|b| (scale(*b) - scale(foot)).abs() > 1e-9) {
            let _ = write!(
                s,
                r#"<line x1="{x0:.2}" y1="{:.2}" x2="{:.2}" y2="{:.2}" stroke="{GREY}" stroke-width="0.6" stroke-dasharray="3 2"/>"#,
                at(line),
                x0 + each,
                at(line)
            );
            s.push('\n');
        }
        if panels.len() > 1 && !panel.name.is_empty() {
            for (l, line) in head_lines[p].iter().enumerate() {
                let _ = write!(
                    s,
                    r#"<text x="{:.2}" y="{:.2}" font-size="{small:.2}" text-anchor="middle" font-weight="600">{}</text>"#,
                    x0 + each / 2.0,
                    top - head_height + small * (1.0 + 1.15 * l as f64),
                    esc(line)
                );
                s.push('\n');
            }
        }
    }

    // ---- the key, and what the error bars are
    if keyed {
        let mut x = left;
        let y = top + plot_height + bottom + font * 0.9;
        for (i, name) in series.iter().enumerate() {
            let _ = write!(
                s,
                r#"<rect x="{x:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="{}"/><text x="{:.2}" y="{:.2}" font-size="{small:.2}">{}</text>"#,
                y - small * 0.8,
                small * 0.8,
                small * 0.8,
                SERIES[i % SERIES.len()],
                x + small * 1.2,
                y,
                esc(name)
            );
            s.push('\n');
            x += small * 1.2 + width_of(name, small) + font * 1.4;
        }
    }
    for (l, line) in foot_lines.iter().enumerate() {
        let _ = write!(
            s,
            r#"<text x="{left:.2}" y="{:.2}" font-size="{:.2}" fill="{FAINT}">{}</text>"#,
            height - foot_height + font * 0.3 + small * 1.2 * (l + 1) as f64,
            small * 0.95,
            esc(line)
        );
        s.push('\n');
    }
    (s, width, height)
}

/// One lettered part of a figure made of several: what it draws, and how it is drawn.
pub struct Part<'a> {
    /// A, B, C... Drawn bold above the part, as a journal letters them.
    pub letter: char,
    pub panels: Vec<Panel<'a>>,
    pub look: Look,
}

/// Several graphs in one figure, lettered, with one caption under them all.
///
/// Fold change and the ΔΔCt it came from belong in one figure, but they cannot be panels of one graph:
/// panels of a graph share a value axis, and these two share nothing — one counts in powers of ten from
/// 1, the other linearly from 0. So each is drawn as its own graph and they are placed here. Every graph
/// is drawn at the same scale, so placing one is a translation and nothing is resampled or redrawn.
///
/// Parts go side by side while they stay at least [`NARROWEST_PART`] wide, then wrap to a new row. Each
/// keeps its own `look` except for the width, which is divided among the parts of its row; a part's
/// `title` becomes its heading, and the figure's own words go in `caption`.
pub fn compose(parts: &mut [Part], caption: &str, width_mm: f64, font_pt: f64) -> Drawn {
    let font = font_pt * 96.0 / 72.0;
    let width = width_mm * MM;
    let gap = font * 1.8;
    let letter_height = font * 1.5;

    // What every part says identically is said once for the figure instead. A heading repeated over each
    // part, and a footnote repeated under each, are the two ways a composed figure looks amateurish.
    let all_alike = |f: fn(&Look) -> &String| {
        let first = f(&parts[0].look).clone();
        (!first.is_empty() && parts.iter().all(|p| *f(&p.look) == first)).then_some(first)
    };
    let heading = all_alike(|l| &l.title);

    // Every part's note goes into the caption, with the letters it is for: said once where the parts
    // agree, and letter by letter where they do not. Under each part they would be said two or three
    // times over, which is the look of a figure pasted together rather than laid out.
    let mut notes: Vec<(String, Vec<char>)> = vec![];
    for part in parts.iter_mut() {
        if heading.is_some() {
            part.look.title.clear();
        }
        let note = std::mem::take(&mut part.look.error_name);
        if note.is_empty() {
            continue;
        }
        match notes.iter_mut().find(|(n, _)| *n == note) {
            Some((_, letters)) => letters.push(part.letter),
            None => notes.push((note, vec![part.letter])),
        }
    }
    let one_note = notes.len() == 1;
    let said: String = {
        let mut out = caption.trim_end().trim_end_matches('.').to_string();
        for (note, letters) in &notes {
            let note = note.trim_end_matches('.');
            if out.contains(note) {
                continue;
            }
            if !out.is_empty() {
                out.push_str(". ");
            }
            // Where every part says the same thing, no letters are needed to say it.
            if one_note {
                out.push_str(note);
            } else {
                let _ = write!(out, "{}, ", letters.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(", "));
                // It was a sentence of its own under a part; here it carries on from the letters. Only an
                // ordinary word is lowered: SD, Ct and the like are spelled the way they are spelled.
                let mut it = note.chars();
                match (it.next(), note.chars().nth(1)) {
                    (Some(first), Some(second)) if second.is_lowercase() => {
                        out.extend(first.to_lowercase().chain(it));
                    }
                    _ => out.push_str(note),
                }
            }
        }
        if out.is_empty() { out } else { out + "." }
    };

    let per_row = parts.len().min(((width_mm / NARROWEST_PART).floor() as usize).max(1));
    let each_mm = (width_mm - (gap / MM) * (per_row - 1) as f64) / per_row as f64;

    let mut s = String::new();
    let mut y = 0.0_f64;
    if let Some(heading) = &heading {
        let _ = writeln!(
            s,
            "<text x=\"{:.2}\" y=\"{:.2}\" font-size=\"{:.2}\" font-weight=\"bold\" text-anchor=\"middle\" fill=\"{BLACK}\">{}</text>",
            width / 2.0,
            font * 1.1,
            font * 1.1,
            esc(heading)
        );
        y += font * 2.0;
    }
    for start in (0..parts.len()).step_by(per_row) {
        let end = (start + per_row).min(parts.len());
        let mut tall = 0.0_f64;
        for (n, part) in parts[start..end].iter_mut().enumerate() {
            part.look.width_mm = each_mm;
            let (inner, _, height) = body(&part.panels, &part.look);
            let x = (each_mm * MM + gap) * n as f64;
            let _ = writeln!(
                s,
                "<text x=\"{x:.2}\" y=\"{:.2}\" font-size=\"{:.2}\" font-weight=\"bold\" fill=\"{BLACK}\">{}</text>",
                y + font,
                font * 1.15,
                part.letter
            );
            let _ = writeln!(s, "<g transform=\"translate({x:.2},{:.2})\">\n{inner}</g>", y + letter_height);
            tall = tall.max(height);
        }
        y += letter_height + tall + gap;
    }

    let lines = if said.is_empty() { vec![] } else { lines_of(&said, ((width / (font * 0.52)) as usize).max(20)) };
    // `y` already carries a gap past the last row, and the caption keeps it: a part's height is worked
    // out from what its labels should take, and an angled label that runs long would otherwise reach
    // into the first line of the caption.
    let top = y;
    for (l, line) in lines.iter().enumerate() {
        let _ = writeln!(
            s,
            "<text x=\"0\" y=\"{:.2}\" font-size=\"{:.2}\" fill=\"{FAINT}\">{}</text>",
            top + font * 0.6 + font * 1.25 * (l + 1) as f64,
            font * 0.95,
            esc(line)
        );
    }
    // Room for the last line's descenders: a caption cut off at the baseline is the sort of thing that
    // is only noticed once it is in a manuscript.
    let foot = if lines.is_empty() { 0.0 } else { font * 0.6 + font * 1.25 * lines.len() as f64 + font * 0.4 };
    let height = top + foot;
    Drawn { svg: wrap(&s, width, height, width_mm, font), width_mm, height_mm: height / MM }
}

/// The figure as pixels, for a TIFF or a PNG: the same SVG, drawn at the dots per inch a journal asks for.
///
/// Text needs fonts, which are the computer's: a figure saved where a font is missing falls back to another,
/// so the SVG stays the one to send to a journal, and the TIFF is for a system that will take nothing else.
pub fn raster(svg: &str, dpi: f64) -> crate::Result<(Vec<u8>, u32, u32)> {
    use crate::error::refuse;
    let mut fonts = resvg::usvg::fontdb::Database::new();
    fonts.load_system_fonts();
    let options = resvg::usvg::Options { fontdb: std::sync::Arc::new(fonts), ..Default::default() };
    let Ok(tree) = resvg::usvg::Tree::from_str(svg, &options) else { refuse!("This figure can't be drawn") };
    let scale = (dpi / 96.0) as f32;
    let size = tree.size().to_int_size().scale_by(scale);
    let (Some(size), Some(mut pixmap)) = (size, size.and_then(|s| resvg::tiny_skia::Pixmap::new(s.width(), s.height()))) else {
        refuse!("This figure is too large to draw at {dpi} dots per inch");
    };
    pixmap.fill(resvg::tiny_skia::Color::WHITE);
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Ok((pixmap.take(), size.width(), size.height()))
}

/// What goes in a file, by what the name ends in: `.svg` as it is, `.tif`/`.tiff` and `.png` drawn at `dpi`.
pub fn bytes_for(name: &str, svg: &str, dpi: f64) -> crate::Result<Vec<u8>> {
    use crate::error::refuse;
    let kind = name.rsplit('.').next().unwrap_or("").to_lowercase();
    if kind == "svg" {
        return Ok(svg.as_bytes().to_vec());
    }
    if !matches!(kind.as_str(), "tif" | "tiff" | "png") {
        refuse!("A figure is saved as .svg, .tif or .png, not .{kind}");
    }
    let (pixels, width, height) = raster(svg, dpi)?;
    let Some(image) = image::RgbaImage::from_raw(width, height, pixels) else { refuse!("This figure can't be drawn") };
    // A journal wants no transparency; the page behind it is white.
    let flat = image::DynamicImage::ImageRgba8(image).to_rgb8();
    if kind == "png" {
        let mut out = std::io::Cursor::new(vec![]);
        if image::DynamicImage::ImageRgb8(flat).write_to(&mut out, image::ImageFormat::Png).is_err() {
            refuse!("This figure can't be written as {kind}");
        }
        return Ok(out.into_inner());
    }
    tiff_at(&flat, dpi)
}

/// The ticks a chart's value axis would carry, which is what the first panel of a figure draws.
pub fn ticks_for(chart: &Chart) -> Vec<f64> {
    let look = Look::of(chart);
    let panels = [Panel { name: String::new(), bars: chart.bars.iter().collect() }];
    let (lo, hi) = span(&panels, &look);
    if look.log { log_ticks(lo, hi) } else { ticks(lo, hi, 5) }
}

/// A TIFF that says what it was drawn at: a journal checks the dots per inch, so the file has to carry them.
fn tiff_at(image: &image::RgbImage, dpi: f64) -> crate::Result<Vec<u8>> {
    use crate::error::refuse;
    use tiff::encoder::{Rational, TiffEncoder, colortype};
    use tiff::tags::ResolutionUnit;
    let mut out = std::io::Cursor::new(vec![]);
    let written = (|| -> tiff::TiffResult<()> {
        let mut file = TiffEncoder::new(&mut out)?;
        let mut page = file.new_image::<colortype::RGB8>(image.width(), image.height())?;
        page.resolution(ResolutionUnit::Inch, Rational { n: dpi.round() as u32, d: 1 });
        page.write_data(image.as_raw())
    })();
    if written.is_err() {
        refuse!("This figure can't be written as a TIFF");
    }
    Ok(out.into_inner())
}
