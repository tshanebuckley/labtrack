//! The worksheets, start to finish, through the same functions the app calls.

use labtrack_core::event::{Action, Target};
use labtrack_core::library::Library;
use labtrack_core::make::{self, *};
use labtrack_core::state::in_short;
use labtrack_core::store::{Store, days_ago};
use labtrack_core::{Record, demo, report};
use serde_json::{Value, json};
use uuid::Uuid;

fn rec(v: Value) -> Record {
    v.as_object().unwrap().clone()
}
fn on(days: i64) -> Entry {
    Entry { date: days_ago(days), by: "SB".into(), note: String::new() }
}
fn open() -> (tempfile::TempDir, Store, Library) {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(&tmp.path().join("labtrack.db")).unwrap();
    (tmp, store, Library::built_in())
}
fn dish(n: u32) -> NewVessel {
    NewVessel { vessel: "dish_6cm".into(), count: Some(n), ..Default::default() }
}
fn organoids(s: &mut Store, lib: &Library, n: u32) -> (Uuid, Target) {
    let about =
        [("organoid_type".to_string(), rec(json!({"value": "Cortical"}))), ("cell_line".to_string(), rec(json!({"value": "H9"})))].into();
    let t =
        start(s, lib, on(20), Start { kind: "organoid".into(), name: "T".into(), day: Some(60), about, vessels: vec![dish(n)] }).unwrap();
    let source = Target::node(s.track(t).unwrap().nodes[0].id);
    (t, source)
}
fn culture(s: &mut Store, lib: &Library, wells: &str, coverslips: &str) -> (Uuid, Uuid) {
    let about = [("cell_line".to_string(), rec(json!({"value": "H9"})))].into();
    let plate = NewVessel { vessel: "plate_24".into(), wells: wells.into(), coverslips: coverslips.into(), ..Default::default() };
    let t = start(s, lib, on(10), Start { kind: "culture".into(), name: "C".into(), day: None, about, vessels: vec![plate] }).unwrap();
    (t, s.track(t).unwrap().nodes[0].id)
}
fn virus(name: &str) -> Record {
    rec(json!({"virus": name, "strain": "KOS", "moi": "0.1"}))
}
fn fix(from: &Target, n: u32) -> Take {
    Take { sample: "fixed_organoids".into(), from: vec![from.clone()], count: Some(n), ..Default::default() }
}
fn left(s: &Store, t: Uuid, x: &Target) -> Option<u32> {
    s.track(t).unwrap().spot(x).unwrap().count
}

#[test]
fn passage_and_fixation_keep_the_count() {
    let (_tmp, mut s, lib) = open();
    let (t, source) = organoids(&mut s, &lib, 20);
    let d = passage(&mut s, &lib, t, on(10), Passage { from: vec![source.clone()], to: vec![dish(5), dish(3)], used_up: false }).unwrap();
    assert_eq!(left(&s, t, &source), Some(12));
    let plate = Target::node(d[0]);
    let tube = take(&mut s, &lib, t, on(5), fix(&plate, 2)).unwrap()[0];
    assert_eq!((left(&s, t, &plate), left(&s, t, &Target::node(tube))), (Some(3), Some(2)));
    let e = take(&mut s, &lib, t, on(4), fix(&plate, 4)).unwrap_err().to_string();
    assert!(e.contains("has 3 left; 4 can't be taken"), "{e}");
    take(&mut s, &lib, t, on(4), fix(&plate, 3)).unwrap();
    assert!(!s.track(t).unwrap().spot(&plate).unwrap().active());
    let e = take(&mut s, &lib, t, on(3), fix(&plate, 1)).unwrap_err().to_string();
    assert!(e.contains("was used up on"), "{e}");
    // The age is the age on the day it was fixed: day 60, 15 days later.
    let row = report::rows(s.tracks()).into_iter().find(|r| r.node == tube).unwrap();
    assert_eq!((row.age, row.fixed, row.conditions.as_str()), (Some(75), Some(days_ago(5)), "H9, Cortical"));
}

#[test]
fn a_plate_takes_organoids_per_well() {
    let (_tmp, mut s, lib) = open();
    let (t, source) = organoids(&mut s, &lib, 20);
    let plate = NewVessel { vessel: "plate_6".into(), count: Some(3), wells: "A1-A3".into(), ..Default::default() };
    let p = passage(&mut s, &lib, t, on(9), Passage { from: vec![source.clone()], to: vec![plate], used_up: false }).unwrap()[0];
    assert_eq!(left(&s, t, &source), Some(11));
    assert_eq!(left(&s, t, &Target::well(p, "A2")), Some(3));
}

