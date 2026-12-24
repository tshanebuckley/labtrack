//! qPCR: what each cDNA's Ct values say about its genes, compared with a control condition.
//!
//! One cDNA is one **biological replicate**; the same cDNA and gene in several wells are its **technical
//! replicates**, which are averaged. ΔCt is the target gene against the reference genes of the same cDNA, ΔΔCt is
//! that against the mean of the control condition's cDNAs, and the fold change is 2^−ΔΔCt. Every bar is the mean
//! over the biological replicates of a condition, with each of them drawn as a point.
//!
//! With a standard curve instead (dilutions of a known quantity), it reports copies and the efficiency.

use labtrack_plugin_api::*;
use std::collections::BTreeMap;

labtrack_plugin_api::plugin!(run);

/// Technical replicates further apart than this are worth looking at again.
const SPREAD: f64 = 0.5;

struct Well {
    gene: String,
    sample: String,
    ct: f64,
    at: String,
}

/// One cDNA and one gene: its technical replicates.
#[derive(Default)]
struct Measured {
    cts: Vec<f64>,
    where_: Vec<String>,
}

fn run(job: Job) -> Outcome {
    let mut out = Outcome::default();
    let cell = |m: &Mark| -> String {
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

    // ---- what was measured
    let mut wells: Vec<Well> = vec![];
    let mut undetermined = vec![];
    for m in job.marks.iter().filter(|m| m.role == "ct") {
        let (gene, sample) = (m.get("gene").trim().to_string(), m.get("sample").to_string());
        if gene.is_empty() || sample.is_empty() {
            out.problems.push(format!("{}: say which gene and which cDNA it is.", cell(m)));
            continue;
        }
        match number(&text(m)) {
            Some(ct) => wells.push(Well { gene, sample, ct, at: cell(m) }),
            None => undetermined.push(format!("{} ({gene})", cell(m))),
        }
    }
    for m in job.marks.iter().filter(|m| m.role == "ntc") {
        if let Some(ct) = number(&text(m)).filter(|c| *c < 35.0) {
            out.problems.push(format!("{}: the no-template control amplified (Ct {}).", cell(m), round(ct, 1)));
        }
    }
    if wells.is_empty() {
        out.problems.push("No cells are marked as a Ct yet. Select the wells of one gene and cDNA, and mark them.".into());
        return out;
    }
    if !undetermined.is_empty() {
        out.notes.push(format!("No Ct in {}: left out.", undetermined.join(", ")));
    }

    // ---- the cDNAs, and what tells them apart
    // A person marks a cell with the code on the tube; the id is what a link to the sample carries. Either will do.
    let known: BTreeMap<&str, &Input> =
        job.inputs.iter().flat_map(|i| [(i.id.as_str(), i), (i.code.as_str(), i)]).filter(|(k, _)| !k.is_empty()).collect();
    let mut samples: Vec<String> = vec![];
    for w in &wells {
        if !samples.contains(&w.sample) {
            samples.push(w.sample.clone());
        }
    }
    let missing: Vec<&String> = samples.iter().filter(|s| !known.contains_key(s.as_str())).collect();
    if !missing.is_empty() {
        out.problems.push(format!("{} cDNA(s) are marked but aren't in this run any more.", missing.len()));
    }
    samples.retain(|s| known.contains_key(s.as_str()));
    let group_of = groups(&job, &samples, &known, &mut out);

    let mut genes: Vec<String> = vec![];
    for w in &wells {
        if !genes.contains(&w.gene) {
            genes.push(w.gene.clone());
        }
    }
    let references: Vec<String> = split(job.settings.get("reference_genes").map(String::as_str).unwrap_or(""))
        .into_iter()
        .filter_map(|r| genes.iter().find(|g| g.eq_ignore_ascii_case(&r)).cloned())
        .collect();
    let targets: Vec<String> = genes.iter().filter(|g| !references.contains(g)).cloned().collect();

    // ---- technical replicates
    let mut measured: BTreeMap<(String, String), Measured> = BTreeMap::new();
    for w in &wells {
        let m = measured.entry((w.sample.clone(), w.gene.clone())).or_default();
        m.cts.push(w.ct);
        m.where_.push(w.at.clone());
    }
    let spread = number(job.settings.get("max_spread").map(String::as_str).unwrap_or("")).unwrap_or(SPREAD);
    for ((sample, gene), m) in &measured {
        if let Some(s) = sd(&m.cts).filter(|s| *s > spread) {
            let code = known.get(sample.as_str()).map(|i| i.code.as_str()).unwrap_or("?");
            out.notes.push(format!(
                "{code} {gene}: the {} technical replicates are {} Ct apart (SD {}), more than {}.",
                m.cts.len(),
                round(m.cts.iter().cloned().fold(f64::MIN, f64::max) - m.cts.iter().cloned().fold(f64::MAX, f64::min), 2),
                round(s, 2),
                round(spread, 2)
            ));
        }
    }

    out.figures.push(Figure {
        name: "Genes".into(),
        value: genes.len().to_string(),
        note: if references.is_empty() { String::new() } else { format!("{} to compare against", references.join(", ")) },
    });
    let per_group = count_per_group(&samples, &group_of);
    out.figures.push(Figure {
        name: "Biological replicates".into(),
        value: per_group.iter().map(|(_, n)| n.to_string()).collect::<Vec<_>>().join(", "),
        note: format!("cDNAs per condition ({})", per_group.iter().map(|(g, _)| g.as_str()).collect::<Vec<_>>().join(", ")),
    });
    out.figures.push(Figure {
        name: "Technical replicates".into(),
        value: format!("{}–{}", measured.values().map(|m| m.cts.len()).min().unwrap_or(0), measured.values().map(|m| m.cts.len()).max().unwrap_or(0)),
        note: "wells per cDNA and gene".into(),
    });

    if job.settings.get("method").map(String::as_str) == Some("absolute") {
        absolute(&job, &measured, &known, &samples, &genes, &group_of, &mut out);
        return out;
    }
    relative(&job, &measured, &known, &samples, &targets, &references, &group_of, &mut out);
    out
}

/// Each cDNA's condition: the conditions that tell the cDNAs of this run apart, unless the settings name them.
fn groups(job: &Job, samples: &[String], known: &BTreeMap<&str, &Input>, out: &mut Outcome) -> BTreeMap<String, String> {
    let chosen = split(job.settings.get("group_by").map(String::as_str).unwrap_or(""));
    let mut ids: Vec<String> = vec![];
    if chosen.is_empty() {
        // Those that differ: what was the same for every cDNA says nothing about the difference between them.
        let mut all: Vec<String> = vec![];
        for s in samples {
            for c in &known[s.as_str()].conditions {
                if !all.contains(&c.id) {
                    all.push(c.id.clone());
                }
            }
        }
        for id in all {
            let mut seen: Vec<&str> = vec![];
            for s in samples {
                let text = known[s.as_str()].condition(&id);
                if !seen.contains(&text) {
                    seen.push(text);
                }
            }
            if seen.len() > 1 {
                ids.push(id);
            }
        }
    } else {
        ids = chosen;
    }
    // What a condition is called, taken from whichever cDNA was under it.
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
        let input = known[s.as_str()];
        let mut parts: Vec<String> = ids.iter().map(|id| input.condition(id)).filter(|t| !t.is_empty()).map(String::from).collect();
        if parts.is_empty() {
            // Under none of what tells the others apart: that absence is itself the group.
            parts = ids.iter().map(|id| format!("No {}", name_of(id))).collect();
        }
        let name = if parts.is_empty() { input.study.clone() } else { parts.join(" · ") };
        out_map.insert(s.clone(), if name.is_empty() { input.code.clone() } else { name });
    }
    if ids.is_empty() {
        out.notes.push("Every cDNA is of the same conditions, so they are grouped by study.".into());
    }
    out_map
}

