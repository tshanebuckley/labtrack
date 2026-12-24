//! The analyses that come with labtrack, over made-up plates whose answers are known.

use labtrack_core::plugin::{self, Input, Job, Mark, Outcome, Plugins};
use std::collections::BTreeMap;

fn plugins() -> Plugins {
    let p = Plugins::load(std::path::Path::new("/nowhere"));
    assert_eq!(p.problems, Vec::<String>::new());
    p
}
fn mark(row: usize, col: usize, role: &str, values: &[(&str, &str)]) -> Mark {
    Mark { row, col, role: role.into(), values: values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }
}
fn settings(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}
fn cdna(id: &str, code: &str, condition: &str) -> Input {
    Input {
        id: id.into(),
        code: code.into(),
        study: "Antiviral".into(),
        label: String::new(),
        conditions: vec![
            plugin::Was { id: "cell_line".into(), name: "Cell line".into(), text: "KOLF2.1J".into() },
            plugin::Was { id: "virus_infection".into(), name: "Virus infection".into(), text: condition.into() },
        ],
    }
}
fn bar<'a>(out: &'a Outcome, chart: &str, group: &str, series: &str) -> &'a plugin::Bar {
    let c = out.charts.iter().find(|c| c.id == chart).unwrap_or_else(|| panic!("no chart {chart}: {:?}", out.problems));
    c.bars.iter().find(|b| b.group == group && b.series == series).unwrap_or_else(|| {
        panic!("no bar {group}/{series} in {chart}: {:?}", c.bars.iter().map(|b| (&b.group, &b.series)).collect::<Vec<_>>())
    })
}
fn near(got: f64, want: f64, within: f64, what: &str) {
    assert!((got - want).abs() < within, "{what}: {got} is not {want}");
}

/// Three cDNAs per condition, three wells each, with Ct values whose answer can be worked out in the head:
/// GAPDH is 20 everywhere; ICP27 is 30 in the mock and 27 when infected, so ΔCt is 10 and 7, ΔΔCt is −3,
/// and the fold change is 2³ = 8.
fn qpcr_job(method: &str) -> Job {
    let mut values = vec![];
    let mut marks = vec![];
    let mut inputs = vec![];
    values.push(vec!["Well".into(), "Ct".into()]); // an instrument's header line, which nothing marks
    for (i, (condition, icp27)) in
        [("Mock", 30.0), ("Mock", 30.0), ("Mock", 30.0), ("HSV1 KOS MOI 0.1", 27.0), ("HSV1 KOS MOI 0.1", 27.0), ("HSV1 KOS MOI 0.1", 27.0)]
            .into_iter()
            .enumerate()
    {
        let id = format!("cdna-{i}");
        inputs.push(cdna(&id, &format!("CD-000{}", i + 1), condition));
        for (gene, ct) in [("GAPDH", 20.0), ("ICP27", icp27)] {
            for (r, offset) in [(1, -0.1), (2, 0.0), (3, 0.1)] {
                let row = values.len();
                values.push(vec![format!("{gene} {}", i + 1), format!("{:.2}", ct + offset)]);
                marks.push(mark(row, 1, "ct", &[("gene", gene), ("sample", &id), ("replicate", &r.to_string())]));
            }
        }
    }
    Job { values, marks, settings: settings(&[("method", method), ("reference_genes", "GAPDH")]), inputs }
}