#[test]
fn conditions_go_with_what_is_taken_and_not_back() {
    let (_tmp, mut s, lib) = open();
    let (t, source) = organoids(&mut s, &lib, 20);
    let medium = |m: &str| rec(json!({"name": m}));
    apply(&mut s, &lib, t, on(19), "medium", medium("A"), vec![source.clone()]).unwrap();
    let d = passage(&mut s, &lib, t, on(10), Passage { from: vec![source.clone()], to: vec![dish(5), dish(5)], used_up: false }).unwrap();
    let (a, b) = (Target::node(d[0]), Target::node(d[1]));
    apply(&mut s, &lib, t, on(8), "medium", medium("B"), vec![a.clone()]).unwrap();
    let v = apply(&mut s, &lib, t, on(8), "virus_infection", virus("Mock"), vec![a.clone()]).unwrap();
    let tube = Target::node(take(&mut s, &lib, t, on(6), fix(&a, 1)).unwrap()[0]);
    make::other(&mut s, t, on(5), Action::Withdrawn { applied: v, targets: vec![a.clone()] }).unwrap();
    let days = |s: &Store, x: &Target| -> Vec<(String, Option<i64>)> {
        let today = days_ago(0);
        s.track(t).unwrap().spot(x).unwrap().exposures.iter().map(|e| (e.text.clone(), e.until.map(|u| (today - u).num_days()))).collect()
    };
    let a_days = [("A".to_string(), Some(8)), ("B".into(), None), ("Mock KOS MOI 0.1".into(), Some(5))];
    assert_eq!(days(&s, &a), a_days);
    // The tube was taken before the withdrawal: its virus was never withdrawn.
    assert_eq!(days(&s, &tube)[2].1, None);
    assert_eq!(days(&s, &b), [("A".to_string(), None)]);
    // Backdated to before the passage: both dishes and the tube have it.
    apply(&mut s, &lib, t, on(15), "treatment", rec(json!({"agents": [{"name": "DMSO"}]})), vec![source]).unwrap();
    for x in [&a, &b, &tube] {
        assert!(days(&s, x).iter().any(|e| e.0 == "DMSO"));
    }
    let e = make::other(&mut s, t, on(4), Action::Withdrawn { applied: v, targets: vec![b] }).unwrap_err().to_string();
    assert!(e.contains("not under that condition"), "{e}");
}

#[test]
fn wells_are_tracked_one_by_one() {
    let (_tmp, mut s, lib) = open();
    let (t, p) = culture(&mut s, &lib, "A1-B6", "row B");
    let w = |n: &str| Target::well(p, n);
    apply(&mut s, &lib, t, on(5), "virus_infection", virus("Zika virus"), vec![w("A1"), w("A2"), w("B1")]).unwrap();
    let take_ = |sample: &str, from: Vec<Target>, pooled| Take { sample: sample.into(), from, pooled, copies: 1, ..Default::default() };
    // Imaging leaves the well; a lysate uses it up; two wells can go into one tube.
    take(&mut s, &lib, t, on(4), take_("imaging", vec![w("A1")], false)).unwrap();
    assert_eq!(take(&mut s, &lib, t, on(3), take_("rna_lysate", vec![w("A1"), w("A3")], false)).unwrap().len(), 2);
    let pool = take(&mut s, &lib, t, on(3), take_("protein_lysate", vec![w("A2"), w("A4")], true)).unwrap();
    assert_eq!(pool.len(), 1);
    let track = s.track(t).unwrap();
    assert!(!track.spot(&w("A1")).unwrap().active() && track.spot(&w("A5")).unwrap().active());
    assert_eq!(in_short(&track.node(pool[0]).unwrap().exposures()).split(" (").next(), Some("ZIKV KOS MOI 0.1"));
    let children: Vec<_> = track.children(p).filter(|n| n.from.iter().any(|x| x.target == w("A1"))).map(|n| n.kind.as_str()).collect();
    assert_eq!(children, ["imaging", "rna_lysate"]);
    let e = take(&mut s, &lib, t, on(2), take_("coverslip", vec![w("A5")], false)).unwrap_err().to_string();
    assert!(e.contains("P-0001 A5 has no coverslip"), "{e}");
    assert!(take(&mut s, &lib, t, on(2), take_("coverslip", vec![w("B1")], false)).is_ok());
}

