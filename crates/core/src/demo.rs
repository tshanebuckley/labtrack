//! Made-up example data, recorded through the same functions as real entries (`labtrack --demo`).

use crate::event::{Action, Target};
use crate::library::{Library, StorageUnit};
use crate::make::{self, *};
use crate::store::Store;
use crate::{Record, Result};
use serde_json::{Value, json};

fn rec(v: Value) -> Record {
    v.as_object().cloned().unwrap_or_default()
}
/// Some days ago, at the same time each day (an hour before now, so that the last day's isn't in the future).
fn on(days: i64, by: &str, note: &str) -> Entry {
    // Late morning on the day itself, rather than this time of day less an hour: that hour put
    // everything on the day before whenever the example was made within an hour of midnight, which
    // is a strange thing to show a person and made searching by the day it happened miss.
    let at = match days {
        0 => chrono::Local::now().fixed_offset() - chrono::Duration::minutes(1),
        _ => crate::event::moment(chrono::Local::now().date_naive() - chrono::Duration::days(days), "11:00")
            .unwrap_or_else(|_| chrono::Local::now().fixed_offset()),
    };
    Entry { at, by: by.into(), note: note.into(), ..Default::default() }
}
fn put(unit: &str, box_name: &str, position: &str) -> Option<Put> {
    Some(Put { unit: unit.into(), box_name: box_name.into(), position: position.into() })
}

/// The example lab's storage units.
pub fn units() -> Vec<StorageUnit> {
    let unit = |id: &str, name: &str, temperature| StorageUnit { id: id.into(), name: name.into(), temperature, note: String::new() };
    vec![unit("FRZ-1", "Tall freezer", -80.), unit("FRG-1", "Bench fridge", 4.), unit("LN2-1", "Nitrogen tank", -196.)]
}
fn dish(vessel: &str, label: &str, count: u32) -> NewVessel {
    NewVessel { vessel: vessel.into(), label: label.into(), count: Some(count), ..Default::default() }
}

