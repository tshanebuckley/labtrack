//! Who is holding an experiment, and how long it stays held after they stop touching it.
//!
//! A lease is not something that happened to a graph, it is who has it now, so it is kept beside
//! the entries rather than among them: replaying a graph in a year's time should not replay who
//! had it on a Tuesday.

use chrono::{DateTime, Duration, FixedOffset};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use uuid::Uuid;

/// A graph checked out: who has it, on which computer, and until when if they stop working.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lease {
    pub track: Uuid,
    /// Initials, as entries are signed.
    pub holder: String,
    pub computer: String,
    pub taken: DateTime<FixedOffset>,
    pub until: DateTime<FixedOffset>,
}

impl Lease {
    /// Still held at that moment. A lease that has run out is not held by anyone, whatever it says.
    pub fn live(&self, now: DateTime<FixedOffset>) -> bool {
        now < self.until
    }
    /// Held by this person on this computer, and still live.
    pub fn mine(&self, holder: &str, computer: &str, now: DateTime<FixedOffset>) -> bool {
        self.live(now) && self.holder == holder && self.computer == computer
    }
}

/// How long a lease survives untouched, by step.
///
/// The steps differ: taking a lysate is minutes, reading a 96-well plate into a qPCR run is an
/// afternoon. Long enough that counting a plate by eye does not lose the lease, short enough that
/// a laptop shut on Friday does not hold an experiment all weekend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Quiet {
    /// Minutes, by step id. A step that isn't named here gets `otherwise`.
    pub minutes: BTreeMap<String, u32>,
    pub otherwise: u32,
}

impl Default for Quiet {
    /// Starting values, meant to be changed by a lab that finds them wrong.
    fn default() -> Self {
        let named = [
            // A microscope session is one long sitting.
            ("imaging", 240),
            // Counting by eye across a 24-well plate, twice.
            ("plaque", 180),
            // Importing a plate, checking it, saying what each well is.
            ("qpcr", 120),
            ("bca", 120),
            // Sectioning and staining run long and are hard to leave.
            ("slide", 120),
            ("coverslip", 120),
            ("oct_block", 120),
        ];
        Self { minutes: named.into_iter().map(|(k, v)| (k.to_string(), v)).collect(), otherwise: 30 }
    }
}

impl Quiet {
    /// How long a lease lasts untouched while this step is being worked on.
    pub fn after(&self, step: &str) -> Duration {
        Duration::minutes(self.minutes.get(step).copied().unwrap_or(self.otherwise) as i64)
    }
    /// When a lease taken (or renewed) now, working on this step, would run out.
    pub fn until(&self, now: DateTime<FixedOffset>, step: &str) -> DateTime<FixedOffset> {
        now + self.after(step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<FixedOffset> {
        DateTime::parse_from_rfc3339(s).unwrap()
    }

    #[test]
    fn a_lease_is_held_until_it_runs_out() {
        let lease = Lease {
            track: Uuid::now_v7(),
            holder: "SB".into(),
            computer: "bench-1".into(),
            taken: at("2026-12-27T09:00:00Z"),
            until: at("2026-12-27T09:30:00Z"),
        };
        assert!(lease.live(at("2026-12-27T09:29:59Z")));
        assert!(!lease.live(at("2026-12-27T09:30:00Z")), "it is not held at the moment it runs out");
        assert!(lease.mine("SB", "bench-1", at("2026-12-27T09:10:00Z")));
        assert!(!lease.mine("SB", "hood-2", at("2026-12-27T09:10:00Z")), "the same person on another computer is not the holder");
        assert!(!lease.mine("LD", "bench-1", at("2026-12-27T09:10:00Z")));
        assert!(!lease.mine("SB", "bench-1", at("2026-12-27T10:00:00Z")), "run out is run out, even for the holder");
    }

    #[test]
    fn a_step_that_takes_an_afternoon_is_given_one() {
        let q = Quiet::default();
        assert_eq!(q.after("imaging"), Duration::hours(4));
        assert_eq!(q.after("rna_lysate"), Duration::minutes(30), "a step nobody named gets the ordinary time");
        assert_eq!(q.until(at("2026-12-27T09:00:00Z"), "qpcr"), at("2026-12-27T11:00:00Z"));
        // a lab that finds them wrong moves them
        let mut q = q;
        q.minutes.insert("rna_lysate".into(), 90);
        q.otherwise = 15;
        assert_eq!((q.after("rna_lysate"), q.after("cdna")), (Duration::minutes(90), Duration::minutes(15)));
    }

    #[test]
    fn the_times_survive_being_written_down() {
        let q = Quiet::default();
        let text = serde_json::to_string(&q).unwrap();
        assert_eq!(serde_json::from_str::<Quiet>(&text).unwrap(), q);
    }
}
