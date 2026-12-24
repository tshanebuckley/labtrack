//! Two computers that share graphs through a repository, with a stand-in for GitHub.

use labdomain::data;
use labdomain::github::{Error, Repo, Role};
use labdomain::stand_in::StandIn;
use labtrack_core::event::{Action, Target, moment};
use labtrack_core::library::Library;
use labtrack_core::make::{self, *};
use labtrack_core::store::Store;
use labtrack_core::sync::{self, Keep, Share, Took};
use labtrack_core::{Record, demo, report};
use serde_json::{Value, json};
use uuid::Uuid;

struct Computer {
    store: Store,
    lib: Library,
    repo: Repo,
    _folder: tempfile::TempDir,
}
const REPO: &str = "lab/data";

impl Computer {
    fn new(hub: &StandIn) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let mut lib = Library::built_in();
        lib.storage = demo::units();
        let repo = Repo::new(REPO, Some("t")).unwrap().at(&hub.address).cached(&folder.path().join("cache"));
        let store = Store::open(&folder.path().join("t.db")).unwrap();
        sync::remember(&store, &repo.info().unwrap(), true).unwrap();
        let mut c = Self { store, lib, repo, _folder: folder };
        c.exchange(); // (gives it its tag)
        c
    }
    /// As the app does it: take in, push what is shared, and again when someone else was faster.
    fn exchange(&mut self) -> Took {
        for _ in 0..5 {
            let there = data::fetch(&self.repo).unwrap();
            let took = sync::take_in(&mut self.store, REPO, &there).unwrap();
            self.store.settle(&mut self.lib).unwrap();
            let clashing: Vec<Uuid> = took.clashes.iter().map(|c| c.track).collect();
            let tracks: Vec<Uuid> = sync::shares(&self.store).into_keys().filter(|t| !clashing.contains(t)).collect();
            let push = sync::outgoing(&mut self.store, &self.lib, &there, &tracks, "PC").unwrap();
            match data::push(&self.repo, &there, &push, &sync::message(&self.store, &push, "SB")) {
                Ok(_) => sync::pushed(&mut self.store, REPO, &push).unwrap(),
                Err(Error::Moved) => continue,
                Err(e) => panic!("{e}"),
            }
            return took;
        }
        panic!("never got through");
    }
    fn table(&self) -> String {
        let mut lines: Vec<String> = report::csv(&report::rows(self.store.tracks())).unwrap().lines().map(String::from).collect();
        lines.sort();
        lines.join("\n")
    }
}

fn rec(v: Value) -> Record {
    v.as_object().unwrap().clone()
}
fn on(days: i64, by: &str) -> Entry {
    let day = chrono::Local::now().date_naive() - chrono::Duration::days(days);
    Entry { at: moment(day, "12:00").unwrap(), by: by.into(), ..Default::default() }
}
fn hub() -> StandIn {
    let hub = StandIn::new();
    hub.create(REPO, true, "t");
    Repo::new(REPO, Some("t")).unwrap().at(&hub.address).mark(Role::Data).unwrap();
    hub
}
/// A plate on `a`, shared, and on `b` too.
fn shared_plate(a: &mut Computer, b: &mut Computer) -> (Uuid, Uuid) {
    let about = [("cell_line".to_string(), rec(json!({"value": "H9"})))].into();
    let plate = NewVessel { vessel: "plate_24".into(), wells: "row A".into(), ..Default::default() };
    let form = Start { kind: "culture".into(), name: "Plate".into(), day: None, about, vessels: vec![plate] };
    let t = start(&mut a.store, &a.lib, on(10, "SB"), form).unwrap();
    sync::share(&a.store, t, Some(Share { repo: REPO.into(), automatic: true })).unwrap();
    a.exchange();
    assert_eq!(b.exchange().graphs, 1);
    (t, a.store.track(t).unwrap().nodes[0].id)
}
fn lyse(c: &mut Computer, t: Uuid, plate: Uuid, well: &str, days: i64, by: &str) -> Uuid {
    let place = Some(Put { unit: "FRZ-1".into(), box_name: "R".into(), position: String::new() });
    let form = Take { sample: "rna_lysate".into(), from: vec![Target::well(plate, well)], place, ..Default::default() };
    take(&mut c.store, &c.lib, t, on(days, by), form).unwrap()[0]
}

