//! Plaque assay: plaques counted in wells of a dilution series, turned into infectious units per millilitre.
//!
//! A well holds a known volume of a known dilution, so each countable well says
//! `PFU/mL = plaques ÷ (volume in mL × dilution)`. Wells of the same supernatant and dilution are replicates and
//! are averaged. Where more than one dilution is countable, their titres are averaged in powers of ten, because
//! a titre is a ratio: the mean of 1×10⁵ and 1×10⁷ is 1×10⁶, not 5×10⁶.
//!
//! What counts as countable is a setting: too few plaques and the count is mostly chance, too many and they run
//! together and are undercounted.

use labtrack_plugin_api::*;
use std::collections::BTreeMap;

plugin!(run);

/// One well that was counted.
struct Well {
    sample: String,
    dilution: f64,
    count: f64,
    over: bool,
    where_: String,
}

/// How dilute a well is, as a fraction of the neat supernatant.
///
/// A plain number is the power of ten it was diluted by, which is how people say it ("the minus four"). The
/// other ways of writing it are taken as well: `1e-4`, `10^-4`, `1:10000`, `0.0001`.
fn dilution_of(text: &str) -> Option<f64> {
    let t = text.trim().replace(' ', "").replace('−', "-").to_lowercase();
    if t.is_empty() {
        return None;
    }
    if let Some(rest) = t.strip_prefix("1:").or_else(|| t.strip_prefix("1/")) {
        let n = number(rest)?;
        return (n > 0.0).then(|| 1.0 / n);
    }
    if let Some(rest) = t.split_once("^-").map(|(_, r)| r) {
        return Some(10f64.powf(-number(rest)?));
    }
    let n = number(&t)?;
    match n {
        n if n < 0.0 => Some(10f64.powf(n)),      // -4
        n if n <= 24.0 && n.fract() == 0.0 => Some(10f64.powf(-n)), // 4
        n if n > 0.0 && n <= 1.0 => Some(n),      // 0.0001
        n if n > 1.0 => Some(1.0 / n),            // 10000
        _ => None,
    }
}

fn setting(job: &Job, key: &str, fallback: f64) -> f64 {
    number(job.settings.get(key).map(String::as_str).unwrap_or("")).filter(|v| *v > 0.0).unwrap_or(fallback)
}