#[test]
fn qpcr_works_out_the_fold_change_against_the_control() {
    let plugins = plugins();
    let qpcr = plugins.get("qpcr").expect("the qPCR analysis");
    assert!(qpcr.analyses("qpcr_run") && !qpcr.analyses("bca_run"));
    let out = plugin::run(qpcr, &qpcr_job("relative")).unwrap();
    assert_eq!(out.problems, Vec::<String>::new());

    // The control is found by its name; the infected condition is 8 times as much.
    near(bar(&out, "fold", "Mock", "ICP27").value, 1.0, 1e-9, "mock fold");
    let infected = bar(&out, "fold", "HSV1 KOS MOI 0.1", "ICP27");
    near(infected.value, 8.0, 1e-9, "infected fold");
    near(infected.error.unwrap(), 0.0, 1e-9, "no spread between the replicates");
    assert_eq!(infected.points.len(), 3, "one point per biological replicate");
    assert_eq!(infected.points[0].label, "CD-0004");
    near(bar(&out, "dct", "Mock", "ICP27").value, 10.0, 1e-9, "ΔCt in the mock");
    near(bar(&out, "ddct", "HSV1 KOS MOI 0.1", "ICP27").value, -3.0, 1e-9, "ΔΔCt");
    // The reference gene is not a bar of its own, and the chart has no bar for it.
    assert!(!out.charts.iter().any(|c| c.bars.iter().any(|b| b.series == "GAPDH")));
    let table = out.tables.iter().find(|t| t.id == "per_cdna").unwrap();
    assert_eq!(table.rows.len(), 12, "6 cDNAs × 2 genes");
    assert!(table.rows.iter().any(|r| r[0] == "CD-0004" && r[2] == "ICP27" && r[6] == "7" && r[8] == "8"));
    assert_eq!(out.figures.iter().find(|f| f.name == "Compared with").unwrap().value, "Mock");
    assert!(out.figures.iter().any(|f| f.name == "Technical replicates" && f.value == "3–3"));

    // What is in the way is said, not guessed at.
    let mut job = qpcr_job("relative");
    job.settings.insert("reference_genes".into(), String::new());
    assert!(plugin::run(qpcr, &job).unwrap().problems[0].contains("Name the gene"));
    let mut job = qpcr_job("relative");
    job.marks.clear();
    assert!(plugin::run(qpcr, &job).unwrap().problems[0].contains("No cells are marked"));
    // A well that didn't amplify is left out, not read as zero.
    let mut job = qpcr_job("relative");
    job.values[2][1] = "Undetermined".into();
    let out = plugin::run(qpcr, &job).unwrap();
    assert!(out.notes.iter().any(|n| n.contains("No Ct in B3")), "{:?}", out.notes);
    near(bar(&out, "fold", "HSV1 KOS MOI 0.1", "ICP27").value, 8.0, 0.1, "one well short, the same answer");
    // A no-template control that amplified.
    let mut job = qpcr_job("relative");
    job.values.push(vec!["NTC".into(), "28.4".into()]);
    job.marks.push(mark(job.values.len() - 1, 1, "ntc", &[("gene", "ICP27")]));
    assert!(plugin::run(qpcr, &job).unwrap().problems[0].contains("no-template control amplified"));
    // Technical replicates that disagree.
    let mut job = qpcr_job("relative");
    job.values[1][1] = "23.00".into();
    assert!(plugin::run(qpcr, &job).unwrap().notes.iter().any(|n| n.contains("technical replicates are")));
}

#[test]
fn qpcr_counts_copies_from_a_standard_curve() {
    let plugins = plugins();
    let qpcr = plugins.get("qpcr").unwrap();
    let mut job = qpcr_job("absolute");
    // A tenfold series: ten times as much is 3.3219 Ct earlier, which is an efficiency of exactly 100%.
    for (i, copies) in [1e6, 1e5, 1e4, 1e3].into_iter().enumerate() {
        // Ten times less is 3.3219 cycles later: an efficiency of exactly 100%.
        let ct = 20.0 - (copies / 1e6f64).log10() * std::f64::consts::LOG2_10;
        let row = job.values.len();
        job.values.push(vec![format!("STD {i}"), format!("{ct:.4}")]);
        job.marks.push(mark(row, 1, "standard", &[("gene", "ICP27"), ("quantity", &format!("{copies}"))]));
        let row = job.values.len();
        job.values.push(vec![format!("STD G {i}"), format!("{ct:.4}")]);
        job.marks.push(mark(row, 1, "standard", &[("gene", "GAPDH"), ("quantity", &format!("{copies}"))]));
    }
    let out = plugin::run(qpcr, &job).unwrap();
    assert_eq!(out.problems, Vec::<String>::new());
    let efficiency = out.figures.iter().find(|f| f.name == "ICP27 efficiency").unwrap();
    assert_eq!(efficiency.value, "100%");
    // The standard is 10^6 copies at Ct 20, and the infected cDNAs are at 27: 2^-7 of it.
    let infected = bar(&out, "quantity", "HSV1 KOS MOI 0.1", "ICP27");
    near(infected.value, 1e6 * 2f64.powf(-7.0), 1e3, "copies when infected");
    assert!(out.charts.iter().any(|c| c.id == "curve_ICP27" && c.curve.as_ref().is_some_and(|c| c.points.len() == 4)));
}

