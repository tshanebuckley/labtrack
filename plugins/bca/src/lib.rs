//! BCA: protein concentrations from a plate of absorbances, against a curve of known standards.
//!
//! The standards (a dilution series of BSA) make the curve; the blank is taken off every reading; each lysate's
//! concentration is read back off the curve and multiplied by how much it was diluted. With a target amount it
//! also says how much of each lysate, and how much buffer, to load.

use labtrack_plugin_api::*;
use std::collections::BTreeMap;

labtrack_plugin_api::plugin!(run);

#[derive(Default)]
struct Readings {
    values: Vec<f64>,
    where_: Vec<String>,
    dilution: f64,
}

fn run(job: Job) -> Outcome {
    let mut out = Outcome::default();
    let cell = |m: &Mark| {
        let letters = |mut col: usize| {
            let mut s = String::new();
            loop {
                s.insert(0, char::from(b'A' + (col % 26) as u8));
                if col < 26 {
                    return s;
                }
                col = col / 26 - 1;
            }
        };
        format!("{}{}", letters(m.col), m.row + 1)
    };
    let text = |m: &Mark| job.values.get(m.row).and_then(|r| r.get(m.col)).cloned().unwrap_or_default();
    let unit = job.settings.get("unit").cloned().unwrap_or_else(|| "µg/mL".into());

    // ---- the blank, the standards, the lysates
    let mut blanks: Vec<f64> = vec![];
    let mut standards: Vec<(f64, f64)> = vec![];
    // A lysate read at two dilutions is two readings of it, so the dilution is part of what tells them apart.
    let mut samples: BTreeMap<(String, String), Readings> = BTreeMap::new();
    let mut order: Vec<(String, String)> = vec![];
    for m in &job.marks {
        let Some(a) = number(&text(m)) else {
            if m.role != "blank" {
                out.notes.push(format!("{}: no number to read.", cell(m)));
            }
            continue;
        };
        match m.role.as_str() {
            "blank" => blanks.push(a),
            "standard" => match number(m.get("conc")) {
                Some(c) if c <= 0.0 => blanks.push(a),
                Some(c) => standards.push((c, a)),
                None => out.problems.push(format!("{}: say how much is in this standard ({unit}).", cell(m))),
            },
            "sample" => {
                let id = m.get("sample").to_string();
                if id.is_empty() {
                    out.problems.push(format!("{}: say which lysate it is.", cell(m)));
                    continue;
                }
                let dilution = number(m.get("dilution")).filter(|d| *d > 0.0).unwrap_or(1.0);
                let key = (id.clone(), round(dilution, 4));
                if !order.contains(&key) {
                    order.push(key.clone());
                }
                let r = samples.entry(key).or_default();
                r.values.push(a);
                r.where_.push(cell(m));
                r.dilution = dilution;
            }
            _ => {}
        }
    }
    if standards.len() < 3 {
        out.problems.push("Mark at least three standards, each with how much is in it, to make the curve.".into());
        return out;
    }
    let blank = if blanks.is_empty() { 0.0 } else { mean(&blanks) };
    if blanks.is_empty() {
        out.notes.push("No blank is marked, so nothing is taken off the readings.".into());
    } else {
        out.figures.push(Figure { name: "Blank".into(), value: round(blank, 4), note: format!("mean of {}", blanks.len()) });
    }
    standards.sort_by(|a, b| a.0.total_cmp(&b.0));

    // ---- the curve
    let xs: Vec<f64> = standards.iter().map(|(c, _)| *c).collect();
    let ys: Vec<f64> = standards.iter().map(|(_, a)| a - blank).collect();
    let quadratic = job.settings.get("fit").map(String::as_str) != Some("linear");
    let Some(fit) = (if quadratic { curve_fit(&xs, &ys) } else { line_fit(&xs, &ys) }) else {
        out.problems.push("The standards are all of the same amount: there is no curve to fit.".into());
        return out;
    };
    out.figures.push(Figure { name: "R²".into(), value: round(fit.r2, 4), note: if quadratic { "quadratic fit".into() } else { "straight line".into() } });
    if fit.r2 < 0.98 {
        out.notes.push(format!("R² is {}: the standards don't sit on one curve. Look for a pipetting mistake, or leave an outlier out.", round(fit.r2, 4)));
    }
    out.figures.push(Figure {
        name: "Standards".into(),
        value: format!("{} to {} {unit}", round(xs[0], 0), round(xs[xs.len() - 1], 0)),
        note: format!("{} points", xs.len()),
    });

    // ---- each lysate
    // A person marks a cell with the code on the tube; the id is what a link to the sample carries. Either will do.
    let known: BTreeMap<&str, &Input> =
        job.inputs.iter().flat_map(|i| [(i.id.as_str(), i), (i.code.as_str(), i)]).filter(|(k, _)| !k.is_empty()).collect();
    let target = number(job.settings.get("target_ug").map(String::as_str).unwrap_or(""));
    let volume = number(job.settings.get("target_volume").map(String::as_str).unwrap_or(""));
    let mut columns = vec!["Lysate".to_string(), "What it is of".into(), "Wells".into(), "Mean A".into(), "Dilution".into(), format!("Concentration ({unit})")];
    if target.is_some() {
        columns.push("Load (µL)".into());
        if volume.is_some() {
            columns.push("Buffer (µL)".into());
        }
    }
    let mut rows = vec![];
    let mut dots = vec![];
    let highest = ys.iter().cloned().fold(f64::MIN, f64::max);
    let mut each: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new();
    for key in &order {
        let (id, r) = (&key.0, &samples[key]);
        let a = mean(&r.values) - blank;
        let Some(c) = fit.back(a) else {
            out.problems.push(format!("{}: {} is off the curve.", code(&known, id), round(a + blank, 3)));
            continue;
        };
        let concentration = c * r.dilution;
        if a > highest {
            out.notes.push(format!("{}: darker than the strongest standard. Dilute it more and read it again.", code(&known, id)));
        }
        dots.push(Dot { x: c, y: a, label: code(&known, id) });
        each.entry(code(&known, id)).or_default().push((r.dilution, concentration));
        let input = known.get(id.as_str());
        let mut row = vec![
            code(&known, id),
            input.map(|i| conditions(i)).unwrap_or_default(),
            r.where_.join(", "),
            round(mean(&r.values), 4),
            format!("×{}", round(r.dilution, 2)),
            round(concentration, 1),
        ];
        if let Some(target) = target {
            // µg/mL ÷ 1000 = µg/µL.
            let load = target / (concentration / 1000.0);
            row.push(if load.is_finite() && load > 0.0 { round(load, 1) } else { "–".into() });
            if let Some(volume) = volume {
                row.push(if load < volume { round(volume - load, 1) } else { "–".into() });
                if load > volume {
                    out.notes.push(format!(
                        "{}: {} µg needs {} µL, more than the {} µL to load. Use less protein, or a larger volume.",
                        code(&known, id),
                        round(target, 0),
                        round(load, 1),
                        round(volume, 0)
                    ));
                }
            }
        }
        rows.push(row);
    }
    let note = match (target, volume) {
        (Some(t), Some(v)) => format!("How much to load for {} µg in {} µL.", round(t, 0), round(v, 0)),
        (Some(t), None) => format!("How much to load for {} µg.", round(t, 0)),
        _ => "Set a target amount to get loading volumes.".into(),
    };
    out.figures.push(Figure { name: "Lysates".into(), value: rows.len().to_string(), note: String::new() });
    out.tables.push(Table { id: "lysates".into(), name: "Each lysate".into(), columns, rows, note });

    // ---- what each dilution of a lysate came to, so that they can be seen to agree
    if each.values().any(|d| d.len() > 1) {
        let mut bars = vec![];
        for (lysate, mut at) in each.clone() {
            at.sort_by(|a, b| a.0.total_cmp(&b.0));
            let values: Vec<f64> = at.iter().map(|(_, c)| *c).collect();
            let (lo, hi) = (values.iter().cloned().fold(f64::MAX, f64::min), values.iter().cloned().fold(f64::MIN, f64::max));
            if values.len() > 1 && hi > lo * 1.25 {
                out.notes.push(format!("{lysate}: the dilutions disagree ({} to {} {unit}). The higher readings may be off the curve.", round(lo, 0), round(hi, 0)));
            }
            for (dilution, concentration) in at {
                bars.push(Bar {
                    group: lysate.clone(),
                    series: format!("×{}", round(dilution, 2)),
                    value: concentration,
                    note: String::new(),
                    ..Default::default()
                });
            }
        }
        out.charts.push(Chart {
            id: "dilutions".into(),
            name: "Each lysate, at each dilution".into(),
            value_name: format!("Concentration ({unit})"),
            note: "Read off the curve and multiplied by the dilution. The dilutions of one lysate should agree.".into(),
            bars,
            ..Default::default()
        });
    }

    // ---- the curve, drawn
    let steps = 40;
    let (lo, hi) = (0.0, xs[xs.len() - 1]);
    let fitted: Vec<Dot> = (0..=steps)
        .map(|i| {
            let x = lo + (hi - lo) * i as f64 / steps as f64;
            Dot { x, y: fit.at(x), label: String::new() }
        })
        .collect();
    out.charts.push(Chart {
        id: "curve".into(),
        name: "Standard curve".into(),
        note: "The standards, the curve through them, and where each lysate falls on it. Absorbance is after the blank.".into(),
        curve: Some(Curve {
            x_name: format!("Concentration ({unit})"),
            y_name: "Absorbance".into(),
            points: standards.iter().map(|(c, a)| Dot { x: *c, y: a - blank, label: round(*c, 0) }).collect(),
            fit: fitted,
            fit_text: fit.text(),
            unknowns: dots,
            log_x: false,
        }),
        ..Default::default()
    });
    out
}