pub fn run(job: Job) -> Outcome {
    let mut out = Outcome::default();
    let letters = |col: usize| {
        let mut n = col + 1;
        let mut name = String::new();
        while n > 0 {
            let r = (n - 1) % 26;
            name.insert(0, (b'A' + r as u8) as char);
            n = (n - 1) / 26;
        }
        name
    };
    let cell = |m: &Mark| format!("{}{}", letters(m.col), m.row + 1);
    let text = |m: &Mark| job.values.get(m.row).and_then(|r| r.get(m.col)).cloned().unwrap_or_default();

    let volume_ul = setting(&job, "volume", 250.0);
    let volume = volume_ul / 1000.0;
    let low = setting(&job, "countable_low", 5.0);
    let high = setting(&job, "countable_high", 150.0);
    let unit = job.settings.get("unit").cloned().unwrap_or_else(|| "PFU".into());

    // ---- the wells
    let mut wells: Vec<Well> = vec![];
    for m in &job.marks {
        let written = text(m);
        match m.role.as_str() {
            "count" => {
                let sample = m.get("sample").to_string();
                if sample.is_empty() {
                    out.problems.push(format!("{}: say which supernatant is in this well.", cell(m)));
                    continue;
                }
                let Some(dilution) = dilution_of(m.get("dilution")) else {
                    out.problems.push(format!("{}: say how dilute this well is (4 for the minus four).", cell(m)));
                    continue;
                };
                // Too many to count is a reading, not a number: it says the titre is above this well.
                let over = matches!(written.trim().to_lowercase().as_str(), "tntc" | "tmtc" | "lawn" | "confluent" | ">");
                let Some(count) = number(&written).filter(|c| *c >= 0.0) else {
                    if !over {
                        out.notes.push(format!("{}: no number to read.", cell(m)));
                        continue;
                    }
                    wells.push(Well { sample, dilution, count: f64::INFINITY, over: true, where_: cell(m) });
                    continue;
                };
                wells.push(Well { sample, dilution, count, over, where_: cell(m) });
            }
            "uninfected" => {
                if number(&written).is_some_and(|c| c > 0.0) {
                    out.problems.push(format!("{}: plaques in a well that had no virus ({written}).", cell(m)));
                }
            }
            _ => {}
        }
    }
    if wells.is_empty() {
        out.problems.push("Mark the wells that were counted, each with its supernatant and how dilute it is.".into());
        return out;
    }

    // ---- the samples, and what tells them apart
    let known: BTreeMap<&str, &Input> =
        job.inputs.iter().flat_map(|i| [(i.id.as_str(), i), (i.code.as_str(), i)]).filter(|(k, _)| !k.is_empty()).collect();
    let mut samples: Vec<String> = vec![];
    for w in &wells {
        if !samples.contains(&w.sample) {
            samples.push(w.sample.clone());
        }
    }
    let missing = samples.iter().filter(|s| !known.contains_key(s.as_str())).count();
    if missing > 0 {
        out.problems.push(format!("{missing} supernatant(s) are marked but aren't on this plate any more."));
    }
    samples.retain(|s| known.contains_key(s.as_str()));
    let code = |id: &str| known.get(id).map(|i| i.code.clone()).unwrap_or_else(|| id.to_string());
    let group_of = groups(&job, &samples, &known, &mut out);

    // ---- each supernatant at each dilution
    let mut rows = vec![];
    let mut titres: BTreeMap<String, f64> = BTreeMap::new();
    let mut spread: Vec<String> = vec![];
    for sample in &samples {
        let mut dilutions: Vec<f64> = wells.iter().filter(|w| w.sample == *sample).map(|w| w.dilution).collect();
        dilutions.sort_by(|a, b| b.total_cmp(a));
        dilutions.dedup();
        let mut usable: Vec<f64> = vec![];
        for d in &dilutions {
            let mine: Vec<&Well> = wells.iter().filter(|w| w.sample == *sample && w.dilution == *d).collect();
            let counted: Vec<f64> = mine.iter().filter(|w| !w.over).map(|w| w.count).collect();
            let over = mine.iter().any(|w| w.over);
            let mean_count = mean(&counted);
            let titre = (!counted.is_empty()).then(|| mean_count / (volume * d));
            let countable = !counted.is_empty() && !over && mean_count >= low && mean_count <= high;
            if countable {
                usable.push(titre.unwrap_or(0.0));
            }
            rows.push(vec![
                code(sample),
                format!("1:{}", round(1.0 / d, 0)),
                match over {
                    true => format!("{} too many to count", mine.len()),
                    false => mine.iter().map(|w| round(w.count, 0)).collect::<Vec<_>>().join(", "),
                },
                round(mean_count, 1),
                sd(&counted).map(|s| round(s, 1)).unwrap_or_else(|| "–".into()),
                titre.map(|t| in_powers(t)).unwrap_or_else(|| "–".into()),
                match (countable, over, counted.is_empty()) {
                    (true, _, _) => "counted".into(),
                    (_, true, _) => "too many".into(),
                    (_, _, true) => "–".into(),
                    _ if mean_count < low => "too few".into(),
                    _ => "too many".into(),
                },
            ]);
            // Wells of one dilution that disagree badly are worth a second look.
            if counted.len() > 1
                && let Some(s) = sd(&counted)
                && mean_count > 0.0
                && s / mean_count > 0.5
            {
                spread.push(format!(
                    "{} at 1:{}: the wells are far apart ({})",
                    code(sample),
                    round(1.0 / d, 0),
                    mine.iter().map(|w| format!("{} in {}", round(w.count, 0), w.where_)).collect::<Vec<_>>().join(", ")
                ));
            }
        }
        match usable.is_empty() {
            true => out.notes.push(format!(
                "{}: no dilution had between {} and {} plaques, so its titre can't be read off this plate.",
                code(sample),
                round(low, 0),
                round(high, 0)
            )),
            // In powers of ten, because a titre is a ratio.
            false => {
                let logs: Vec<f64> = usable.iter().filter(|t| **t > 0.0).map(|t| t.log10()).collect();
                if !logs.is_empty() {
                    titres.insert(sample.clone(), 10f64.powf(mean(&logs)));
                }
            }
        }
    }
    out.notes.extend(spread);
    out.tables.push(Table {
        id: "wells".into(),
        name: "Each dilution".into(),
        columns: ["Supernatant", "Dilution", "Plaques", "Mean", "SD", format!("{unit}/mL").as_str(), "Used"].map(String::from).to_vec(),
        rows,
        note: format!("{volume_ul} µL a well. A dilution counts when it has between {} and {} plaques.", round(low, 0), round(high, 0)),
    });

    // ---- what each supernatant came to
    let mut each = vec![];
    for sample in &samples {
        let Some(titre) = titres.get(sample) else { continue };
        each.push(vec![
            code(sample),
            known.get(sample.as_str()).map(|i| conditions(i)).unwrap_or_default(),
            in_powers(*titre),
            round(titre.log10(), 2),
        ]);
    }
    out.tables.push(Table {
        id: "titres".into(),
        name: "Each supernatant".into(),
        columns: ["Supernatant", "What it is of", format!("{unit}/mL").as_str(), format!("log10 {unit}/mL").as_str()]
            .map(String::from)
            .to_vec(),
        rows: each,
        note: "Averaged in powers of ten over the dilutions that were countable.".into(),
    });

    out.figures.push(Figure { name: "Supernatants".into(), value: titres.len().to_string(), note: String::new() });
    out.figures.push(Figure { name: "Each well".into(), value: format!("{volume_ul} µL"), note: String::new() });
    out.figures.push(Figure {
        name: "Counted between".into(),
        value: format!("{} and {}", round(low, 0), round(high, 0)),
        note: String::new(),
    });

    // ---- the chart: a bar for each condition, a point for each supernatant
    let mut groups_in_order: Vec<String> = vec![];
    for s in &samples {
        if let Some(g) = group_of.get(s)
            && !groups_in_order.contains(g)
        {
            groups_in_order.push(g.clone());
        }
    }
    let mut bars = vec![];
    for group in &groups_in_order {
        let points: Vec<Point> = samples
            .iter()
            .filter(|s| group_of.get(*s).map(String::as_str) == Some(group.as_str()))
            .filter_map(|s| Some(Point { value: *titres.get(s)?, label: code(s) }))
            .collect();
        if points.is_empty() {
            continue;
        }
        // The mean of a titre is taken in powers of ten too, and so is its spread.
        let logs: Vec<f64> = points.iter().map(|p| p.value.log10()).collect();
        let middle = mean(&logs);
        bars.push(Bar {
            group: group.clone(),
            series: unit.clone(),
            value: 10f64.powf(middle),
            error: sd(&logs).map(|s| 10f64.powf(middle + s) - 10f64.powf(middle)),
            note: format!("{} supernatant{}", points.len(), if points.len() == 1 { "" } else { "s" }),
            points,
        });
    }
    out.charts.push(Chart {
        id: "titre".into(),
        name: "Titre".into(),
        value_name: format!("{unit}/mL"),
        note: "Each point is one supernatant.".into(),
        bars,
        log: true,
        error_name: "Mean ± SD in powers of ten".into(),
        ..Default::default()
    });
    out
}