/// Standards whose absorbance is exactly 0.1 + 0.001 × c, so every number has an exact answer.
fn bca_job(fit: &str) -> Job {
    let mut values = vec![vec!["Plate".into()]];
    let mut marks = vec![];
    for (i, conc) in [0.0, 125.0, 250.0, 500.0, 1000.0, 2000.0].into_iter().enumerate() {
        let row = values.len();
        values.push(vec![format!("STD {i}"), format!("{:.4}", 0.1 + 0.001 * conc)]);
        let role = if conc == 0.0 { "blank" } else { "standard" };
        marks.push(mark(row, 1, role, &[("conc", &format!("{conc}"))]));
    }
    // 0.6 is 500 µg/mL on the curve; diluted ten times, the lysate is 5000 µg/mL.
    let mut inputs = vec![];
    for (i, (a, dilution)) in [(0.6, "10"), (0.35, "1")].into_iter().enumerate() {
        let id = format!("lysate-{i}");
        inputs.push(Input { id: id.clone(), code: format!("PL-000{}", i + 1), study: "Antiviral".into(), ..Default::default() });
        for r in 1..=2 {
            let row = values.len();
            values.push(vec![format!("{id} {r}"), format!("{a:.4}")]);
            marks.push(mark(row, 1, "sample", &[("sample", &id), ("dilution", dilution), ("replicate", &r.to_string())]));
        }
    }
    Job { values, marks, settings: settings(&[("fit", fit), ("target_ug", "20"), ("target_volume", "30")]), inputs }
}

#[test]
fn bca_reads_concentrations_off_the_standard_curve() {
    let plugins = plugins();
    let bca = plugins.get("bca").expect("the BCA analysis");
    let out = plugin::run(bca, &bca_job("linear")).unwrap();
    assert_eq!(out.problems, Vec::<String>::new());
    assert_eq!(out.figures.iter().find(|f| f.name == "R²").unwrap().value, "1");
    assert_eq!(out.figures.iter().find(|f| f.name == "Blank").unwrap().value, "0.1");
    let table = out.tables.iter().find(|t| t.id == "lysates").unwrap();
    // code, of, wells, mean A, dilution, concentration, load, buffer
    assert_eq!(table.rows[0][4], "×10");
    assert_eq!(table.rows[0][5], "5000", "0.6 − blank is 500 µg/mL, ten times diluted");
    assert_eq!(table.rows[0][6], "4", "20 µg of 5 µg/µL");
    assert_eq!(table.rows[0][7], "26", "the rest of the 30 µL");
    assert_eq!(table.rows[1][5], "250");
    // The curve is drawn with the standards, the line and the lysates on it.
    let curve = out.charts.iter().find(|c| c.id == "curve").unwrap().curve.as_ref().unwrap();
    assert_eq!((curve.points.len(), curve.unknowns.len()), (5, 2));
    assert!(curve.fit_text.starts_with("A = 0.001 × c + 0"), "{}", curve.fit_text);

    // A quadratic through the same points is the same line, and says so.
    let out = plugin::run(bca, &bca_job("quadratic")).unwrap();
    assert_eq!(out.tables[0].rows[0][5], "5000");
    // Too few standards, and a lysate darker than them all.
    let mut job = bca_job("linear");
    job.marks.retain(|m| m.role != "standard" || m.get("conc") == "125");
    assert!(plugin::run(bca, &job).unwrap().problems[0].contains("at least three standards"));
    let mut job = bca_job("linear");
    job.values[8][1] = "4.5".into();
    let out = plugin::run(bca, &job).unwrap();
    assert!(out.notes.iter().any(|n| n.contains("darker than the strongest standard")), "{:?}", out.notes);
}