/// `lib` needs the example lab's `units`. `library` is the lab's library folder: every module labtrack carries
/// is installed into it first, as the installer would, and `lib` is read again from them.
pub fn fill(store: &mut Store, lib: &mut Library, library: &std::path::Path) -> Result<()> {
    let day = crate::event::When::now().date.to_string();
    for id in crate::module::carried_ids() {
        crate::module::install_carried(library, id, &day)?;
    }
    let units = std::mem::take(&mut lib.storage);
    *lib = Library::load(library);
    for unit in units {
        lib.save_unit(library, unit)?;
    }
    let lib = &*lib;
    let hsv = |strain: &str| rec(json!({"virus": "Herpes simplex virus 1", "strain": strain, "moi": "0.1"}));
    let acv = rec(json!({"agents": [{"name": "Acyclovir", "conc": "50", "conc_unit": "µM"}]}));
    let medium = |m: &str| rec(json!({"name": m}));

    // The tracking worksheet: a source plate, four passage plates, then fixation.
    let about = [("organoid_type".into(), rec(json!({"value": "Cortical"}))), ("cell_line".into(), rec(json!({"value": "H9"})))].into();
    let t = start(
        store,
        lib,
        on(24, "SB", ""),
        Start {
            kind: "organoid".into(),
            name: "Cortical organoids, HSV-1 and acyclovir".into(),
            day: Some(55),
            about,
            vessels: vec![dish("dish_10cm", "Source plate", 24)],
        },
    )?;
    let source = store.track(t).map(|t| t.nodes[0].id).unwrap_or_default();
    apply(store, lib, t, on(24, "SB", ""), "medium", medium("Neural maintenance medium"), vec![Target::node(source)])?;
    let to = vec![
        dish("dish_6cm", "Mock", 5),
        dish("dish_6cm", "HSV-1", 5),
        dish("dish_6cm", "HSV-1 + ACV", 5),
        dish("dish_6cm", "ACV only", 3),
    ];
    let d = passage(store, lib, t, on(14, "SB", ""), Passage { from: vec![Target::node(source)], to, used_up: false })?;
    let one = |i: usize| vec![Target::node(d[i])];
    apply(store, lib, t, on(12, "SB", ""), "virus_infection", rec(json!({"virus": "Mock"})), one(0))?;
    apply(store, lib, t, on(12, "SB", ""), "virus_infection", hsv("KOS"), [one(1), one(2)].concat())?;
    let drug = apply(store, lib, t, on(12, "SB", "Added 1 h after the virus"), "treatment", acv.clone(), [one(2), one(3)].concat())?;
    make::other(store, t, on(9, "LD", ""), Action::Withdrawn { applied: drug, targets: one(2) })?;
    let fix = |i: usize, n: u32| Take {
        sample: "fixed_organoids".into(),
        from: vec![Target::node(d[i])],
        count: Some(n),
        fields: rec(json!({"fixative": "4% PFA"})),
        place: put("FRG-1", "Fixed tubes", ""),
        ..Default::default()
    };
    let mut tubes = vec![];
    for (i, n) in [(0, 2), (1, 3), (2, 3)] {
        tubes.extend(take(store, lib, t, on(8, "LD", ""), fix(i, n))?);
    }
    let mut slides = vec![];
    for (i, tube) in tubes.iter().take(2).enumerate() {
        let block = Take {
            sample: "oct_block".into(),
            from: vec![Target::node(*tube)],
            count: Some(2),
            place: put("FRZ-1", "OCT 4", &format!("A{}", i + 1)),
            ..Default::default()
        };
        let block = take(store, lib, t, on(6, "LD", ""), block)?;
        let cut = Take {
            sample: "slide".into(),
            from: vec![Target::node(block[0])],
            copies: 3,
            fields: rec(json!({"thickness": "20", "thickness_unit": "µm", "per_section": "2"})),
            place: put("FRZ-1", "Slides 11", ""),
            ..Default::default()
        };
        slides.push(take(store, lib, t, on(5, "LD", ""), cut)?);
    }
    let ab = |target: &str, dilution: &str, host: &str, secondary: &str, color: &str| json!({"target": target, "dilution": dilution, "host": host, "secondary": secondary, "color": color});
    let panel = rec(json!({"name": "ICP8 / neural", "sections": [
        {"position": "Left", "stains": [ab("ICP8", "500", "Mouse", "Alexa Fluor 488", "Green"), ab("SOX2", "500", "Rabbit", "Alexa Fluor 594", "Red")]},
        {"position": "Middle", "stains": [ab("ICP8", "500", "Mouse", "Alexa Fluor 488", "Green"), ab("MAP2", "1000", "Chicken", "Alexa Fluor 647", "Far red")]},
        {"position": "Right", "stains": [ab("No primary", "", "", "Alexa Fluor 488", "Green")]}]}));
    stain(store, lib, t, on(2, "SB", ""), "panel", panel, slides.iter().map(|s| Target::node(s[0])).collect())?;

    // A cell culture: a flask, a plate with coverslips in one row, lysates and frozen vials.
    let about =
        [("cell_line".into(), rec(json!({"value": "KOLF2.1J"}))), ("cell_type".into(), rec(json!({"value": "Neural progenitor"})))].into();
    let flask = NewVessel { vessel: "flask_t75".into(), passage: Some(12), ..Default::default() };
    let c = start(
        store,
        lib,
        on(13, "SB", ""),
        Start { kind: "culture".into(), name: "NPC antiviral plate".into(), day: None, about, vessels: vec![flask] },
    )?;
    let flask = store.track(c).map(|t| t.nodes[0].id).unwrap_or_default();
    apply(store, lib, c, on(13, "SB", ""), "medium", medium("Neural maintenance medium"), vec![Target::node(flask)])?;
    let plate = NewVessel {
        vessel: "plate_24".into(),
        label: "Dose plate".into(),
        wells: "all".into(),
        coverslips: "row D".into(),
        passage: Some(13),
        ..Default::default()
    };
    let onward = NewVessel { vessel: "flask_t75".into(), label: "Keep going".into(), passage: Some(13), ..Default::default() };
    let v = passage(store, lib, c, on(7, "SB", ""), Passage { from: vec![Target::node(flask)], to: vec![plate, onward], used_up: true })?;
    let wells = |text: &str| -> Result<Vec<Target>> { Ok(crate::wells::list(text, 4, 6)?.iter().map(|w| Target::well(v[0], w)).collect()) };
    apply(store, lib, c, on(5, "SB", ""), "medium", medium("DMEM + 2% FBS"), wells("all")?)?;
    apply(store, lib, c, on(5, "SB", ""), "virus_infection", rec(json!({"virus": "Mock"})), wells("col 1, col 2")?)?;
    apply(store, lib, c, on(5, "SB", ""), "virus_infection", hsv("17syn+"), wells("A3-D6")?)?;
    apply(store, lib, c, on(5, "SB", ""), "treatment", acv, wells("A5-D6")?)?;
    let from = |sample: &str, text: &str, pooled| -> Result<Take> {
        Ok(Take {
            sample: sample.into(),
            from: wells(text)?,
            copies: 1,
            pooled,
            place: put("FRZ-1", "Lysates 7", ""),
            ..Default::default()
        })
    };
    take(store, lib, c, on(3, "LD", "Before lysis"), from("imaging", "A1, A3, A5", false)?)?;
    take(store, lib, c, on(3, "LD", ""), from("rna_lysate", "A1-A6, C2, C4, C6", false)?)?;
    // One lysate for each condition, the wells of it pooled.
    for wells in ["B1-B2", "B3-B4", "B5-B6"] {
        take(store, lib, c, on(3, "LD", "Two wells per lane"), from("protein_lysate", wells, true)?)?;
    }
    take(store, lib, c, on(3, "LD", ""), from("coverslip", "D1, D3, D5", false)?)?;
    let vials = Take {
        sample: "frozen_vial".into(),
        from: vec![Target::node(v[1])],
        copies: 4,
        fields: rec(json!({"cells": "1e6", "freezing_medium": "CryoStor CS10"})),
        place: put("LN2-1", "NPC 3", ""),
        ..Default::default()
    };
    take(store, lib, c, on(1, "SB", ""), vials)?;

    // cDNA from the lysates, one of the organoids too, and a qPCR run with both studies in it.
    let rna = Take {
        count: Some(1),
        place: put("FRZ-1", "Lysates 7", ""),
        ..Take { sample: "rna_lysate".into(), from: one(3), ..Default::default() }
    };
    let rna = take(store, lib, t, on(3, "LD", ""), rna)?;
    let lysates: Vec<Target> = match store.track(c) {
        Some(c) => c.nodes.iter().filter(|n| n.kind == "rna_lysate").map(|n| Target::node(n.id)).collect(),
        None => vec![],
    };
    let cdna = |from: Vec<Target>| Take {
        sample: "cdna".into(),
        from,
        copies: 1,
        fields: rec(json!({"reaction": "+RT", "kit": "SuperScript IV", "rna": "500", "rna_unit": "ng"})),
        place: put("FRZ-1", "cDNA 1", ""),
        ..Default::default()
    };
    let from_cells = take(store, lib, c, on(2, "LD", ""), cdna(lysates))?;
    let from_organoids = take(store, lib, t, on(2, "LD", ""), cdna(vec![Target::node(rna[0])]))?;
    let mut inputs: Vec<_> = from_cells.iter().map(|n| (c, *n)).collect();
    inputs.push((t, from_organoids[0]));
    let genes = |genes: &str| rec(json!({"targets": genes, "plate": "96 wells", "chemistry": "SYBR Green"}));
    let first = Run { kind: "qpcr".into(), name: "ICP27 in both models".into(), fields: genes("ICP27, GAPDH"), inputs: inputs.clone() };
    make::run(store, lib, on(1, "SB", ""), first)?;

    // Supernatant off the infected wells, to titre by plaque assay. The mock has no virus to titre.
    for wells in ["D4", "D6"] {
        let supernatant = Take {
            sample: "supernatant".into(),
            from: crate::wells::list(wells, 4, 6)?.iter().map(|w| Target::well(v[0], w)).collect(),
            copies: 1,
            fields: rec(json!({"volume": "500", "volume_unit": "µL", "cleared": "Spun 10 min 1000 g"})),
            place: put("FRZ-1", "Virus 1", ""),
            ..Default::default()
        };
        take(store, lib, c, on(3, "LD", "Off the well before lysis"), supernatant)?;
    }
    let supernatants: Vec<(uuid::Uuid, uuid::Uuid)> = match store.track(c) {
        Some(t) => t.nodes.iter().filter(|n| n.kind == "supernatant").map(|n| (c, n.id)).collect(),
        None => vec![],
    };
    if !supernatants.is_empty() {
        let fields = rec(json!({"cells": "Rabbit skin", "plate": "24 wells", "inoculum": "250",
            "overlay": "0.5% methylcellulose", "days": "3", "stain": "Crystal violet"}));
        let plaque = Run { kind: "plaque".into(), name: "Titre after acyclovir".into(), fields, inputs: supernatants };
        make::run(store, lib, on(1, "SB", ""), plaque)?;
    }

    // A BCA plate, with the protein lysates of this study on it.
    let proteins: Vec<(uuid::Uuid, uuid::Uuid)> = match store.track(c) {
        Some(t) => t.nodes.iter().filter(|n| n.kind == "protein_lysate").map(|n| (c, n.id)).collect(),
        None => vec![],
    };
    if !proteins.is_empty() {
        let fields = rec(json!({"kit": "Pierce BCA", "plate": "96 wells", "reader": "SpectraMax i3x", "wavelength": "562"}));
        let bca = Run { kind: "bca".into(), name: "Lysates before the gel".into(), fields, inputs: proteins };
        make::run(store, lib, on(1, "SB", ""), bca)?;
    }

    analyse(store, library)?;

    // What is planned: a run, a staining, and the last dish through to blocks.
    let plan = |days: i64| Entry { mode: Mode::Planned, ..on(-days, "SB", "") };
    let next = Run { kind: "qpcr".into(), name: "Interferon response".into(), fields: genes("IFNB1, ISG15, GAPDH"), inputs };
    make::run(store, lib, plan(4), next)?;
    let ab = |target: &str, host: &str, secondary: &str, color: &str| json!({"target": target, "dilution": "500", "host": host, "secondary": secondary, "color": color});
    let glia = rec(json!({"name": "Glia", "sections": [
        {"position": "Left", "stains": [ab("GFAP", "Chicken", "Alexa Fluor 647", "Far red")]},
        {"position": "Middle", "stains": [ab("IBA1", "Rabbit", "Alexa Fluor 594", "Red")]}]}));
    stain(store, lib, t, plan(1), "panel", glia, slides.iter().map(|s| Target::node(s[1])).collect())?;
    let tube = take(store, lib, t, plan(2), Take { place: None, ..fix(3, 2) })?;
    let block = Take { sample: "oct_block".into(), from: vec![Target::node(tube[0])], count: Some(2), ..Default::default() };
    take(store, lib, t, plan(4), block)?;

    // An earlier study, completed: its slides and tubes are still in the freezer.
    let about = [("organoid_type".into(), rec(json!({"value": "Cerebral"}))), ("cell_line".into(), rec(json!({"value": "WTC-11"})))].into();
    let old = Start {
        kind: "organoid".into(),
        name: "Zika virus pilot".into(),
        day: Some(40),
        about,
        vessels: vec![dish("dish_6cm", "Infected", 6)],
    };
    let old = start(store, lib, on(80, "LD", ""), old)?;
    let source = store.track(old).map(|t| t.nodes[0].id).unwrap_or_default();
    let zika = rec(json!({"virus": "Zika virus", "strain": "PRVABC59", "moi": "0.5"}));
    apply(store, lib, old, on(78, "LD", ""), "virus_infection", zika, vec![Target::node(source)])?;
    let tube = Take {
        sample: "fixed_organoids".into(),
        from: vec![Target::node(source)],
        count: Some(6),
        place: put("FRG-1", "Fixed tubes", ""),
        ..Default::default()
    };
    take(store, lib, old, on(75, "LD", ""), tube)?;
    make::complete(store, old, on(60, "LD", "Written up"), false)?;
    Ok(())
}