#[test]
fn two_computers_work_on_one_graph() {
    let hub = hub();
    let (mut a, mut b) = (Computer::new(&hub), Computer::new(&hub));
    assert_eq!((a.store.tag(), b.store.tag()), ("A".into(), "B".into()));
    let (t, plate) = shared_plate(&mut a, &mut b);
    // Each takes other wells, without having seen the other's.
    let one = lyse(&mut a, t, plate, "A1", 5, "SB");
    let two = lyse(&mut b, t, plate, "A2", 5, "LD");
    assert_eq!(sync::waiting(&a.store, REPO, t), 2);
    a.exchange();
    let took = b.exchange();
    assert_eq!((took.entries, took.clashes.len()), (2, 0));
    a.exchange();
    assert_eq!(a.table(), b.table());
    let code = |c: &Computer, n: Uuid| c.store.track(t).unwrap().node(n).unwrap().code.clone();
    assert_eq!((code(&b, one), code(&a, two)), ("RL-A0001".into(), "RL-B0001".into()));
    assert_eq!((sync::waiting(&a.store, REPO, t), sync::waiting(&b.store, REPO, t)), (0, 0));
    // Nothing new: no commit.
    let n = hub.commits(REPO);
    a.exchange();
    b.exchange();
    assert_eq!(hub.commits(REPO), n);
    // A label's code finds the sample, as it is now.
    let known = data::look_up(&a.repo, "rl-b0001").unwrap();
    assert_eq!((known[0].study.as_str(), known[0].item.code.as_str(), known[0].item.kind.as_str()), ("Plate", "RL-B0001", "RNA lysate"));
}

#[test]
fn a_clash_is_settled_once_for_all() {
    for keep in [Keep::Mine, Keep::Theirs] {
        let hub = hub();
        let (mut a, mut b) = (Computer::new(&hub), Computer::new(&hub));
        let (t, plate) = shared_plate(&mut a, &mut b);
        // The same well, used up on both. On b, more was done with what came of it.
        let one = lyse(&mut a, t, plate, "A1", 5, "SB");
        let two = lyse(&mut b, t, plate, "A1", 4, "LD");
        let place = Some(Put { unit: "FRZ-1".into(), box_name: "C".into(), position: String::new() });
        let cdna = Take { sample: "cdna".into(), from: vec![Target::node(two)], copies: 1, place, ..Default::default() };
        let cdna = take(&mut b.store, &b.lib, t, on(3, "LD"), cdna).unwrap()[0];
        let fine = lyse(&mut b, t, plate, "A3", 3, "LD");
        a.exchange();
        let before = b.table();
        let took = b.exchange();
        assert_eq!((took.clashes.len(), b.table()), (1, before.clone()), "nothing changes until someone decides");
        assert!(!hub.files(REPO).values().any(|f| f.contains(&two.to_string())), "nor is it pushed");
        let clash = &took.clashes[0];
        // Theirs: the lysate and where it was put. Ours: the lysate, the cDNA, and where both were put.
        assert_eq!((clash.theirs_out.len(), clash.mine_out.len()), (2, 4));
        assert!(clash.theirs_out[0].text().contains("P-A0001 A1 → RL-A0001"), "{}", clash.theirs_out[0].text());
        assert!(clash.theirs_out[0].why.contains("used up"), "{}", clash.theirs_out[0].why);
        sync::settle(&mut b.store, clash, keep, "LD").unwrap();
        b.exchange();
        assert_eq!(a.exchange().clashes.len(), 0, "the other computer needs no decision");
        assert_eq!(a.table(), b.table());
        let g = a.store.track(t).unwrap();
        let has = [one, two, cdna, fine].map(|n| g.node(n).is_some());
        assert_eq!(has, if keep == Keep::Mine { [false, true, true, true] } else { [true, false, false, true] });
        // What was taken back can still be read, with why.
        assert!(g.events.iter().any(|e| matches!(e.action, Action::Voided { .. }) && e.note.contains("Two computers")));
        // Its code no longer finds it.
        let gone = if keep == Keep::Mine { "RL-A0001" } else { "RL-B0001" };
        assert!(data::look_up(&a.repo, gone).unwrap().is_empty());
    }
}

