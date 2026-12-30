//! What goes out: the inventory table (the "fixed organoid inventory" worksheet) and CSV. What a sample
//! is for another program to read is [`crate::share`]'s, in labdomain's vocabulary.

use crate::condition::{items, text};
use crate::event::{Class, Place, When};
use crate::state::{Exposure, Node, Track, in_short};
use crate::{Record, Result};
use chrono::NaiveDate;
use uuid::Uuid;

/// One sample, as a line of the inventory.
#[derive(Debug, Clone)]
pub struct Row {
    pub track: Uuid,
    pub node: Uuid,
    pub code: String,
    pub label: String,
    pub kind: String,
    pub kind_name: String,
    pub track_name: String,
    pub age: Option<i64>,
    pub collected: Option<NaiveDate>,
    pub fixed: Option<When>,
    pub made: When,
    /// Its study is completed.
    pub completed: bool,
    /// What it is of, then what it was exposed to.
    pub conditions: String,
    pub remaining: Option<u32>,
    pub location: String,
    pub place: Place,
    pub stained: Option<When>,
    pub stains: String,
    pub from: String,
    pub active: bool,
}

pub fn row(t: &Track, n: &Node) -> Row {
    let fixed = t.fixation(n.id).map(|f| f.created);
    let collected = t.collected(n.id);
    let mut conditions: Vec<String> = t.about.values().map(|a| a.text.clone()).collect();
    conditions.push(in_short(&n.exposures()));
    if !n.inputs.is_empty() {
        conditions.push(format!("{}: {} samples", t.name, n.inputs.len()));
    }
    let stains = n.stains();
    Row {
        track: t.id,
        node: n.id,
        code: n.code.clone(),
        label: n.label.clone(),
        kind: n.kind.clone(),
        kind_name: n.kind_name.clone(),
        track_name: t.name.clone(),
        age: t.age(collected.or(t.left_culture(n.id).map(|w| w.date)).unwrap_or(n.created.date)),
        collected,
        fixed,
        made: n.created,
        completed: t.completed.is_some(),
        conditions: conditions.into_iter().filter(|c| !c.is_empty()).collect::<Vec<_>>().join(", "),
        remaining: n.count(),
        location: n.location.clone(),
        place: n.place.clone().unwrap_or_default(),
        stained: stains.iter().map(|s| s.from).max(),
        stains: stains.iter().map(|s| s.detail.as_str()).collect::<Vec<_>>().join("; "),
        from: n.from.iter().map(|s| t.code(&s.target)).chain(n.inputs.iter().map(|l| l.code.clone())).collect::<Vec<_>>().join(", "),
        active: n.active(),
    }
}

/// Whether a study is about all of these words (in lower case): its name, what it is of, conditions and
/// stains, codes, labels, places, notes and initials.
pub fn is_about(t: &Track, words: &[&str]) -> bool {
    let mut text = vec![t.name.clone(), t.started.to_string()];
    text.extend(t.about.values().map(|a| a.text.clone()));
    for n in &t.nodes {
        text.extend([n.code.clone(), n.label.clone(), n.kind_name.clone(), n.detail.clone(), n.location.clone()]);
        text.extend(n.exposures().iter().flat_map(|x| [x.text.clone(), x.detail.clone()]));
    }
    text.extend(t.events.iter().flat_map(|e| [e.note.clone(), e.by.clone()]));
    let text = text.join("\n").to_lowercase();
    words.iter().all(|w| text.contains(w))
}

/// Every sample of these graphs, the latest first; not what is only planned.
pub fn rows(tracks: &[Track]) -> Vec<Row> {
    let samples = tracks.iter().flat_map(|t| t.nodes.iter().filter(|n| n.class == Class::Sample && !n.planned).map(move |n| row(t, n)));
    let mut rows: Vec<Row> = samples.collect();
    rows.sort_by(|a, b| (b.made, &b.code).cmp(&(a.made, &a.code)));
    rows
}

