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
    let at = chrono::Local::now().fixed_offset() - chrono::Duration::minutes(days * 24 * 60 + 60);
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

/// `lib` needs the example lab's `units`.
pub fn fill(store: &mut Store, lib: &Library) -> Result<()> {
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
    take(store, lib, c, on(3, "LD", ""), from("rna_lysate", "row A", false)?)?;
    take(store, lib, c, on(3, "LD", "Two wells per lane"), from("protein_lysate", "B1-B2", true)?)?;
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
