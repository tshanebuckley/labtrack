//! The analyses that come with labtrack, over made-up plates whose answers are known.

use labtrack_core::plugin::{self, Input, Job, Mark, Outcome, Plugins};
use std::collections::BTreeMap;

/// The analyses of the modules labtrack carries, installed into a library of their own, as it installs them.
fn plugins() -> Plugins {
    static WHERE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    let library = WHERE.get_or_init(|| {
        let library = tempfile::tempdir().unwrap().keep();
        for id in labtrack_core::module::carried_ids() {
            labtrack_core::module::install_carried(&library, id, "2026-12-24").unwrap();
        }
        library
    });
    let p = Plugins::load(library);
    assert_eq!(p.problems, Vec::<String>::new());
    assert_eq!(p.all.len(), 3, "nothing is live until it is installed");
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
    let dir = tmp.path().join("modules/mine");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("module.yaml"), "id: mine\nversion: 1\nname: Mine\n").unwrap();
    std::fs::write(dir.join("plugin.yaml"), "id: mine\nversion: 1\nname: Mine\nroles: [{id: x, name: X}]\n").unwrap();
    std::fs::write(dir.join("analysis.wasm"), b"not a module").unwrap();
    let plugins = Plugins::load(tmp.path());
    assert!(plugins.problems[0].contains("isn't a WebAssembly module"), "{:?}", plugins.problems);
    assert_eq!(plugins.all.len(), 0, "a folder that isn't an analysis leaves nothing installed");
    // A module that does nothing a plugin should.
    std::fs::write(dir.join("analysis.wasm"), b"\0asm\x01\0\0\0").unwrap();
    let plugins = Plugins::load(tmp.path());
    let mine = plugins.get("mine").unwrap();
    let said = plugin::run(mine, &Job::default()).unwrap_err().to_string();
    assert!(said.contains("damaged or made for a newer labtrack"), "{said}");
}

/// The plaque assay, with numbers that can be checked by hand: 250 µL a well, so a well at 1:10,000 with 100
/// plaques is 100 ÷ (0.25 mL × 10⁻⁴) = 4 × 10⁶ PFU/mL.
#[test]
fn plaques_become_a_titre_per_millilitre() {
    let plugins = plugins();
    let plaque = plugins.get("plaque").unwrap();
    let (mut values, mut marks) = (vec![vec!["Well".into(), "Supernatant".into(), "Dilution".into(), "Plaques".into()]], vec![]);
    let mut inputs = vec![];
    // Two supernatants of the same titre but counted at different dilutions, and one that is too dilute to read.
    for (i, (code, counts)) in [
        ("SN-0001", [("3", "TNTC"), ("4", "100"), ("5", "10")]),
        ("SN-0002", [("3", "100"), ("4", "10"), ("5", "1")]),
        ("SN-0003", [("3", "1"), ("4", "0"), ("5", "0")]),
    ]
    .into_iter()
    .enumerate()
    {
        inputs.push(Input {
            id: code.into(),
            code: code.into(),
            conditions: vec![plugin::Was { id: "virus".into(), name: "Virus".into(), text: format!("Strain {i}") }],
            ..Default::default()
        });
        for (dilution, count) in counts {
            for replicate in 1..=3 {
                let row = values.len();
                values.push(vec![format!("W{row}"), code.into(), dilution.into(), count.into()]);
                marks.push(mark(row, 3, "count", &[("sample", code), ("dilution", dilution), ("replicate", &replicate.to_string())]));
            }
        }
    }
    let job = Job { values, marks, settings: settings(&[("volume", "250")]), inputs };
    let out = plugin::run(plaque, &job).unwrap();
    assert_eq!(out.problems, Vec::<String>::new(), "{:?}", out.notes);

    let titres = out.tables.iter().find(|t| t.id == "titres").unwrap();
    let titre = |code: &str| -> f64 {
        let row = titres.rows.iter().find(|r| r[0] == code).unwrap_or_else(|| panic!("{code}: {:?}", titres.rows));
        row[3].parse::<f64>().unwrap()
    };
    // 100 plaques at 1:10,000 and 10 at 1:100,000 both say 4 × 10⁶, so their mean is exactly that.
    // The table carries the log, which is what a titre is compared in.
    near(titre("SN-0001"), 4e6f64.log10(), 0.005, "SN-0001");
    // The same counts one dilution lower: ten times less.
    near(titre("SN-0002"), 4e5f64.log10(), 0.005, "SN-0002");
    // Nothing countable: no titre, and labtrack says why rather than making one up.
    assert!(!titres.rows.iter().any(|r| r[0] == "SN-0003"));
    assert!(out.notes.iter().any(|n| n.contains("SN-0003") && n.contains("can't be read")), "{:?}", out.notes);

    // The wells that ran together are kept, and said to be too many rather than counted as a number.
    let wells = out.tables.iter().find(|t| t.id == "wells").unwrap();
    let used =
        |code: &str, dilution: &str| wells.rows.iter().find(|r| r[0] == code && r[1] == dilution).map(|r| r[6].clone()).unwrap_or_default();
    assert_eq!(used("SN-0001", "1:1000"), "too many");
    assert_eq!(used("SN-0001", "1:10000"), "counted");
    assert_eq!(used("SN-0002", "1:100000"), "too few");

    // One bar for each strain, each with its own supernatant as a point, drawn in powers of ten.
    let chart = out.charts.iter().find(|c| c.id == "titre").unwrap();
    assert!(chart.log);
    assert_eq!(chart.bars.len(), 2, "the one with no titre has no bar: {:?}", chart.bars);
    near(chart.bars[0].value, 4e6, 1e3, "the bar");
    assert_eq!(chart.bars[0].points.len(), 1);
}