pub fn csv(rows: &[Row]) -> Result<String> {
    let mut out = csv::Writer::from_writer(vec![]);
    out.write_record([
        "code",
        "type",
        "label",
        "tracking_graph",
        "organoid_age_days",
        "collection_date",
        "date_fixed",
        "time_fixed",
        "date_made",
        "time_made",
        "conditions",
        "remaining",
        "stored_in",
        "storage_unit",
        "storage_temperature_c",
        "box",
        "position",
        "stained_on",
        "stains",
        "from",
        "in_use",
        "study_completed",
        "id",
    ])?;
    let day = |d: Option<NaiveDate>| d.map(|d| d.to_string()).unwrap_or_default();
    let time = |w: Option<When>| w.and_then(|w| w.time()).unwrap_or_default();
    for r in rows {
        out.write_record([
            r.code.clone(),
            r.kind_name.clone(),
            r.label.clone(),
            r.track_name.clone(),
            r.age.map(|a| a.to_string()).unwrap_or_default(),
            day(r.collected),
            day(r.fixed.map(|f| f.date)),
            time(r.fixed),
            r.made.date.to_string(),
            time(Some(r.made)),
            r.conditions.clone(),
            r.remaining.map(|a| a.to_string()).unwrap_or_default(),
            r.location.clone(),
            r.place.unit.clone(),
            r.place.temperature.map(|t| t.to_string()).unwrap_or_default(),
            r.place.box_name.clone(),
            r.place.position.clone(),
            day(r.stained.map(|s| s.date)),
            r.stains.clone(),
            r.from.clone(),
            if r.active { "yes" } else { "no" }.into(),
            if r.completed { "yes" } else { "no" }.into(),
            r.node.to_string(),
        ])?;
    }
    let bytes = out.into_inner().map_err(|e| e.into_error())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// A slide's stains by region, for the staining sheet: (region, its stains). A coverslip has one, "".
pub fn stain_regions(x: &Exposure) -> Vec<(String, Vec<Record>)> {
    items(&x.record, "sections").iter().map(|s| (text(s, "position").to_string(), items(s, "stains"))).collect()
}

/// An entry in words, for a history: "3 taken into FX-0002 (Fixed organoids)".
pub fn says(t: &Track, e: &crate::event::Event) -> String {
    use crate::event::{Action, Target};
    let places = |targets: &[Target]| {
        let mut out: Vec<String> = vec![];
        for node in t.nodes.iter().filter(|n| targets.iter().any(|x| x.node == n.id)) {
            let wells: Vec<String> = targets.iter().filter(|x| x.node == node.id).filter_map(|x| x.well.clone()).collect();
            out.push(if wells.is_empty() { node.code.clone() } else { format!("{} {}", node.code, crate::wells::short(&wells)) });
        }
        out.join(", ")
    };
    match &e.action {
        Action::TrackStarted { nodes, due, .. } => {
            let how = due.map_or("Started with".to_string(), |d| format!("Planned for {}:", When::from(d)));
            format!("{how} {}", nodes.iter().map(|n| format!("{} ({})", n.code, n.kind_name)).collect::<Vec<_>>().join(", "))
        }
        Action::Derived { nodes, used_up } => {
            let mut sources: Vec<Target> = nodes.iter().flat_map(|n| n.from.iter().map(|s| s.target.clone())).collect();
            sources.dedup();
            let made = |n: &crate::event::NewNode| {
                let in_wells: Option<u32> = n.wells.iter().map(|w| w.count).sum();
                match n.count.or(in_wells.filter(|c| *c > 0)) {
                    Some(c) => format!("{} ({}, {c})", n.code, n.kind_name),
                    None => format!("{} ({})", n.code, n.kind_name),
                }
            };
            let made = match nodes.as_slice() {
                [first, .., last] if nodes.len() > 4 => format!("{} to {} ({} × {})", first.code, last.code, nodes.len(), first.kind_name),
                n => n.iter().map(made).collect::<Vec<_>>().join(", "),
            };
            format!("{} → {made}{}", places(&sources), if *used_up { "; used up" } else { "" })
        }
        Action::Applied { name, detail, targets, .. } => format!("{name}: {detail} on {}", places(targets)),
        Action::Withdrawn { applied, targets } => {
            let what = t.events.iter().find(|x| x.id == *applied).map(|x| match &x.action {
                Action::Applied { detail, .. } => detail.clone(),
                Action::Planned { step, .. } => match &**step {
                    Action::Applied { detail, .. } => detail.clone(),
                    _ => String::new(),
                },
                _ => String::new(),
            });
            format!("Withdrawn: {} from {}", what.unwrap_or_default(), places(targets))
        }
        Action::Counted { target, count } => format!("Counted {count} in {}", places(std::slice::from_ref(target))),
        Action::Recounted { from, node } => {
            format!("Counted {} in {}", node.count.unwrap_or(0), places(std::slice::from_ref(from)))
        }
        Action::Planned { due, step } => {
            let step = crate::event::Event { action: (**step).clone(), ..e.clone() };
            format!("Planned for {}: {}", When::from(*due), says(t.ahead(), &step))
        }
        Action::Done { inputs, .. } => {
            format!("Done, with {}", inputs.iter().map(|l| l.code.as_str()).collect::<Vec<_>>().join(", "))
        }
        Action::Retemplated { version } => format!("Moved to version {version} of its graph template"),
        Action::Analysed { node, analysis } => {
            let code = t.node(*node).map_or("?", |n| n.code.as_str());
            format!("{code}: {}", crate::analysis::in_short(analysis))
        }
        Action::Recorded { node, detail, .. } => {
            let code = t.node(*node).map_or("?", |n| n.code.as_str());
            match detail.is_empty() {
                true => format!("{code}: measured, with nothing filled in"),
                false => format!("{code}: {detail}"),
            }
        }
        Action::Completed => "Study completed".into(),
        Action::Reopened => "Study reopened".into(),
        Action::Stored { nodes, location, .. } => {
            format!("Stored {} in {location}", places(&nodes.iter().map(|n| Target::node(*n)).collect::<Vec<_>>()))
        }
        Action::Discarded { targets } => format!("Discarded {}", places(targets)),
        Action::Noted { targets } => format!("Note on {}", places(targets)),
        Action::Voided { .. } => "Correction".into(),
    }
}