/// A titre as people write it: 3.2 × 10⁶.
fn in_powers(v: f64) -> String {
    if v <= 0.0 || !v.is_finite() {
        return "–".into();
    }
    let power = v.log10().floor();
    let front = v / 10f64.powf(power);
    format!("{} × 10^{}", round(front, 1), power as i64)
}

/// What tells the supernatants apart: the conditions named in the settings, else those that differ between them.
fn groups(job: &Job, samples: &[String], known: &BTreeMap<&str, &Input>, out: &mut Outcome) -> BTreeMap<String, String> {
    let named: Vec<String> = job
        .settings
        .get("group_by")
        .map(|t| t.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    let mut ids: Vec<String> = named.clone();
    if ids.is_empty() {
        // Those that are not the same for every supernatant on the plate. A condition one of them was never
        // under counts as differing: acyclovir on one and not the other is the whole difference between them.
        let mut all: Vec<String> = vec![];
        for s in samples {
            let Some(input) = known.get(s.as_str()) else { continue };
            for c in &input.conditions {
                if !all.contains(&c.id) {
                    all.push(c.id.clone());
                }
            }
        }
        for id in all {
            let mut seen: Vec<&str> = vec![];
            for s in samples {
                let text = known.get(s.as_str()).map(|i| i.condition(&id)).unwrap_or("");
                if !seen.contains(&text) {
                    seen.push(text);
                }
            }
            if seen.len() > 1 {
                ids.push(id);
            }
        }
    }
    // What a condition is called, taken from whichever sample was under it.
    let name_of = |id: &str| -> String {
        samples
            .iter()
            .filter_map(|s| known.get(s.as_str()))
            .flat_map(|i| &i.conditions)
            .find(|c| c.id == id)
            .map(|c| c.name.to_lowercase())
            .unwrap_or_else(|| id.replace('_', " "))
    };
    let mut out_map = BTreeMap::new();
    for s in samples {
        let Some(input) = known.get(s.as_str()) else { continue };
        let mut parts: Vec<String> = vec![];
        for id in &ids {
            match input.conditions.iter().find(|c| c.id == *id) {
                Some(c) => parts.push(c.text.clone()),
                // Never under it at all, which is itself what tells this one from the others.
                None => parts.push(format!("No {}", name_of(id))),
            }
        }
        let name = match parts.is_empty() {
            true => input.study.clone(),
            false => parts.join(" · "),
        };
        out_map.insert(s.clone(), name);
    }
    if ids.is_empty() {
        out.notes.push("Every supernatant is of the same conditions, so they are grouped by study.".into());
    }
    out_map
}

/// The conditions of a supernatant, for the table.
fn conditions(input: &Input) -> String {
    input.conditions.iter().map(|c| c.text.clone()).collect::<Vec<_>>().join(", ")
}