fn code(known: &BTreeMap<&str, &Input>, id: &str) -> String {
    known.get(id).map(|i| i.code.clone()).unwrap_or_else(|| "?".into())
}

fn conditions(input: &Input) -> String {
    input.conditions.iter().map(|c| c.text.as_str()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")
}

/// A fitted curve: a + b·x (+ c·x²).
struct Fit {
    a: f64,
    b: f64,
    c: f64,
    r2: f64,
}

impl Fit {
    fn at(&self, x: f64) -> f64 {
        self.a + self.b * x + self.c * x * x
    }
    /// The concentration that would give this absorbance; none where the curve doesn't reach it.
    fn back(&self, y: f64) -> Option<f64> {
        if self.c.abs() < f64::EPSILON {
            return (self.b.abs() > f64::EPSILON).then(|| (y - self.a) / self.b).filter(|x| x.is_finite() && *x >= 0.0);
        }
        let under = self.b * self.b - 4.0 * self.c * (self.a - y);
        if under < 0.0 {
            return None;
        }
        let root = under.sqrt();
        // The one on the rising part of the curve, where the readings are.
        [(-self.b + root) / (2.0 * self.c), (-self.b - root) / (2.0 * self.c)]
            .into_iter()
            .filter(|x| x.is_finite() && *x >= 0.0)
            .min_by(f64::total_cmp)
    }
    fn text(&self) -> String {
        let r2 = format!(", R² = {}", round(self.r2, 4));
        if self.c.abs() < f64::EPSILON {
            format!("A = {} × c + {}{r2}", round(self.b, 6), round(self.a, 4))
        } else {
            format!("A = {} × c² + {} × c + {}{r2}", round(self.c, 9), round(self.b, 6), round(self.a, 4))
        }
    }
    fn scored(mut self, xs: &[f64], ys: &[f64]) -> Self {
        let my = mean(ys);
        let total: f64 = ys.iter().map(|y| (y - my).powi(2)).sum();
        let left: f64 = xs.iter().zip(ys).map(|(x, y)| (y - self.at(*x)).powi(2)).sum();
        self.r2 = if total > 0.0 { 1.0 - left / total } else { 1.0 };
        self
    }
}

fn line_fit(xs: &[f64], ys: &[f64]) -> Option<Fit> {
    let (mx, my) = (mean(xs), mean(ys));
    let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    if sxx <= 0.0 {
        return None;
    }
    let sxy: f64 = xs.iter().zip(ys).map(|(x, y)| (x - mx) * (y - my)).sum();
    let b = sxy / sxx;
    Some(Fit { a: my - b * mx, b, c: 0.0, r2: 0.0 }.scored(xs, ys))
}

/// a + b·x + c·x², by least squares (the normal equations, solved by elimination).
fn curve_fit(xs: &[f64], ys: &[f64]) -> Option<Fit> {
    if xs.len() < 3 {
        return line_fit(xs, ys);
    }
    let power = |p: i32| xs.iter().map(|x| x.powi(p)).sum::<f64>();
    let with = |p: i32| xs.iter().zip(ys).map(|(x, y)| x.powi(p) * y).sum::<f64>();
    let mut m = [
        [xs.len() as f64, power(1), power(2), with(0)],
        [power(1), power(2), power(3), with(1)],
        [power(2), power(3), power(4), with(2)],
    ];
    for i in 0..3 {
        let pivot = (i..3).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs()))?;
        m.swap(i, pivot);
        if m[i][i].abs() < 1e-12 {
            return line_fit(xs, ys);
        }
        for j in 0..3 {
            if j == i {
                continue;
            }
            let factor = m[j][i] / m[i][i];
            for k in i..4 {
                m[j][k] -= factor * m[i][k];
            }
        }
    }
    let (a, b, c) = (m[0][3] / m[0][0], m[1][3] / m[1][1], m[2][3] / m[2][2]);
    if ![a, b, c].iter().all(|v| v.is_finite()) {
        return line_fit(xs, ys);
    }
    Some(Fit { a, b, c, r2: 0.0 }.scored(xs, ys))
}