#[test]
fn a_vial_is_thawed_once() {
    let (_tmp, mut s, lib) = open();
    let about = [("cell_line".to_string(), rec(json!({"value": "H9"})))].into();
    let flask = NewVessel { vessel: "flask_t75".into(), passage: Some(4), ..Default::default() };
    let t = start(&mut s, &lib, on(9), Start { kind: "culture".into(), name: "C".into(), day: None, about, vessels: vec![flask.clone()] })
        .unwrap();
    let f = Target::node(s.track(t).unwrap().nodes[0].id);
    let v = take(
        &mut s,
        &lib,
        t,
        on(8),
        Take { sample: "frozen_vial".into(), from: vec![f.clone()], copies: 3, location: "LN2".into(), ..Default::default() },
    )
    .unwrap();
    assert_eq!(v.len(), 3);
    assert_eq!(s.track(t).unwrap().node(v[2]).unwrap().location, "LN2");
    let thaw =
        |s: &mut Store| passage(s, &lib, t, on(1), Passage { from: vec![Target::node(v[0])], to: vec![flask.clone()], used_up: true });
    thaw(&mut s).unwrap();
    assert!(thaw(&mut s).unwrap_err().to_string().contains("FV-0001 was used up"));
}

#[test]
fn a_mistake_is_kept_and_no_longer_counts() {
    let (_tmp, mut s, lib) = open();
    let (t, source) = organoids(&mut s, &lib, 20);
    let d = passage(&mut s, &lib, t, on(9), Passage { from: vec![source.clone()], to: vec![dish(5)], used_up: false }).unwrap()[0];
    let passed = s.track(t).unwrap().events.last().unwrap().id;
    take(&mut s, &lib, t, on(8), fix(&Target::node(d), 2)).unwrap();
    let fixed = s.track(t).unwrap().events.last().unwrap().id;
    let e = s.void(t, passed, "SB", "wrong dish").unwrap_err().to_string();
    assert!(e.contains("later entries depend"), "{e}");
    assert!(s.void(t, fixed, "SB", " ").is_err());
    s.void(t, fixed, "SB", "wrong tube").unwrap();
    assert_eq!(left(&s, t, &Target::node(d)), Some(5));
    s.void(t, passed, "SB", "wrong dish").unwrap();
    assert_eq!(left(&s, t, &source), Some(20));
    let track = s.track(t).unwrap();
    assert_eq!((track.events.len(), track.voided.len()), (5, 2));
    assert!(s.void(t, passed, "SB", "again").is_err());
    // Its code is not given again.
    assert_eq!(s.next_codes("D", 2), ["D-0003", "D-0004"]);
}

#[test]
fn what_cannot_be_is_refused_and_leaves_nothing() {
    let (_tmp, mut s, lib) = open();
    let (t, source) = organoids(&mut s, &lib, 6);
    let n = s.track(t).unwrap().events.len();
    let mut no = |e: Entry, x: Take, why: &str| {
        let said = take(&mut s, &lib, t, e, x).unwrap_err().to_string();
        assert!(said.contains(why), "{said}");
    };
    no(on(-1), fix(&source, 1), "in the future");
    no(on(30), fix(&source, 1), "before the start");
    no(Entry { by: " ".into(), ..on(1) }, fix(&source, 1), "Initials");
    no(on(1), Take { count: None, ..fix(&source, 1) }, "how many");
    no(on(1), Take { fields: rec(json!({"collected": "soon"})), ..fix(&source, 1) }, "not a date");
    assert_eq!(s.track(t).unwrap().events.len(), n);
    let two = Passage { from: vec![source], to: vec![dish(4), dish(4)], used_up: false };
    assert!(passage(&mut s, &lib, t, on(1), two).unwrap_err().to_string().contains("has 6 left; 8"));
}

#[test]
fn reopening_gives_the_same_and_one_window_at_a_time() {
    let (tmp, mut s, lib) = open();
    demo::fill(&mut s, &lib).unwrap();
    let before = report::csv(&report::rows(s.tracks())).unwrap();
    let path = tmp.path().join("labtrack.db");
    assert!(Store::open(&path).err().unwrap().to_string().contains("another labtrack window"));
    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!(report::csv(&report::rows(s.tracks())).unwrap(), before);
    drop(s);
    let db = rusqlite::Connection::open(&path).unwrap();
    for sql in ["DELETE FROM events", "UPDATE events SET by = 'X'"] {
        assert!(db.execute(sql, []).unwrap_err().to_string().contains("events are never"));
    }
}