#[test]
fn corrections_plans_and_completing_merge_too() {
    let hub = hub();
    let (mut a, mut b) = (Computer::new(&hub), Computer::new(&hub));
    let (t, plate) = shared_plate(&mut a, &mut b);
    let one = lyse(&mut a, t, plate, "A1", 5, "SB");
    let at = chrono::Local::now().fixed_offset() + chrono::Duration::days(1);
    let plan = Entry { at, by: "SB".into(), mode: Mode::Planned, ..Default::default() };
    let form = Take { sample: "imaging".into(), from: vec![Target::well(plate, "A2")], ..Default::default() };
    take(&mut a.store, &a.lib, t, plan, form).unwrap();
    a.exchange();
    b.exchange();
    let g = b.store.track(t).unwrap();
    let plan = g.plans[0].event;
    let events = |g: &labtrack_core::state::Track| -> Vec<Uuid> {
        g.events.iter().filter(|e| matches!(e.action, Action::Derived { .. } | Action::Stored { .. })).map(|e| e.id).rev().collect()
    };
    let made = events(g);
    // Both take the same entries back: no clash.
    for c in [&mut a, &mut b] {
        for e in &made {
            c.store.void(t, *e, "SB", "wrong well").unwrap();
        }
    }
    a.exchange();
    assert_eq!(b.exchange().clashes.len(), 0);
    a.exchange();
    assert!(a.store.track(t).unwrap().node(one).is_none() && a.table() == b.table());
    // Both carry the plan out: only one of them can have.
    for (c, by) in [(&mut a, "SB"), (&mut b, "LD")] {
        carry_out(&mut c.store, &c.lib, t, on(0, by).max_now(), plan, Changes::default()).unwrap();
    }
    a.exchange();
    let took = b.exchange();
    assert!(took.clashes[0].theirs_out[0].why.contains("already"), "{:?}", took.clashes[0].theirs_out);
    sync::settle(&mut b.store, &took.clashes[0], Keep::Theirs, "LD").unwrap();
    b.exchange();
    a.exchange();
    assert_eq!(a.table(), b.table());
    // One completes the study while the other goes on: also for a person to decide.
    make::complete(&mut a.store, t, on(0, "SB").max_now(), true).unwrap();
    let place = Some(Put { unit: "FRZ-1".into(), box_name: "R".into(), position: String::new() });
    let form = Take { sample: "rna_lysate".into(), from: vec![Target::well(plate, "A4")], place, ..Default::default() };
    take(&mut b.store, &b.lib, t, on(0, "LD").max_now(), form).unwrap();
    a.exchange();
    let took = b.exchange();
    assert_eq!(took.clashes.len(), 1);
    sync::settle(&mut b.store, &took.clashes[0], Keep::Mine, "LD").unwrap();
    b.exchange();
    a.exchange();
    assert!(a.table() == b.table() && a.store.track(t).unwrap().completed.is_none());
}
trait MaxNow {
    fn max_now(self) -> Self;
}
impl MaxNow for Entry {
    /// Noon today may be later than now.
    fn max_now(mut self) -> Self {
        self.at = self.at.min(chrono::Local::now().fixed_offset());
        self
    }
}