fn count_per_group(samples: &[String], group_of: &BTreeMap<String, String>) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = vec![];
    for s in samples {
        let g = group_of.get(s).cloned().unwrap_or_default();
        match out.iter_mut().find(|(name, _)| *name == g) {
            Some((_, n)) => *n += 1,
            None => out.push((g, 1)),
        }
    }
    out
}

/// The groups in the order they are drawn: the control first, then as they came.
fn ordered(samples: &[String], group_of: &BTreeMap<String, String>, control: &str) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for s in samples {
        let g = group_of.get(s).cloned().unwrap_or_default();
        if !all.contains(&g) {
            all.push(g);
        }
    }
    let seen = all.clone();
    all.sort_by_key(|g| (g != control, seen.iter().position(|x| x == g).unwrap_or(0)));
    all
}

/// The condition everything is compared with: the setting, else one that reads like a control, else the first.
fn control_group(settings: &BTreeMap<String, String>, all: &[String]) -> String {
    if let Some(said) = settings.get("control").map(|s| s.trim()).filter(|s| !s.is_empty()) {
        if let Some(found) = all.iter().find(|g| g.eq_ignore_ascii_case(said)) {
            return found.clone();
        }
        if let Some(found) = all.iter().find(|g| g.to_lowercase().contains(&said.to_lowercase())) {
            return found.clone();
        }
    }
    let looks_like = |g: &&String| {
        let l = g.to_lowercase();
        ["mock", "control", "untreated", "vehicle", "uninfected"].iter().any(|w| l.contains(w))
    };
    all.iter().find(looks_like).or(all.first()).cloned().unwrap_or_default()
}