#[test]
fn some_or_all_graphs_go_to_another_database() {
    let (_a, mut a, lib) = open();
    let (_b, mut b, _) = open();
    demo::fill(&mut a, &lib).unwrap();
    let one = a.tracks()[1].id;
    let send = |a: &Store, ids: Option<&[Uuid]>| serde_json::from_str(&serde_json::to_string(&a.bundle(ids)).unwrap()).unwrap();
    let n = b.bring_in(send(&a, Some(&[one]))).unwrap();
    assert_eq!((b.tracks().len(), n), (1, a.track(one).unwrap().events.len()));
    // The rest, and one entry more in the first graph: only what is new is added.
    let x = a.track(one).unwrap().nodes[0].targets();
    make::other(&mut a, one, Entry { note: "checked".into(), ..on(0) }, Action::Noted { targets: x }).unwrap();
    b.bring_in(send(&a, None)).unwrap();
    assert_eq!(b.bring_in(send(&a, None)).unwrap(), 0);
    let table = |s: &Store| report::csv(&report::rows(s.tracks())).unwrap();
    assert_eq!(table(&a), table(&b));
    // Someone changed the file: nothing is brought in.
    let mut bad = send(&a, None);
    let bundle: &mut labtrack_core::store::Bundle = &mut bad;
    bundle.graphs[0].events[1].by = "XX".into();
    assert!(b.bring_in(bad).unwrap_err().to_string().contains("nothing was brought in"));
}

#[test]
fn recap_gets_what_is_known() {
    let (_tmp, mut s, lib) = open();
    demo::fill(&mut s, &lib).unwrap();
    let find = |code: &str| s.tracks().iter().find_map(|t| Some((t, t.nodes.iter().find(|n| n.code == code)?))).unwrap();
    let get = |code: &str| -> Record {
        let (t, n) = find(code);
        report::recap_fields(t, n, &lib).into_iter().collect()
    };
    let slide = get("SL-0004"); // HSV-1 dish, fixed 4 days after infection
    assert_eq!(slide["viral_strain"], "KOS");
    assert_eq!(slide["moi"], json!(0.1));
    assert_eq!(slide["days_post_infection"], 4);
    assert_eq!(slide["organoid_age_days"], 71); // day 55 on the 24th day ago, fixed 8 days ago
    assert!(slide["stains"].as_str().unwrap().contains("ICP8 1:500 Mouse Alexa Fluor 488 Green"));
    assert!(!slide.contains_key("treatment") && !slide.contains_key("hours_post_infection"));
    let cover = get("CV-0003"); // well D5: virus and acyclovir
    assert_eq!(cover["treatment"], "Acyclovir 50 µM");
    assert!(!cover.contains_key("organoid_age_days") && !cover.contains_key("stains"));
    let yaml = report::recap_yaml(&[find("SL-0001"), find("SL-0004")], &lib);
    assert!(yaml.contains("  \"*SL-0004*\":\n    slide: \"SL-0004\"\n    viral_strain: \"KOS\""), "{yaml}");
    if let Ok(to) = std::env::var("LABTRACK_RECAP_OUT") {
        std::fs::write(to, yaml).unwrap(); // (to try it on recap itself)
    }
}

#[test]
fn a_coverslip_has_no_region_to_name() {
    let (_tmp, mut s, lib) = open();
    demo::fill(&mut s, &lib).unwrap();
    let find = |s: &Store, code: &str| s.tracks().iter().find_map(|t| Some((t.id, t.nodes.iter().find(|n| n.code == code)?.id))).unwrap();
    let one = |v: Value| rec(json!({"sections": [{"stains": [v]}]}));
    let good = json!({"target": "ICP8", "color": "Green"});
    let (t, cover) = find(&s, "CV-0001");
    let mut stain_ = |t, n, v| make::stain(&mut s, &lib, t, on(1), "panel", one(v), vec![Target::node(n)]);
    stain_(t, cover, good.clone()).unwrap();
    assert!(stain_(t, cover, json!({"target": "ICP8"})).unwrap_err().to_string().contains("Color is missing"));
    let (_, slide) = find(&s, "SL-0002");
    let (t, _) = find(&s, "SL-0002");
    let mut stain_ = |n, v| make::stain(&mut s, &lib, t, on(1), "panel", one(v), vec![Target::node(n)]);
    assert!(stain_(slide, good.clone()).unwrap_err().to_string().contains("Position is missing"));
    let (_, block) = find(&s, "BL-0001");
    let e = make::stain(&mut s, &lib, t, on(1), "panel", one(good), vec![Target::node(block)]).unwrap_err().to_string();
    assert!(e.contains("BL-0001 can't be stained"), "{e}");
}
