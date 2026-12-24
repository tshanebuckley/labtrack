//! An analysis of a run: the plate as it was imported, what a person said each cell is, and what came of it.
//!
//! The entry keeps all three, so that what was worked out can be read again years later exactly as it was, even if
//! the analysis itself has changed since. Running it again records another entry; the first stays.

use crate::event::{Action, Class, Link};
use crate::library::Library;
use crate::plugin::{self, Job, Mark, Outcome, Plugin, Was};
use crate::sheet::Sheet;
use crate::state::{Node, Track};
use crate::store::Store;
use crate::{Result, error::refuse, make::Entry};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

/// What was recorded for one analysis (`Action::Analysed`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    pub plugin: String,
    pub plugin_name: String,
    pub plugin_version: u32,
    /// Which analysis this was, down to the commit. None for one that was run before analyses were pinned, or
    /// from a folder someone filled in by hand.
    #[serde(default)]
    pub pin: Option<crate::plugin::Pin>,
    pub sheet: Sheet,
    pub marks: Vec<Mark>,
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
    /// What a condition is called on the figure, where that isn't what the condition itself says. Keyed by the
    /// condition's own words, which are never changed: a renamed axis is a label, not a correction.
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    pub outcome: Outcome,
}

/// A plate as it was imported, with what a person said each cell is and how the analysis is to be run.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Marked {
    pub sheet: Sheet,
    pub marks: Vec<Mark>,
    pub settings: BTreeMap<String, String>,
    /// What to call a condition on the figure; see [`Analysis::labels`].
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
}

/// Who went into the run, as the analysis is given them: their codes, studies and conditions.
pub fn inputs(store: &Store, run: &Node) -> Vec<plugin::Input> {
    run.inputs.iter().map(|l| one_input(store, l)).collect()
}

fn one_input(store: &Store, link: &Link) -> plugin::Input {
    let mut out = plugin::Input { id: link.node.to_string(), code: link.code.clone(), study: link.study.clone(), ..Default::default() };
    // Its own graph has what it is of and was exposed to; without it, the text that came with the link.
    let found = store.track(link.track).and_then(|t| Some((t, t.node(link.node)?)));
    match found {
        Some((t, n)) => {
            out.label = n.label.clone();
            out.study = t.name.clone();
            for (id, about) in &t.about {
                out.conditions.push(Was { id: id.clone(), name: about.name.clone(), text: about.text.clone() });
            }
            for x in n.exposures().into_iter().filter(|x| !x.stain) {
                // The one that counts is the last of its kind (the medium it is in now).
                out.conditions.retain(|c| c.id != x.condition);
                out.conditions.push(Was { id: x.condition.clone(), name: x.name.clone(), text: x.text.clone() });
            }
        }
        None if !link.text.is_empty() => {
            out.conditions.push(Was { id: "conditions".into(), name: "Conditions".into(), text: link.text.clone() })
        }
        None => {}
    }
    out
}

/// What the analysis is given.
pub fn job(store: &Store, run: &Node, sheet: &Sheet, marks: &[Mark], settings: &BTreeMap<String, String>) -> Job {
    Job { values: sheet.rows.clone(), marks: marks.to_vec(), settings: settings.clone(), inputs: inputs(store, run) }
}

/// Run an analysis and record it. The entry holds the plate, the marks and the answer.
pub fn record(store: &mut Store, track: Uuid, entry: Entry, plugin: &Plugin, node: Uuid, marked: Marked) -> Result<Outcome> {
    let Marked { sheet, marks, settings, labels } = marked;
    let Some(run) = store.track(track).and_then(|t| t.node(node)) else { refuse!("This run isn't there") };
    if run.class != Class::Sample {
        refuse!("An analysis is of a run, not of a vessel");
    }
    if !plugin.analyses(&run.kind) {
        refuse!("{} doesn't analyse {}", plugin.name, run.kind_name);
    }
    let outcome = plugin::run(plugin, &job(store, run, &sheet, &marks, &settings))?;
    let analysis = Analysis {
        plugin: plugin.id.clone(),
        plugin_name: plugin.name.clone(),
        plugin_version: plugin.version,
        pin: plugin.pin.clone(),
        sheet,
        marks,
        settings,
        labels,
        outcome: outcome.clone(),
    };
    store.record(entry.draft_for(track, Action::Analysed { node, analysis: Box::new(analysis) }))?;
    Ok(outcome)
}

/// The analyses of a run, the latest last. A corrected one is left out.
pub fn of_node(track: &Track, node: Uuid) -> Vec<(&crate::event::Event, &Analysis)> {
    track
        .events
        .iter()
        .filter(|e| !track.voided.contains_key(&e.id))
        .filter_map(|e| match &e.action {
            Action::Analysed { node: at, analysis } if *at == node => Some((e, analysis.as_ref())),
            _ => None,
        })
        .collect()
}

/// Whether a newer analysis is installed than the one this was worked out with.
pub fn is_behind(analysis: &Analysis, now: &crate::plugin::Plugin) -> bool {
    match (&analysis.pin, &now.pin) {
        (Some(was), Some(is)) => was.commit != is.commit || was.files != is.files,
        // Nothing to compare: say nothing rather than cry wolf.
        _ => false,
    }
}

/// What worked an analysis out, in a line: "qPCR v1 · tshanebuckley/labtrack · a3f9c21".
pub fn worked_out_by(analysis: &Analysis) -> String {
    let name = format!("{} v{}", analysis.plugin_name, analysis.plugin_version);
    match &analysis.pin {
        Some(pin) if !pin.commit.is_empty() => format!("{name} · {}", pin.in_short()),
        _ => format!("{name} · not pinned"),
    }
}

/// What a run's analysis is worth saying in a list: "qPCR · 6 cDNAs · 2 genes".
pub fn in_short(analysis: &Analysis) -> String {
    let marked = analysis.marks.len();
    let figures: Vec<String> = analysis.outcome.figures.iter().take(2).map(|f| format!("{}: {}", f.name, f.value)).collect();
    let mut parts = vec![analysis.plugin_name.clone(), format!("{marked} wells")];
    parts.extend(figures);
    parts.join(" · ")
}

/// The conditions of a run's samples, for the settings that ask for one.
pub fn conditions_of(store: &Store, run: &Node) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for input in inputs(store, run) {
        for c in input.conditions {
            if !c.text.is_empty() && !out.contains(&c.text) {
                out.push(c.text);
            }
        }
    }
    out
}

/// How much of something at `have` makes `volume` of it at `want`, and how much buffer goes with it.
///
/// `C₁V₁ = C₂V₂`: there is no answer when the thing is already too dilute, which is worth saying rather than
/// giving a volume larger than the tube.
pub fn to_make(have: f64, want: f64, volume: f64) -> Option<(f64, f64)> {
    if !(have > 0.0 && want > 0.0 && volume > 0.0) || want > have {
        return None;
    }
    let take = want * volume / have;
    (take <= volume).then_some((take, volume - take))
}

/// The analyses that can be run on a sample, in a library.
pub fn which<'a>(plugins: &'a plugin::Plugins, lib: &Library, node: &Node) -> Vec<&'a Plugin> {
    let _ = lib;
    plugins.for_kind(&node.kind)
}