/// A curve that bends the way a real BCA does. A quadratic has two roots, and only the lower one is on the part
/// of the curve the readings are on; these numbers come from fitting the same points with numpy.
#[test]
fn bca_follows_a_curve_that_bends() {
    let plugins = plugins();
    let bca = plugins.get("bca").unwrap();
    let (mut values, mut marks) = (vec![vec!["Plate".into()]], vec![]);
    let absorbance = |c: f64| 0.08 + 0.00095 * c - 1.6e-7 * c * c;
    for conc in [0.0, 25.0, 125.0, 250.0, 500.0, 750.0, 1000.0, 1500.0, 2000.0] {
        let row = values.len();
        values.push(vec![format!("STD {conc}"), format!("{:.6}", absorbance(conc))]);
        marks.push(mark(row, 1, if conc == 0.0 { "blank" } else { "standard" }, &[("conc", &format!("{conc}"))]));
    }
    let blank = absorbance(0.0);
    let mut inputs = vec![];
    // Absorbance after the blank -> the concentration numpy reads off the same fit.
    for (i, (a, want)) in [(0.20, 218.5724), (0.82, 1048.2093), (1.20, 1822.6799)].into_iter().enumerate() {
        let id = format!("lysate-{i}");
        inputs.push(Input { id: id.clone(), code: format!("PL-{want:.0}"), ..Default::default() });
        let row = values.len();
        values.push(vec![id.clone(), format!("{:.6}", a + blank)]);
        marks.push(mark(row, 1, "sample", &[("sample", &id)]));
    }
    let job = Job { values, marks, settings: settings(&[("fit", "quadratic")]), inputs };
    let out = plugin::run(bca, &job).unwrap();
    assert_eq!(out.problems, Vec::<String>::new());
    assert_eq!(out.figures.iter().find(|f| f.name == "R²").unwrap().value, "1");
    for row in &out.tables[0].rows {
        let want: f64 = row[0].trim_start_matches("PL-").parse().unwrap();
        let got: f64 = row[5].parse().unwrap();
        near(got, want, 0.5, &row[0]);
    }
    // The other root (over 4800 µg/mL) is never the answer.
    assert!(out.tables[0].rows.iter().all(|r| r[5].parse::<f64>().unwrap() < 2500.0));
}

#[test]
fn an_analysis_that_isnt_one_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("plugins/mine");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plugin.yaml"), "id: mine\nversion: 1\nname: Mine\nroles: [{id: x, name: X}]\n").unwrap();
    std::fs::write(dir.join("analysis.wasm"), b"not a module").unwrap();
    let plugins = Plugins::load(tmp.path());
    assert!(plugins.problems[0].contains("isn't a WebAssembly module"), "{:?}", plugins.problems);
    assert_eq!(plugins.all.len(), 2, "the built-in ones are still there");
    // A module that does nothing a plugin should.
    std::fs::write(dir.join("analysis.wasm"), b"\0asm\x01\0\0\0").unwrap();
    let plugins = Plugins::load(tmp.path());
    let mine = plugins.get("mine").unwrap();
    let said = plugin::run(mine, &Job::default()).unwrap_err().to_string();
    assert!(said.contains("damaged or made for a newer labtrack"), "{said}");
}