/// The readings of the two plates, marked up and worked out, so that the demo shows a finished analysis.
///
/// The files are the ones in `examples/`: what a QuantStudio and a plate reader write. The marks are made the
/// way a person makes them on the screen, by reading the sample and the gene off the file itself.
fn analyse(store: &mut Store, library: &std::path::Path) -> Result<()> {
    use crate::analysis::{self, Marked};
    use crate::plugin::{Mark, Plugins};
    use std::collections::BTreeMap;
    let plugins = Plugins::load(library);
    let run_of = |store: &Store, kind: &str| -> Option<(uuid::Uuid, uuid::Uuid)> {
        store.tracks().iter().find_map(|t| t.nodes.iter().find(|n| n.kind == kind && !n.planned).map(|n| (t.id, n.id)))
    };
    let entry = |days| on(days, "SB", "");

    // ---- the qPCR plate: three technical replicates of each cDNA and gene, and a no-template control each
    if let (Some(plugin), Some((track, node))) = (plugins.get("qpcr"), run_of(store, "qpcr_run")) {
        let mut sheet = crate::sheet::text(include_bytes!("../../../examples/qpcr-quantstudio.csv"), "csv")?;
        sheet.name = "qpcr-quantstudio.csv".into();
        let mut marks = vec![];
        let mut counted: BTreeMap<(String, String), usize> = BTreeMap::new();
        for (row, line) in sheet.rows.iter().enumerate() {
            let (well, gene) = (line.first().cloned().unwrap_or_default(), line.get(2).cloned().unwrap_or_default());
            let sample = line.get(1).cloned().unwrap_or_default();
            let a_well =
                well.len() >= 2 && well.starts_with(|c: char| c.is_ascii_uppercase()) && well[1..].chars().all(|c| c.is_ascii_digit());
            if gene.is_empty() || sample.is_empty() || !a_well {
                continue;
            }
            if sample == "NTC" {
                marks.push(Mark { row, col: 4, role: "ntc".into(), values: [("gene".into(), gene)].into() });
                continue;
            }
            let n = counted.entry((sample.clone(), gene.clone())).or_default();
            *n += 1;
            let values = [("gene".into(), gene), ("sample".into(), sample), ("replicate".into(), n.to_string())].into();
            marks.push(Mark { row, col: 4, role: "ct".into(), values });
        }
        let settings =
            [("method".into(), "relative".into()), ("reference_genes".into(), "GAPDH".into()), ("max_spread".into(), "0.5".into())].into();
        analysis::record(store, track, entry(1), plugin, node, Marked { sheet, marks, settings, ..Default::default() })?;
    }

    // ---- the plaque assay: three wells of each dilution of each supernatant
    if let (Some(plugin), Some((track, node))) = (plugins.get("plaque"), run_of(store, "plaque_run")) {
        let mut sheet = crate::sheet::text(include_bytes!("../../../examples/plaque-counts.csv"), "csv")?;
        sheet.name = "plaque-counts.csv".into();
        let mut marks = vec![];
        let mut counted: BTreeMap<String, usize> = BTreeMap::new();
        for (row, line) in sheet.rows.iter().enumerate() {
            let (sample, dilution) = (line.get(1).cloned().unwrap_or_default(), line.get(2).cloned().unwrap_or_default());
            if !sample.starts_with("SN-") || dilution.parse::<f64>().is_err() {
                continue;
            }
            let n = counted.entry(format!("{sample}/{dilution}")).or_default();
            *n += 1;
            let values = [("sample".into(), sample), ("dilution".into(), dilution), ("replicate".into(), n.to_string())].into();
            marks.push(Mark { row, col: 3, role: "count".into(), values });
        }
        let settings =
            [("volume".into(), "250".into()), ("countable_low".into(), "5".into()), ("countable_high".into(), "150".into())].into();
        analysis::record(store, track, entry(1), plugin, node, Marked { sheet, marks, settings, ..Default::default() })?;
    }

    // ---- the BCA plate: the standards, then each lysate at two dilutions
    if let (Some(plugin), Some((track, node))) = (plugins.get("bca"), run_of(store, "bca_run")) {
        let mut sheet = crate::sheet::text(include_bytes!("../../../examples/bca-plate.csv"), "csv")?;
        sheet.name = "bca-plate.csv".into();
        let mut marks = vec![];
        let mut counted: BTreeMap<String, usize> = BTreeMap::new();
        for (row, line) in sheet.rows.iter().enumerate() {
            let name = line.get(1).cloned().unwrap_or_default();
            if line.get(3).and_then(|a| a.parse::<f64>().ok()).is_none() {
                continue;
            }
            if let Some(rest) = name.strip_prefix("STD ") {
                let conc = rest.split_whitespace().next().unwrap_or("0").to_string();
                let role = if conc == "0" { "blank" } else { "standard" };
                marks.push(Mark { row, col: 3, role: role.into(), values: [("conc".into(), conc)].into() });
            } else if !name.is_empty() {
                let dilution = line.get(2).cloned().unwrap_or_else(|| "1".into());
                let n = counted.entry(format!("{name}/{dilution}")).or_default();
                *n += 1;
                let values = [("sample".into(), name), ("dilution".into(), dilution), ("replicate".into(), n.to_string())].into();
                marks.push(Mark { row, col: 3, role: "sample".into(), values });
            }
        }
        let settings = [
            ("fit".into(), "quadratic".into()),
            ("unit".into(), "µg/mL".into()),
            ("target_ug".into(), "20".into()),
            ("target_volume".into(), "30".into()),
        ]
        .into();
        analysis::record(store, track, entry(1), plugin, node, Marked { sheet, marks, settings, ..Default::default() })?;
    }
    Ok(())
}