/// 250 µL is the usual, not a rule: the volume on a well is a setting, and the titre follows it.
#[test]
fn the_volume_on_a_well_can_be_changed() {
    let plugins = plugins();
    let plaque = plugins.get("plaque").unwrap();
    let make = |volume: &str, wells: usize| {
        let mut values = vec![vec!["Well".into(), "Plaques".into()]];
        let mut marks = vec![];
        for replicate in 1..=wells {
            let row = values.len();
            values.push(vec![format!("W{row}"), "50".into()]);
            marks.push(mark(row, 1, "count", &[("sample", "SN-1"), ("dilution", "4"), ("replicate", &replicate.to_string())]));
        }
        let inputs = vec![Input { id: "SN-1".into(), code: "SN-1".into(), ..Default::default() }];
        let job = Job { values, marks, settings: settings(&[("volume", volume)]), inputs };
        let out = plugin::run(plaque, &job).unwrap();
        let titres = out.tables.iter().find(|t| t.id == "titres").unwrap();
        titres.rows[0][3].parse::<f64>().unwrap()
    };
    // 50 plaques from 250 µL at 1:10,000 is 2 × 10⁶/mL; from 100 µL it is two and a half times that.
    near(make("250", 3), 2e6f64.log10(), 0.005, "250 µL");
    near(make("100", 3), 5e6f64.log10(), 0.005, "100 µL");
    // Three wells is the usual, but two or four work the same way.
    near(make("250", 2), 2e6f64.log10(), 0.005, "two wells");
    near(make("250", 4), 2e6f64.log10(), 0.005, "four wells");
}

/// What to take of a lysate to make a weaker one: C₁V₁ = C₂V₂, and nothing where it can't be done.
#[test]
fn a_dilution_says_what_to_take_and_what_to_add() {
    use labtrack_core::analysis::to_make;
    // 2000 µg/mL down to 1000 µg/mL in 30 µL is half and half.
    assert_eq!(to_make(2000.0, 1000.0, 30.0), Some((15.0, 15.0)));
    // A tenth as strong is a tenth of the volume, and the rest buffer.
    assert_eq!(to_make(2000.0, 200.0, 50.0), Some((5.0, 45.0)));
    // Already weaker than what is wanted: there is nothing to take.
    assert_eq!(to_make(500.0, 1000.0, 30.0), None);
    // Exactly what is wanted: all of it, no buffer.
    assert_eq!(to_make(1000.0, 1000.0, 20.0), Some((20.0, 0.0)));
    for bad in [(0.0, 100.0, 30.0), (100.0, 0.0, 30.0), (100.0, 50.0, 0.0), (-1.0, 50.0, 30.0)] {
        assert_eq!(to_make(bad.0, bad.1, bad.2), None, "{bad:?}");
    }
}