#[test]
fn everything_travels_and_codes_from_before_stay() {
    let hub = hub();
    // A computer that was used alone, with codes without a tag, and another one like it.
    let mut a = Computer::new(&hub);
    a.store.set("tag", "").unwrap();
    demo::fill(&mut a.store, &mut a.lib, a._folder.path()).unwrap();
    for t in a.store.tracks().iter().map(|t| t.id).collect::<Vec<_>>() {
        sync::share(&a.store, t, Some(Share { repo: REPO.into(), automatic: false })).unwrap();
    }
    a.exchange();
    assert_eq!(a.store.next_codes("SL", 1), ["SL-A0007"]);
    let mut b = Computer::new(&hub);
    assert_eq!(b.store.tracks().len(), 7);
    assert_eq!(a.table(), b.table());
    assert_eq!(b.store.next_codes("SL", 1), ["SL-B0007"]);
    assert_eq!(b.store.templates().len(), 5);
    let q = |c: &str| labtrack_core::query::Filter { codes: c.into(), ..Default::default() };
    assert_eq!(labtrack_core::query::find(&b.store, &q("SL-2 to SL-4")).unwrap().len(), 3);
    // Tampered with on github.com: that graph says so, the others go on.
    let path = hub.files(REPO).into_iter().find(|(p, t)| p.starts_with("graphs/") && t.contains("\"by\":\"LD\"")).unwrap();
    hub.edit(REPO, &path.0, &path.1.replace("\"by\":\"LD\"", "\"by\":\"XX\""));
    let there = data::fetch(&b.repo).unwrap();
    let took = sync::take_in(&mut b.store, REPO, &there).unwrap();
    assert!(took.problems.len() == 1 && took.problems[0].contains("someone edited the file"), "{:?}", took.problems);
    // The same code on two computers, from before they had tags: said, not hidden.
    let mut c = Computer::new(&hub);
    c.store.set("tag", "").unwrap();
    assert!(c.store.duplicates().is_empty());
    demo::fill(&mut c.store, &mut c.lib, c._folder.path()).unwrap();
    assert_eq!(c.store.duplicates().len(), 0);
    let apart = tempfile::tempdir().unwrap().keep();
    let alone = Store::open(&apart.join("t.db")).map(|mut s| {
        demo::fill(&mut s, &mut c.lib, &apart).unwrap();
        s
    });
    c.store.bring_in(alone.unwrap().bundle(None)).unwrap();
    let twice = c.store.duplicates();
    assert!(twice.iter().any(|(code, at)| code == "SL-0001" && at.len() == 2), "{twice:?}");
}

#[test]
fn modules_go_through_a_repository_of_their_own() {
    let hub = StandIn::new();
    hub.create("lab/modules", false, "t");
    let repo = Repo::new("lab/modules", Some("t")).unwrap().at(&hub.address);
    repo.mark(Role::Modules).unwrap();
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    Library::prepare(a.path()).unwrap();
    std::fs::write(a.path().join("samples/dna.yaml"), "id: dna\nname: DNA\nprefix: DN\nfrom: [vessel]\n").unwrap();
    std::fs::write(a.path().join("graphs/x.yaml"), "id: x\nname: X\n").unwrap();
    let mine = sync::own_files(a.path(), Role::Modules);
    assert_eq!(mine.keys().collect::<Vec<_>>(), ["samples/dna.yaml"], "templates have another repository");
    labdomain::files::save(&repo, &repo.snapshot().unwrap(), mine, "x").unwrap();
    hub.edit("lab/modules", "samples/../../evil.json", "{}");
    hub.edit("lab/modules", "samples/bad.yaml", "id: bad\nname: Bad\nprefix: b1\n");
    let there = repo.snapshot().unwrap();
    let c = sync::compare(&Default::default(), &there, &Default::default(), Role::Modules);
    assert_eq!(c.pull, ["samples/bad.yaml", "samples/dna.yaml"]);
    let files = labdomain::files::read(&repo, &there, &c.pull).unwrap();
    let e = sync::take_files(b.path(), Role::Modules, &files).unwrap_err().to_string();
    assert!(e.contains("bad.yaml") && !b.path().join("samples/dna.yaml").exists(), "{e}");
    let files = labdomain::files::read(&repo, &there, &c.pull[1..]).unwrap();
    sync::take_files(b.path(), Role::Modules, &files).unwrap();
    assert!(b.path().join("samples/dna.yaml").exists());
}
