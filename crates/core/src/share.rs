//! Slides and tubes in the vocabulary shared with LabelForge (labdomain): what a QR code on the screen
//! holds, for LabelForge to print a label for each. What a label looks like is LabelForge's business.
//!
//! The same document goes out as a file for a folder of images ([`document`]). labtrack names no program
//! in it and maps nothing to anyone's field names: it says what a slide is in the shared vocabulary, and
//! whatever reads it decides what to call those things in its own metadata.

use crate::condition::{each_field, text};
use crate::event::When;
use crate::library::Library;
use crate::state::{Exposure, Node, Track};
use crate::{Record, Result, error::refuse};
use labdomain::{Doc, Item};

const FROM: &str = concat!("labtrack ", env!("CARGO_PKG_VERSION"));

/// What a sample is in the shared vocabulary; none: not a thing that has a label (an image).
fn what(lib: &Library, n: &Node) -> Option<&'static str> {
    let s = lib.sample(&n.kind)?;
    match s.form.as_str() {
        _ if !s.stored => None,
        "slide" => Some("slide"),
        "coverslip" => Some("coverslip"),
        "block" => Some("block"),
        _ => Some("tube"),
    }
}

pub fn has_label(lib: &Library, n: &Node) -> bool {
    what(lib, n).is_some()
}

/// What a sample is, for a data repository: found by its code when its label is scanned.
pub fn known(t: &Track, n: &Node, lib: &Library) -> Option<Item> {
    Some(item(t, n, what(lib, n)?, lib))
}

/// A job for LabelForge: a label for each of these. Slides and tubes go on different tape, so one job
/// is of one or the other.
pub fn labels(samples: &[(&Track, &Node)], lib: &Library) -> Result<Doc> {
    let mut items = vec![];
    let mut flat = None;
    for (t, n) in samples {
        let Some(what) = what(lib, n) else { refuse!("{} has no label: it isn't a thing", n.code) };
        let is_flat = matches!(what, "slide" | "coverslip");
        if *flat.get_or_insert(is_flat) != is_flat {
            refuse!("Slides and tubes have different labels: choose one or the other");
        }
        items.push(item(t, n, what, lib));
    }
    if items.is_empty() {
        refuse!("Choose what to print labels for");
    }
    let mut names: Vec<&str> = samples.iter().map(|(t, _)| t.name.as_str()).collect();
    names.dedup();
    Ok(Doc::labels(FROM, &names.join(", "), items))
}

fn item(t: &Track, n: &Node, what: &str, lib: &Library) -> Item {
    let fixation = t.fixation(n.id);
    let collected = t.collected(n.id);
    // Exposed until it was collected: when it was fixed, unless another day was typed; without a fixation, when it was lysed or frozen.
    let end = match (fixation, collected) {
        (Some(f), Some(day)) if day != f.created.date => When { date: day, at: None },
        (Some(f), _) => f.created,
        _ => t.left_culture(n.id).unwrap_or(n.created),
    };
    let mut details: Vec<(String, String)> = vec![];
    if let Some(sample) = lib.sample(&n.kind) {
        details = each_field(&sample.fields, &n.fields, lib);
    }
    if let Some(f) = fixation.filter(|f| f.id != n.id)
        && let Some(sample) = lib.sample(&f.kind)
    {
        details.extend(each_field(&sample.fields, &f.fields, lib));
    }
    if let Some(p) = n.passage {
        details.push(("Passage".into(), p.to_string()));
    }
    details.retain(|(_, v)| collected.is_none_or(|c| *v != c.to_string())); // (it has its own place)
    let exposures = n.exposures();
    let share = |stain: bool| exposures.iter().filter(|x| x.stain == stain).map(|x| exposure(x, end, lib)).collect();
    Item {
        what: what.into(),
        code: n.code.clone(),
        kind: n.kind_name.clone(),
        label: n.label.clone(),
        of: t.about.iter().map(|(id, a)| (id.clone(), a.text.clone())).collect(),
        age_days: t.age(collected.unwrap_or(end.date)),
        collected: collected.map(|d| d.to_string()),
        fixed: fixation.map(|f| when(f.created)),
        made: Some(when(n.created)),
        // What it was made from, by code. This was a line of text in `details` named "From": the
        // codes joined with commas, and a well joined to its code with a space, so a reader given
        // "P-0001 A5" could not tell a well from a code containing a space. Nothing reads that key.
        made_from: n
            .from
            .iter()
            .map(|s| labdomain::Source {
                code: t.node(s.target.node).map_or_else(String::new, |was| was.code.clone()),
                well: s.target.well.clone(),
                taken: s.taken,
            })
            .collect(),
        count: n.count(),
        exposures: share(false),
        stains: share(true),
        place: n.place.as_ref().map(|p| labdomain::Place {
            unit: p.unit.clone(),
            name: p.unit_name.clone(),
            temperature: p.temperature,
            box_name: p.box_name.clone(),
            position: p.position.clone(),
        }),
        details: details.into_iter().filter(|(_, v)| !v.is_empty()).collect(),
    }
}

/// "2026-12-24T14:30", or the day alone.
fn when(w: When) -> String {
    w.time().map_or(w.date.to_string(), |t| format!("{}T{t}", w.date))
}

fn exposure(x: &Exposure, end: When, lib: &Library) -> labdomain::Exposure {
    let mut record: Record = x.record.clone();
    // The time from infection until it was collected, as the vocabulary asks: it was planned when it was typed; now it is known.
    let timed = lib
        .condition(&x.condition)
        .is_some_and(|c| c.fields.iter().any(|f| f.key == "time" && f.units.iter().any(|u| u.value == "hours post infection")));
    if timed && !x.stain && text(&record, "virus") != "Mock" {
        let until = x.until.unwrap_or(end).min(end);
        let days = (until.date - x.from.date).num_days();
        let (n, unit) = match until.hours_since(x.from) {
            Some(h) if h < 48. => (h.round() as i64, "hours"),
            Some(h) => ((h / 24.).round() as i64, "days"),
            None => (days, "days"),
        };
        if n >= 0 {
            record.insert("time".into(), n.to_string().into());
            record.insert("time_unit".into(), format!("{unit} post infection").into());
        }
    }
    // (No text: LabelForge has these conditions, and can put a record it doesn't know into words.)
    labdomain::Exposure { condition: x.condition.clone(), record, text: String::new(), from: Some(when(x.from)), until: x.until.map(when) }
}

/// The document a QR code holds, as the text of a file, for images rather than a phone.
///
/// A microscope writes a folder of images, not one; each item's `code` is the one that appears in its
/// images' file names (`day79_SL-0004_01.tif`), so whatever reads this can match the two up. It is JSON,
/// which is also YAML, with a comment at the top for anyone who opens it.
pub fn document(samples: &[(&Track, &Node)], lib: &Library) -> Result<String> {
    let doc = labels(samples, lib)?;
    let body = serde_json::to_string_pretty(&doc).expect("a document is JSON");
    Ok(format!(
        "# From labtrack: the document its QR codes hold, in labdomain's vocabulary (lab:{}).\n\
         # Each item's \"code\" is the one in its images' file names, as in day79_SL-0004_01.tif.\n\
         # This is JSON, which is also YAML.\n{body}\n",
        doc.lab
    ))
}