fn split(text: &str) -> Vec<String> {
    text.split([',', ';']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

fn mean_ct(measured: &BTreeMap<(String, String), Measured>, sample: &str, gene: &str) -> Option<f64> {
    measured.get(&(sample.to_string(), gene.to_string())).map(|m| mean(&m.cts))
}

#[allow(clippy::too_many_arguments)]
fn relative(
    job: &Job,
    measured: &BTreeMap<(String, String), Measured>,
    known: &BTreeMap<&str, &Input>,
    samples: &[String],
    targets: &[String],
    references: &[String],
    group_of: &BTreeMap<String, String>,
    out: &mut Outcome,
) {
    if references.is_empty() {
        out.problems.push("Name the gene (or genes) to compare against, such as GAPDH, under \"Reference genes\".".into());
        return;
    }
    if targets.is_empty() {
        out.problems.push("Every gene is a reference gene: there is nothing to compare.".into());
        return;
    }
    // ΔCt per cDNA and target gene.
    let mut dct: BTreeMap<(String, String), f64> = BTreeMap::new();
    for s in samples {
        let refs: Vec<f64> = references.iter().filter_map(|g| mean_ct(measured, s, g)).collect();
        if refs.len() < references.len() {
            let code = known[s.as_str()].code.as_str();
            out.problems.push(format!("{code} has no Ct for every reference gene, so it can't be compared."));
            continue;
        }
        let reference = mean(&refs);
        for g in targets {
            if let Some(ct) = mean_ct(measured, s, g) {
                dct.insert((s.clone(), g.clone()), ct - reference);
            }
        }
    }
    let all_groups = ordered(samples, group_of, "");
    let control = control_group(&job.settings, &all_groups);
    let groups_in_order = ordered(samples, group_of, &control);
    out.figures.push(Figure { name: "Compared with".into(), value: control.clone(), note: "the control condition".into() });

    // ΔΔCt against the mean of the control condition's cDNAs.
    let mut ddct: BTreeMap<(String, String), f64> = BTreeMap::new();
    for g in targets {
        let base: Vec<f64> = samples
            .iter()
            .filter(|s| group_of.get(*s).map(String::as_str) == Some(control.as_str()))
            .filter_map(|s| dct.get(&(s.clone(), g.clone())).copied())
            .collect();
        if base.is_empty() {
            out.problems.push(format!("{control} has no ΔCt for {g}, so nothing can be compared with it."));
            continue;
        }
        let base = mean(&base);
        for s in samples {
            if let Some(d) = dct.get(&(s.clone(), g.clone())) {
                ddct.insert((s.clone(), g.clone()), d - base);
            }
        }
    }

    // ---- what each cDNA gave
    let mut rows = vec![];
    for s in samples {
        let input = known[s.as_str()];
        for g in references.iter().chain(targets) {
            let Some(m) = measured.get(&(s.clone(), g.clone())) else { continue };
            let d = dct.get(&(s.clone(), g.clone()));
            let dd = ddct.get(&(s.clone(), g.clone()));
            rows.push(vec![
                input.code.clone(),
                group_of.get(s).cloned().unwrap_or_default(),
                g.clone(),
                m.cts.iter().map(|c| round(*c, 2)).collect::<Vec<_>>().join(", "),
                round(mean(&m.cts), 2),
                sd(&m.cts).map(|s| round(s, 2)).unwrap_or_else(|| "–".into()),
                d.map(|d| round(*d, 2)).unwrap_or_else(|| "–".into()),
                dd.map(|d| round(*d, 2)).unwrap_or_else(|| "–".into()),
                dd.map(|d| round(2f64.powf(-d), 2)).unwrap_or_else(|| "–".into()),
            ]);
        }
    }
    out.tables.push(Table {
        id: "per_cdna".into(),
        name: "Each cDNA".into(),
        columns: ["cDNA", "Condition", "Gene", "Ct of each well", "Mean Ct", "SD", "ΔCt", "ΔΔCt", "2^−ΔΔCt"].map(String::from).to_vec(),
        rows,
        note: "One row per cDNA and gene. ΔCt is against the reference genes of that cDNA.".into(),
    });

    // ---- the charts: a bar per condition and gene, with every biological replicate as a point
    let bars = |what: &dyn Fn(&str, &str) -> Option<f64>| -> Vec<Bar> {
        let mut bars = vec![];
        for group in &groups_in_order {
            for g in targets {
                let points: Vec<Point> = samples
                    .iter()
                    .filter(|s| group_of.get(*s).map(String::as_str) == Some(group.as_str()))
                    .filter_map(|s| Some(Point { value: what(s, g)?, label: known[s.as_str()].code.clone() }))
                    .collect();
                if points.is_empty() {
                    continue;
                }
                let values: Vec<f64> = points.iter().map(|p| p.value).collect();
                bars.push(Bar {
                    group: group.clone(),
                    series: g.clone(),
                    value: mean(&values),
                    error: sd(&values),
                    note: format!("{} biological replicate{}", values.len(), if values.len() == 1 { "" } else { "s" }),
                    points,
                });
            }
        }
        bars
    };
    let fold = |s: &str, g: &str| ddct.get(&(s.to_string(), g.to_string())).map(|d| 2f64.powf(-d));
    let dd = |s: &str, g: &str| ddct.get(&(s.to_string(), g.to_string())).copied();
    let d = |s: &str, g: &str| dct.get(&(s.to_string(), g.to_string())).copied();
    let error_name = "SD across the biological replicates".to_string();
    // The bar is 2^− the mean ΔΔCt, not the mean of the replicates' own fold changes: the mean of a ratio is
    // biased upwards, and the control would not come out at one. Each replicate's fold change is still a point.
    let mut fold_bars = bars(&fold);
    for b in &mut fold_bars {
        let dds: Vec<f64> = samples
            .iter()
            .filter(|s| group_of.get(*s).map(String::as_str) == Some(b.group.as_str()))
            .filter_map(|s| dd(s, &b.series))
            .collect();
        let m = mean(&dds);
        b.value = 2f64.powf(-m);
        // The SD of ΔΔCt makes a lopsided span on this scale; half of it is shown, and the ΔΔCt chart has it straight.
        b.error = sd(&dds).map(|e| (2f64.powf(-(m - e)) - 2f64.powf(-(m + e))) / 2.0);
    }
    out.charts.push(Chart {
        id: "fold".into(),
        name: "Fold change".into(),
        value_name: "2^−ΔΔCt".into(),
        note: format!("Against {control}. Each point is one cDNA."),
        bars: fold_bars,
        baseline: Some(1.0),
        log: true,
        error_name: "Half the span the ΔΔCt SD makes here, which is lopsided: the ΔΔCt chart has it straight".into(),
        ..Default::default()
    });
    out.charts.push(Chart {
        id: "ddct".into(),
        name: "ΔΔCt".into(),
        value_name: "ΔΔCt".into(),
        note: format!("Against {control}. Each point is one cDNA."),
        bars: bars(&dd),
        baseline: Some(0.0),
        error_name: error_name.clone(),
        ..Default::default()
    });
    out.charts.push(Chart {
        id: "dct".into(),
        name: "ΔCt".into(),
        value_name: format!("ΔCt (against {})", references.join(", ")),
        note: "Each point is one cDNA. A lower ΔCt is more of the gene.".into(),
        bars: bars(&d),
        error_name,
        ..Default::default()
    });
}

/// Copies from a standard curve: Ct against the log of a known quantity, one curve per gene.
fn absolute(
    job: &Job,
    measured: &BTreeMap<(String, String), Measured>,
    known: &BTreeMap<&str, &Input>,
    samples: &[String],
    genes: &[String],
    group_of: &BTreeMap<String, String>,
    out: &mut Outcome,
) {
    let text = |m: &Mark| job.values.get(m.row).and_then(|r| r.get(m.col)).cloned().unwrap_or_default();
    let mut standards: BTreeMap<String, Vec<(f64, f64)>> = BTreeMap::new(); // gene -> (quantity, Ct)
    for m in job.marks.iter().filter(|m| m.role == "standard") {
        let gene = m.get("gene").trim().to_string();
        match (number(m.get("quantity")), number(&text(m))) {
            (Some(q), Some(ct)) if q > 0.0 => standards.entry(gene).or_default().push((q, ct)),
            (None, _) => out.problems.push(format!("A standard of {gene} has no quantity.")),
            _ => {}
        }
    }
    if standards.is_empty() {
        out.problems.push("Mark the dilutions of the standard, each with how much is in it, to work out copies.".into());
        return;
    }
    let mut rows = vec![];
    let mut quantities: BTreeMap<(String, String), f64> = BTreeMap::new();
    for gene in genes {
        let Some(points) = standards.get(gene) else {
            out.problems.push(format!("{gene} has no standard curve."));
            continue;
        };
        if points.len() < 3 {
            out.problems.push(format!("{gene}: a standard curve needs at least three dilutions."));
            continue;
        }
        let xs: Vec<f64> = points.iter().map(|(q, _)| q.log10()).collect();
        let ys: Vec<f64> = points.iter().map(|(_, c)| *c).collect();
        let Some(fit) = line(&xs, &ys) else { continue };
        let efficiency = (10f64.powf(-1.0 / fit.slope) - 1.0) * 100.0;
        out.figures.push(Figure {
            name: format!("{gene} efficiency"),
            value: format!("{}%", round(efficiency, 0)),
            note: format!("slope {}, R² {}", round(fit.slope, 2), round(fit.r2, 4)),
        });
        if !(80.0..=120.0).contains(&efficiency) {
            out.notes.push(format!("{gene}: an efficiency of {}% is outside the usual 90–110%.", round(efficiency, 0)));
        }
        for s in samples {
            if let Some(ct) = mean_ct(measured, s, gene) {
                quantities.insert((s.clone(), gene.clone()), 10f64.powf((ct - fit.intercept) / fit.slope));
            }
        }
        let mut curve = Curve {
            x_name: "Quantity".into(),
            y_name: "Ct".into(),
            log_x: true,
            fit_text: format!("Ct = {} × log10(q) + {}, R² = {}", round(fit.slope, 3), round(fit.intercept, 2), round(fit.r2, 4)),
            points: points.iter().map(|(q, c)| Dot { x: *q, y: *c, label: round(*q, 0) }).collect(),
            ..Default::default()
        };
        let (lo, hi) = (xs.iter().cloned().fold(f64::MAX, f64::min), xs.iter().cloned().fold(f64::MIN, f64::max));
        curve.fit = [lo, hi].iter().map(|x| Dot { x: 10f64.powf(*x), y: fit.slope * x + fit.intercept, label: String::new() }).collect();
        curve.unknowns = samples
            .iter()
            .filter_map(|s| {
                let q = quantities.get(&(s.clone(), gene.clone()))?;
                Some(Dot { x: *q, y: mean_ct(measured, s, gene)?, label: known[s.as_str()].code.clone() })
            })
            .collect();
        out.charts.push(Chart {
            id: format!("curve_{gene}"),
            name: format!("{gene}: standard curve"),
            note: "The dilutions of the standard, and where each cDNA falls on the line.".into(),
            curve: Some(curve),
            ..Default::default()
        });
    }
    for s in samples {
        for gene in genes {
            if let Some(q) = quantities.get(&(s.clone(), gene.clone())) {
                rows.push(vec![
                    known[s.as_str()].code.clone(),
                    group_of.get(s).cloned().unwrap_or_default(),
                    gene.clone(),
                    round(mean_ct(measured, s, gene).unwrap_or(f64::NAN), 2),
                    round(*q, 1),
                ]);
            }
        }
    }
    out.tables.push(Table {
        id: "copies".into(),
        name: "Each cDNA".into(),
        columns: ["cDNA", "Condition", "Gene", "Mean Ct", "Quantity"].map(String::from).to_vec(),
        rows,
        note: "From each gene's standard curve.".into(),
    });
    let groups_in_order = ordered(samples, group_of, "");
    let mut bars = vec![];
    for group in &groups_in_order {
        for gene in genes {
            let points: Vec<Point> = samples
                .iter()
                .filter(|s| group_of.get(*s).map(String::as_str) == Some(group.as_str()))
                .filter_map(|s| Some(Point { value: *quantities.get(&(s.clone(), gene.clone()))?, label: known[s.as_str()].code.clone() }))
                .collect();
            if points.is_empty() {
                continue;
            }
            let values: Vec<f64> = points.iter().map(|p| p.value).collect();
            bars.push(Bar { group: group.clone(), series: gene.clone(), value: mean(&values), error: sd(&values), points, note: String::new() });
        }
    }
    out.charts.push(Chart {
        id: "quantity".into(),
        name: "Quantity".into(),
        value_name: "Copies".into(),
        note: "Each point is one cDNA.".into(),
        bars,
        log: true,
        error_name: "SD across the biological replicates".into(),
        ..Default::default()
    });
}

struct Fit {
    slope: f64,
    intercept: f64,
    r2: f64,
}

/// Least squares through the points; none where every x is the same.
fn line(xs: &[f64], ys: &[f64]) -> Option<Fit> {
    let (mx, my) = (mean(xs), mean(ys));
    let sxx: f64 = xs.iter().map(|x| (x - mx).powi(2)).sum();
    if sxx <= 0.0 {
        return None;
    }
    let sxy: f64 = xs.iter().zip(ys).map(|(x, y)| (x - mx) * (y - my)).sum();
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    let total: f64 = ys.iter().map(|y| (y - my).powi(2)).sum();
    let left: f64 = xs.iter().zip(ys).map(|(x, y)| (y - (slope * x + intercept)).powi(2)).sum();
    Some(Fit { slope, intercept, r2: if total > 0.0 { 1.0 - left / total } else { 1.0 } })
}
