//! Made-up example data, recorded through the same functions as real entries (`labtrack --demo`).

use crate::event::{Action, Target};
use crate::library::Library;
use crate::make::{self, *};
use crate::store::{Store, days_ago};
use crate::{Record, Result};
use serde_json::{Value, json};

fn rec(v: Value) -> Record {
    v.as_object().cloned().unwrap_or_default()
}
fn on(days: i64, by: &str, note: &str) -> Entry {
    Entry { date: days_ago(days), by: by.into(), note: note.into() }
}
fn dish(vessel: &str, label: &str, count: u32) -> NewVessel {
    NewVessel { vessel: vessel.into(), label: label.into(), count: Some(count), ..Default::default() }
}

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
        location: "4 °C fridge, rack 2".into(),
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
            location: format!("-80 °C, box 4, A{}", i + 1),
            ..Default::default()
        };
        let block = take(store, lib, t, on(6, "LD", ""), block)?;
        let cut = Take {
            sample: "slide".into(),
            from: vec![Target::node(block[0])],
            copies: 3,
            fields: rec(json!({"thickness": "20", "thickness_unit": "µm", "per_section": "2"})),
            location: "-80 °C, slide box 11".into(),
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
        Ok(Take { sample: sample.into(), from: wells(text)?, copies: 1, pooled, location: "-80 °C, box 7".into(), ..Default::default() })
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
        location: "LN2 tank 1, box 3".into(),
        ..Default::default()
    };
    take(store, lib, c, on(1, "SB", ""), vials)?;
    Ok(())
}
