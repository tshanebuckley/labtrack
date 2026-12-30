//! The worksheets, start to finish, through the same functions the app calls.

use chrono::NaiveDate;
use labtrack_core::event::{Action, Target, moment};
use labtrack_core::library::Library;
use labtrack_core::make::{self, *};
use labtrack_core::state::{Node, Track, in_short};
use labtrack_core::store::Store;
use labtrack_core::{Record, demo, report, share};
use serde_json::{Value, json};
use uuid::Uuid;

fn rec(v: Value) -> Record {
    v.as_object().unwrap().clone()
}
fn days_ago(n: i64) -> NaiveDate {
    chrono::Local::now().date_naive() - chrono::Duration::days(n)
}
/// At noon, some days ago; today, now.
fn on(days: i64) -> Entry {
    let at = if days == 0 { chrono::Local::now().fixed_offset() } else { moment(days_ago(days), "12:00").unwrap() };
    Entry { at, by: "SB".into(), ..Default::default() }
}
fn at(days: i64, time: &str) -> Entry {
    Entry { at: moment(days_ago(days), time).unwrap(), ..on(days) }
}
fn put(unit: &str, box_name: &str) -> Option<Put> {
    Some(Put { unit: unit.into(), box_name: box_name.into(), position: String::new() })
}
fn open() -> (tempfile::TempDir, Store, Library) {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open(&tmp.path().join("labtrack.db")).unwrap();
    let mut lib = Library::built_in();
    lib.storage = demo::units();
    (tmp, store, lib)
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
    assert_eq!((row.age, row.fixed.map(|f| f.date), row.conditions.as_str()), (Some(75), Some(days_ago(5)), "H9, Cortical"));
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
        s.track(t)
            .unwrap()
            .spot(x)
            .unwrap()
            .exposures
            .iter()
            .map(|e| (e.text.clone(), e.until.map(|u| (today - u.date).num_days())))
            .collect()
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
    let take_ = |sample: &str, from: Vec<Target>, pooled| Take {
        sample: sample.into(),
        from,
        pooled,
        copies: 1,
        place: put("FRZ-1", "7"),
        ..Default::default()
    };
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
        Take { sample: "frozen_vial".into(), from: vec![f.clone()], copies: 3, place: put("LN2-1", "3"), ..Default::default() },
    )
    .unwrap();
    assert_eq!(v.len(), 3);
    assert_eq!(s.track(t).unwrap().node(v[2]).unwrap().location, "LN2-1 (-196 °C), box 3");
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
    let (tmp, mut s, mut lib) = open();
    demo::fill(&mut s, &mut lib, tmp.path()).unwrap();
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
    let (_a, mut a, mut lib) = open();
    let (_b, mut b, _) = open();
    demo::fill(&mut a, &mut lib, _a.path()).unwrap();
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
    bundle.graphs.iter_mut().find(|g| g.events.len() > 1).unwrap().events[1].by = "XX".into();
    assert!(b.bring_in(bad).unwrap_err().to_string().contains("nothing was brought in"));
}

/// The metadata file says what a slide is, in labdomain's vocabulary and naming no program. What a
/// consumer used to be handed ready-made (hours post infection, days post infection) it now works out
/// for itself, so the test is that everything those were made from is still there to work them out with.
#[test]
fn the_metadata_file_carries_what_a_slide_is() {
    let (_tmp, mut s, mut lib) = open();
    demo::fill(&mut s, &mut lib, _tmp.path()).unwrap();
    let find = |code: &str| s.tracks().iter().find_map(|t| Some((t, t.nodes.iter().find(|n| n.code == code)?))).unwrap();
    let text = share::document(&[find("SL-0001"), find("SL-0004")], &lib).unwrap();
    let doc: Value = serde_json::from_str(text.lines().filter(|l| !l.starts_with('#')).collect::<String>().as_str()).unwrap();
    let item = |code: &str| {
        doc["items"].as_array().unwrap().iter().find(|i| i["code"] == code).unwrap_or_else(|| panic!("{code} is in it")).clone()
    };

    let slide = item("SL-0004"); // HSV-1 dish, fixed 4 days after infection
    assert_eq!(slide["age_days"], 71); // day 55 on the 24th day ago, fixed 8 days ago
    let infection = slide["exposures"].as_array().unwrap().iter().find(|x| x["condition"] == "virus_infection").unwrap().clone();
    assert_eq!(infection["record"]["strain"], "KOS");
    assert_eq!(infection["record"]["moi"], json!("0.1"));
    // Both ends of the four days: when it was infected, and when it was fixed.
    assert!(infection["from"].as_str().unwrap().starts_with("20"), "{infection}");
    assert!(slide["fixed"].as_str().unwrap().starts_with("20"), "{slide}");
    assert!(slide["stains"].to_string().contains("ICP8"), "{slide}");

    // A coverslip from well D5: virus and acyclovir, no organoid age of its own.
    let text = share::document(&[find("CV-0003")], &lib).unwrap();
    let doc: Value = serde_json::from_str(text.lines().filter(|l| !l.starts_with('#')).collect::<String>().as_str()).unwrap();
    let cover = doc["items"][0].clone();
    assert_eq!(cover["code"], "CV-0003");
    assert!(cover["exposures"].to_string().contains("Acyclovir"), "{cover}");
    assert!(cover["age_days"].is_null() && cover["stains"].is_null());

    // It names no program, and nothing is mapped to anyone's field names.
    let all = text.to_lowercase();
    for named in ["recap", "iris", "napari", "imagej"] {
        assert!(!all.contains(named), "the file names {named}");
    }
}

#[test]
fn a_coverslip_has_no_region_to_name() {
    let (_tmp, mut s, mut lib) = open();
    demo::fill(&mut s, &mut lib, _tmp.path()).unwrap();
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

#[test]
fn hours_count_and_order_the_day() {
    let (_tmp, mut s, lib) = open();
    let (t, source) = organoids(&mut s, &lib, 20);
    // Typed in the wrong order: the virus went on at 9:30, before the 14:00 fixation.
    let tube = Target::node(take(&mut s, &lib, t, at(5, "14:00"), fix(&source, 2)).unwrap()[0]);
    apply(&mut s, &lib, t, at(5, "9:30"), "virus_infection", virus("Zika virus"), vec![source.clone()]).unwrap();
    apply(&mut s, &lib, t, at(5, "15:00"), "treatment", rec(json!({"agents": [{"name": "DMSO"}]})), vec![source.clone()]).unwrap();
    let track = s.track(t).unwrap();
    let texts: Vec<_> = track.spot(&tube).unwrap().exposures.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(texts, ["Virus infection"]);
    // The file gives both ends of the four and a half hours, with their times, and not the hours itself.
    let item = shared(track, track.node(tube.node).unwrap(), &lib);
    let infection = item["exposures"].as_array().unwrap().iter().find(|x| x["condition"] == "virus_infection").unwrap().clone();
    assert!(infection["from"].as_str().unwrap().ends_with("T09:30"), "{infection}");
    assert!(item["fixed"].as_str().unwrap().ends_with("T14:00"), "{item}");
    // Before the dish was there, on the same day:
    let e = apply(&mut s, &lib, t, at(20, "8:00"), "virus_infection", virus("Mock"), vec![source]).unwrap_err().to_string();
    assert!(e.contains("before the start"), "{e}");
    for (text, ok) in [("14:30", true), ("1430", true), ("2:30 PM", true), ("", false), ("25:00", false), ("noon", false)] {
        assert_eq!(moment(days_ago(1), text).is_ok(), ok, "{text}");
    }
}

/// What labtrack 0.1.0 wrote (no times, places as text) is read as it is.
#[test]
fn entries_of_the_first_version_still_open() {
    let (tmp, mut s, lib) = open();
    let (t, source) = organoids(&mut s, &lib, 5);
    apply(&mut s, &lib, t, on(9), "virus_infection", virus("Zika virus"), vec![source.clone()]).unwrap();
    let mut bundle = serde_json::to_value(s.bundle(None)).unwrap();
    for e in bundle["graphs"][0]["events"].as_array_mut().unwrap() {
        e.as_object_mut().unwrap().remove("at");
    }
    let mut old = bundle["graphs"][0]["events"][1].clone();
    old["id"] = json!(Uuid::now_v7());
    old["action"] = json!("stored");
    old["nodes"] = json!([source.node]);
    old["location"] = json!("4 °C fridge");
    bundle["graphs"][0]["events"].as_array_mut().unwrap().push(old);
    let mut b = Store::open(&tmp.path().join("old.db")).unwrap();
    b.bring_in(serde_json::from_value(bundle).unwrap()).unwrap();
    let node = b.track(t).unwrap().node(source.node).unwrap().clone();
    assert_eq!(
        (node.location.as_str(), node.place.is_none(), node.exposures()[0].from.to_string()),
        ("4 °C fridge", true, days_ago(9).to_string())
    );
    // A new entry, with its time, goes on from there.
    let tube = take(&mut b, &lib, t, at(5, "14:00"), fix(&source, 2)).unwrap()[0];
    let track = b.track(t).unwrap();
    // The infection was written before labtrack kept times, so it is a day alone: four days can be
    // counted from it, and hours cannot, however exact the fixation it is counted to.
    let item = shared(track, track.node(tube).unwrap(), &lib);
    let infection = item["exposures"].as_array().unwrap().iter().find(|x| x["condition"] == "virus_infection").unwrap().clone();
    assert_eq!(infection["from"], json!(days_ago(9).to_string()));
    assert_eq!(item["fixed"], json!(format!("{}T14:00", days_ago(5))));
}

#[test]
fn frozen_samples_say_their_unit_and_box() {
    let (_tmp, mut s, lib) = open();
    let (t, p) = culture(&mut s, &lib, "A1-A4", "none");
    let mut lyse = |well: &str, place| {
        take(&mut s, &lib, t, on(2), Take { sample: "rna_lysate".into(), from: vec![Target::well(p, well)], place, ..Default::default() })
    };
    for place in [None, put("FRZ-1", " ")] {
        assert!(lyse("A1", place).unwrap_err().to_string().contains("which storage unit and box"));
    }
    assert!(lyse("A1", put("FRZ-9", "1")).unwrap_err().to_string().contains("Choose a storage unit"));
    let tube = lyse("A1", put("frz-1", "RNA 2")).unwrap()[0];
    let row = |s: &Store| report::rows(s.tracks()).into_iter().find(|r| r.node == tube).unwrap();
    let place = row(&s).place;
    assert_eq!(
        (place.unit.as_str(), place.unit_name.as_str(), place.temperature, place.box_name.as_str()),
        ("FRZ-1", "Tall freezer", Some(-80.), "RNA 2")
    );
    make::put(&mut s, &lib, t, on(1), vec![tube], &Put { unit: "LN2-1".into(), box_name: "9".into(), position: "C3".into() }).unwrap();
    assert_eq!(row(&s).location, "LN2-1 (-196 °C), box 9, C3");
    assert!(
        make::put(&mut s, &lib, t, on(1), vec![tube], &put("LN2-1", "").unwrap()).unwrap_err().to_string().contains("Name the box RL-0001")
    );
    let csv = report::csv(&report::rows(s.tracks())).unwrap();
    assert!(csv.contains(",LN2-1,-196,9,C3,"), "{csv}");
}

#[test]
fn a_completed_study_keeps_its_samples() {
    let (_tmp, mut s, lib) = open();
    let (t, source) = organoids(&mut s, &lib, 6);
    let tube = take(&mut s, &lib, t, on(9), fix(&source, 2)).unwrap()[0];
    let e = make::complete(&mut s, t, on(5), false).unwrap_err().to_string();
    assert!(e.contains("still in culture: D-0001"), "{e}");
    make::complete(&mut s, t, on(5), true).unwrap();
    assert!(s.track(t).unwrap().completed.is_some() && !s.track(t).unwrap().spot(&source).unwrap().active());
    make::put(&mut s, &lib, t, on(4), vec![tube], &put("FRG-1", "").unwrap()).unwrap();
    let embed =
        Take { sample: "oct_block".into(), from: vec![Target::node(tube)], count: Some(1), place: put("FRZ-1", "1"), ..Default::default() };
    let e = take(&mut s, &lib, t, on(3), embed.clone()).unwrap_err().to_string();
    assert!(e.contains("completed on") && e.contains("reopen it first"), "{e}");
    // Something that was forgotten, from before it was completed, can still be recorded.
    take(&mut s, &lib, t, on(6), embed.clone()).unwrap();
    make::other(&mut s, t, on(2), Action::Reopened).unwrap();
    take(&mut s, &lib, t, on(1), embed).unwrap();
}

#[test]
fn studies_are_found_by_what_was_done() {
    let (_tmp, mut s, mut lib) = open();
    demo::fill(&mut s, &mut lib, _tmp.path()).unwrap();
    let found = |words: &[&str]| s.tracks().iter().filter(|t| report::is_about(t, words)).map(|t| t.name.as_str()).collect::<Vec<_>>();
    assert_eq!(found(&["prvabc59", "wtc-11"]), ["Zika virus pilot"]);
    assert_eq!(found(&["acyclovir"]).len(), 3, "the two studies and the plaque assay named for it");
    assert_eq!(found(&["map2"]), ["Cortical organoids, HSV-1 and acyclovir"]);
    assert_eq!(found(&["written up"]), ["Zika virus pilot"]);
    assert!(found(&["acyclovir", "zika"]).is_empty());
}

#[test]
fn labels_for_labelforge_hold_every_detail() {
    let (_tmp, mut s, mut lib) = open();
    demo::fill(&mut s, &mut lib, _tmp.path()).unwrap();
    let find = |codes: &[&str]| -> Vec<_> {
        codes.iter().map(|c| s.tracks().iter().find_map(|t| Some((t, t.nodes.iter().find(|n| n.code == *c)?))).unwrap()).collect()
    };
    let doc = share::labels(&find(&["SL-0004", "SL-0001"]), &lib).unwrap();
    let slide = &doc.items[0];
    assert_eq!((slide.what.as_str(), slide.age_days, slide.of["cell_line"].as_str()), ("slide", Some(71), "H9"));
    let hsv = slide.exposures.iter().find(|x| x.condition == "virus_infection").unwrap();
    assert_eq!((&hsv.record["time"], &hsv.record["time_unit"]), (&json!("4"), &json!("days post infection")));
    assert_eq!(slide.stains[0].record["sections"].as_array().unwrap().len(), 3);
    let of = |k: &str| slide.details.get(k).map(String::as_str);
    assert_eq!((of("Section thickness"), of("Fixative")), (Some("20 µm"), Some("4% PFA")));
    assert_eq!(slide.made_from.iter().map(|f| f.named()).collect::<Vec<_>>(), ["BL-0002"]);
    assert!(of("From").is_none(), "lineage is a field now, not a line of text in the details");
    assert_eq!(slide.place.as_ref().unwrap().box_name, "Slides 11");
    // It reads back whole, from as many codes as it takes.
    let tubes = find(&["RL-0001", "RL-0002", "RL-0003", "RL-0004", "RL-0005", "RL-0006", "PL-0001", "FV-0001", "FX-0002", "BL-0001"]);
    let doc = share::labels(&tubes, &lib).unwrap();
    // A well is its own field, so a code with a space in it could not be read as one.
    let from = &doc.items[4].made_from;
    assert_eq!((from[0].code.as_str(), from[0].well.as_deref()), ("P-0001", Some("A5")));
    assert_eq!(from[0].named(), "P-0001 A5");
    let codes = doc.codes().unwrap();
    let mut parts = labdomain::Parts::default();
    let back = codes.iter().map(|c| parts.add(labdomain::Doc::read(c).unwrap())).last().unwrap().unwrap();
    assert_eq!(back, doc);
    let no = |codes: &[&str]| share::labels(&find(codes), &lib).unwrap_err().to_string();
    assert!(no(&["SL-0001", "RL-0001"]).contains("Slides and tubes"));
    assert!(no(&["IM-0001"]).contains("has no label"));
    if let Ok(dir) = std::env::var("LABTRACK_LABELS_OUT") {
        // (to try them on LabelForge itself)
        std::fs::write(format!("{dir}/tubes.txt"), codes.join("\n")).unwrap();
        let slides = share::labels(&find(&["SL-0001", "SL-0004", "SL-0005", "CV-0001"]), &lib).unwrap();
        std::fs::write(format!("{dir}/slides.txt"), slides.codes().unwrap().join("\n")).unwrap();
    }
}

fn planned(days: i64) -> Entry {
    let at = chrono::Local::now().fixed_offset() + chrono::Duration::days(days);
    Entry { at, by: "SB".into(), mode: Mode::Planned, ..Default::default() }
}

#[test]
fn a_plan_changes_nothing_until_it_is_done() {
    let (tmp, mut s, lib) = open();
    let (t, dish) = organoids(&mut s, &lib, 6);
    // A chain, each step on what the one before will make.
    let tube = take(&mut s, &lib, t, planned(1), fix(&dish, 4)).unwrap()[0];
    let block = |n| Take { sample: "oct_block".into(), from: vec![Target::node(tube)], count: Some(n), ..Default::default() };
    assert!(take(&mut s, &lib, t, planned(2), block(5)).unwrap_err().to_string().contains("4 left"));
    let blocks = take(&mut s, &lib, t, planned(2), block(4)).unwrap();
    let g = s.track(t).unwrap();
    assert_eq!((left(&s, t, &dish), g.nodes.len(), g.ahead().nodes.len(), g.plans.len()), (Some(6), 1, 3, 2));
    assert_eq!(g.ahead().spot(&dish).unwrap().count, Some(2));
    let code = g.ahead().node(tube).unwrap().code.clone();
    // Its code is taken: nothing else gets it.
    assert_ne!(s.next_codes("FX", 1)[0], code);
    assert!(make::complete(&mut s, t, on(0), true).unwrap_err().to_string().contains("planned"));
    assert_eq!(left(&s, t, &dish), Some(6), "nothing was discarded");

    // Done out of order, then in order and with a change: 3, not 4.
    let plans: Vec<Uuid> = s.track(t).unwrap().plans.iter().map(|p| p.event).collect();
    let store_in = |b: &str| Changes { place: put("FRZ-1", b), ..Default::default() };
    let early = carry_out(&mut s, &lib, t, on(0), plans[1], store_in("OCT 1")).unwrap_err().to_string();
    assert!(early.contains(&code), "{early} {code}");
    let three = Changes { counts: [(tube, 3)].into(), ..Default::default() };
    carry_out(&mut s, &lib, t, at(1, "10:00"), plans[0], three).unwrap();
    let g = s.track(t).unwrap();
    assert_eq!((left(&s, t, &dish), g.node(tube).unwrap().count(), &g.node(tube).unwrap().code), (Some(3), Some(3), &code));
    // The next one no longer fits (it wants 4): it says so, and can be done with what there is.
    assert!(g.plans[0].problem.as_ref().unwrap().contains("3 left"));
    assert!(carry_out(&mut s, &lib, t, on(0), plans[0], Changes::default()).unwrap_err().to_string().contains("already"));
    assert!(carry_out(&mut s, &lib, t, on(0), plans[1], store_in("")).unwrap_err().to_string().contains("box"));
    let two = Changes { counts: [(blocks[0], 2)].into(), ..store_in("OCT 1") };
    carry_out(&mut s, &lib, t, on(0), plans[1], two).unwrap();
    let g = s.track(t).unwrap();
    assert_eq!((g.plans.len(), g.node(blocks[0]).unwrap().location.as_str()), (0, "FRZ-1 (-80 °C), box OCT 1"));

    // Taking back what was done brings the plan back; a plan that was done can't be dropped, another can.
    assert!(s.void(t, plans[1], "SB", "no").unwrap_err().to_string().contains("carried out"));
    let stored = s.track(t).unwrap().events.iter().rfind(|e| matches!(e.action, Action::Stored { .. })).unwrap().id;
    s.void(t, stored, "SB", "wrong box").unwrap();
    let done = s.track(t).unwrap().events.iter().find(|e| e.plan == Some(plans[1])).unwrap().id;
    s.void(t, done, "SB", "not yet").unwrap();
    assert_eq!(s.track(t).unwrap().plans.len(), 1);
    s.void(t, plans[1], "SB", "dropped").unwrap();
    assert_eq!(s.track(t).unwrap().plans.len(), 0);
    drop(s);
    assert_eq!(Store::open(&tmp.path().join("labtrack.db")).unwrap().track(t).unwrap().nodes.len(), 2);
}

#[test]
fn a_planned_stain_and_drug_are_done_with_changes() {
    let (_tmp, mut s, lib) = open();
    let (t, plate) = culture(&mut s, &lib, "row A", "row A");
    let w = vec![Target::well(plate, "A1"), Target::well(plate, "A2")];
    let infect = apply(&mut s, &lib, t, planned(1), "virus_infection", virus("Zika virus"), w.clone()).unwrap();
    make::other(&mut s, t, planned(3), Action::Withdrawn { applied: infect, targets: w[..1].to_vec() }).unwrap();
    assert!(s.track(t).unwrap().spot(&w[0]).unwrap().exposures.is_empty());
    let end = s.track(t).unwrap().plans[1].event;
    let hsv = Changes { record: Some(virus("Herpes simplex virus 1")), ..Default::default() };
    carry_out(&mut s, &lib, t, on(2), infect, hsv).unwrap();
    // The end was planned for the plan; it ends what was really applied.
    carry_out(&mut s, &lib, t, on(1), end, Changes::default()).unwrap();
    let g = s.track(t).unwrap();
    let x = |i: usize| &g.spot(&w[i]).unwrap().exposures[0];
    assert_eq!((x(0).text.as_str(), x(0).until.is_some(), x(1).until.is_some()), ("HSV1 KOS MOI 0.1", true, false));
    let says = report::says(g, g.events.iter().find(|e| e.id == infect).unwrap());
    assert!(says.starts_with("Planned for ") && says.contains("Zika"), "{says}");
}

#[test]
fn one_run_has_cdna_of_several_studies() {
    let (_tmp, mut s, lib) = open();
    let (a, plate) = culture(&mut s, &lib, "row A", "none");
    let (b, dish) = organoids(&mut s, &lib, 6);
    let rna = |from: Target| Take {
        sample: "rna_lysate".into(),
        from: vec![from],
        count: Some(2),
        place: put("FRZ-1", "R"),
        ..Default::default()
    };
    let one = take(&mut s, &lib, a, on(5), rna(Target::well(plate, "A1"))).unwrap()[0];
    let two = take(&mut s, &lib, b, on(5), rna(dish)).unwrap()[0];
    let cdna = |from: Uuid, last| Take {
        sample: "cdna".into(),
        from: vec![Target::node(from)],
        copies: 1,
        last,
        place: put("FRZ-1", "C"),
        ..Default::default()
    };
    let c1 = take(&mut s, &lib, a, on(4), cdna(one, false)).unwrap()[0];
    let c2 = take(&mut s, &lib, b, on(4), cdna(two, true)).unwrap()[0];
    // As old, and as long infected, as when it was lysed: not when the cDNA was made.
    let g = s.track(b).unwrap();
    assert_eq!(report::row(g, g.node(c2).unwrap()).age, Some(75));
    assert_eq!(share::labels(&[(g, g.node(c2).unwrap())], &lib).unwrap().items[0].age_days, Some(75));
    // One lysate can be used again; the other was marked as used up.
    assert!(s.track(a).unwrap().node(one).unwrap().active() && !s.track(b).unwrap().node(two).unwrap().active());
    let later = take(&mut s, &lib, a, planned(1), cdna(one, false)).unwrap()[0];

    let new = |inputs: Vec<(Uuid, Uuid)>| Run { kind: "qpcr".into(), name: "Run".into(), fields: rec(json!({"targets": "ICP27"})), inputs };
    assert!(run(&mut s, &lib, on(1), new(vec![(a, one)])).unwrap_err().to_string().contains("can't go in"));
    assert!(run(&mut s, &lib, on(1), new(vec![(a, later)])).unwrap_err().to_string().contains("planned"));
    let r = run(&mut s, &lib, on(1), new(vec![(a, c1), (b, c2)])).unwrap();
    let node = &s.track(r).unwrap().nodes[0];
    assert_eq!((node.code.as_str(), node.inputs.len(), node.inputs[1].study.as_str()), ("QP-0001", 2, "T"));
    assert_eq!(s.runs_of(c2).iter().map(|t| t.id).collect::<Vec<_>>(), [r]);

    // Planned with cDNA that isn't made yet; done without it.
    let p = run(&mut s, &lib, planned(2), new(vec![(a, c1), (a, later)])).unwrap();
    assert!(s.track(p).unwrap().nodes[0].planned);
    let fields = rec(json!({"targets": "ICP27, GAPDH"}));
    assert!(run_done(&mut s, &lib, p, on(0), fields.clone(), &[(a, c1), (a, later)]).unwrap_err().to_string().contains("only planned"));
    run_done(&mut s, &lib, p, on(0), fields, &[(a, c1)]).unwrap();
    let node = &s.track(p).unwrap().nodes[0];
    assert_eq!((node.planned, node.inputs.len(), node.detail.as_str()), (false, 1, "Genes: ICP27, GAPDH"));

    // A run goes to another computer by itself: it still says what was in it.
    let (_other, mut o, _) = open();
    o.bring_in(s.bundle(Some(&[r]))).unwrap();
    assert_eq!(o.track(r).unwrap().nodes[0].inputs[0].code, "CD-0001");
}

#[test]
fn a_graph_keeps_its_template_until_it_is_moved() {
    let (tmp, mut s, mut lib) = open();
    let (t, plate) = culture(&mut s, &lib, "row A", "none");
    // As a graph of labtrack 0.3 is: version 1, without cDNA.
    make::retemplate(&mut s, &lib, t, on(9), 1).unwrap();
    let rna = Take { sample: "rna_lysate".into(), from: vec![Target::well(plate, "A1")], place: put("FRZ-1", "R"), ..Default::default() };
    let rna = take(&mut s, &lib, t, on(5), rna).unwrap()[0];
    let cdna = Take { sample: "cdna".into(), from: vec![Target::node(rna)], copies: 1, place: put("FRZ-1", "C"), ..Default::default() };
    assert!(take(&mut s, &lib, t, on(4), cdna.clone()).is_err());
    make::retemplate(&mut s, &lib, t, on(4), 2).unwrap();
    take(&mut s, &lib, t, on(3), cdna).unwrap();
    assert!(make::retemplate(&mut s, &lib, t, on(1), 7).unwrap_err().to_string().contains("no version 7"));
    drop(s);
    let mut s = Store::open(&tmp.path().join("labtrack.db")).unwrap();
    s.settle(&mut lib).unwrap();
    assert_eq!((lib.problems.len(), s.track(t).unwrap().template), (0, 2));
}

#[test]
fn everything_can_be_searched() {
    use labtrack_core::query::*;
    let (_tmp, mut s, mut lib) = open();
    demo::fill(&mut s, &mut lib, _tmp.path()).unwrap();
    let n = |f: Filter| in_words(&count(&find(&s, &f).unwrap()));
    let of = |kinds: &[&str]| Filter { kinds: kinds.iter().map(|k| k.to_string()).collect(), ..Default::default() };
    let having = |condition: &str, parts: &[(&str, Op, &str)]| Having {
        condition: condition.into(),
        text: String::new(),
        parts: parts.iter().map(|(k, op, v)| Part { key: k.to_string(), op: *op, value: v.to_string() }).collect(),
    };
    assert_eq!(n(of(&["rna_lysate"])), "10 × RNA lysate");
    // By a condition's fields, together: the strain and the dose of the same infection.
    let kos = having("virus_infection", &[("strain", Op::Is, "kos"), ("moi", Op::Is, "0.10")]);
    assert_eq!(n(Filter { conditions: vec![kos.clone()], ..of(&["slide"]) }), "3 × Slide");
    assert_eq!(
        n(Filter { conditions: vec![having("virus_infection", &[("moi", Op::AtLeast, "0.2")])], ..of(&["sample"]) }),
        "1 × Fixed organoids"
    );
    // Two conditions, and one inside a list (a drug's agents, a panel's stains).
    let drug = having("treatment", &[("name", Op::Contains, "acyclo")]);
    let line = having("cell_line", &[("", Op::Is, "KOLF2.1J")]);
    assert_eq!(n(Filter { conditions: vec![drug.clone(), line], ..of(&["rna_lysate"]) }), "3 × RNA lysate");
    assert_eq!(n(Filter { conditions: vec![having("panel", &[("target", Op::Is, "SOX2")])], ..Default::default() }), "2 × Slide");
    // A plate: the wells it is true of.
    let wells = Filter { conditions: vec![drug], status: Status::InUse, ..of(&["plate_24"]) };
    assert_eq!(n(wells), "1 × 24-well plate (2 wells)");
    // Codes and days.
    let ids = |c: &str| Filter { codes: c.into(), ..Default::default() };
    assert_eq!(n(ids("RL-2 to RL-4, cv-1; SL-0001")), "3 × RNA lysate, 1 × Coverslip, 1 × Slide");
    assert_eq!(n(ids("CD")), "10 × cDNA");
    assert!(find(&s, &ids("RL-1 to SL-4")).is_err());
    let made = Filter { from: Some(days_ago(2)), to: Some(days_ago(2)), ..of(&["sample"]) };
    assert_eq!(n(made), "10 × cDNA");
    let exposed = |day: i64| Filter {
        day: Day::Exposed,
        from: Some(days_ago(day)),
        to: Some(days_ago(day)),
        conditions: vec![having("treatment", &[])],
        ..of(&["dish_6cm"])
    };
    assert_eq!((n(exposed(12)), n(exposed(8)), n(exposed(13))), ("2 × 6 cm dish".into(), "1 × 6 cm dish".into(), String::new()));
    // A step's own fields; places; studies; words; what is planned.
    let ng = Part { key: "rna".into(), op: Op::AtLeast, value: "500".into() };
    assert_eq!(n(Filter { fields: vec![ng], ..of(&["cdna"]) }), "10 × cDNA");
    assert_eq!(n(Filter { unit: "ln2-1".into(), box_name: "npc 3".into(), ..Default::default() }), "4 × Frozen vial");
    assert_eq!(n(Filter { studies: Studies::Completed, ..of(&["sample"]) }), "1 × Fixed organoids");
    assert_eq!(n(Filter { words: "zikv pilot".into(), ..of(&["sample"]) }), "1 × Fixed organoids");
    assert_eq!(n(Filter { words: "100%".into(), ..Default::default() }), "");
    let plans = Filter { status: Status::Planned, ..Default::default() };
    let mut p: Vec<_> = count(&find(&s, &plans).unwrap()).into_iter().map(|c| c.kind_name).collect();
    p.sort();
    assert_eq!(p, ["Fixed organoids", "OCT block", "qPCR run"]);
    // Kept under a name.
    save(&s, "KOS slides", Some(Filter { conditions: vec![kos], ..of(&["slide"]) })).unwrap();
    assert_eq!(find(&s, &saved(&s)[0].filter).unwrap().len(), 3);
    save(&s, "kos slides", None).unwrap();
    assert!(saved(&s).is_empty());
}

#[test]
fn tables_follow_the_entries_and_the_template_versions() {
    let (tmp, mut s, _) = open();
    let mut lib = Library::built_in();
    lib.storage = demo::units();
    demo::fill(&mut s, &mut lib, tmp.path()).unwrap();
    let path = tmp.path().join("labtrack.db");
    drop(s);
    let dump = |sql: &str| -> Vec<String> {
        let db = rusqlite::Connection::open(&path).unwrap();
        let mut q = db.prepare(sql).unwrap();
        let n = q.column_count();
        let rows = q.query_map([], |r| Ok((0..n).map(|i| format!("{:?}", r.get_ref(i).unwrap())).collect::<Vec<_>>().join("|"))).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    let all = || {
        ["graphs", "nodes", "spots", "exposures", "sources", "inputs", "about", "step_cdna", "step_rna_lysate"]
            .map(|t| {
                let mut rows = dump(&format!("SELECT * FROM {t}"));
                rows.sort();
                rows
            })
            .concat()
    };
    let first = all();
    assert_eq!(dump("SELECT reaction, rna, rna_unit FROM step_cdna_v1 LIMIT 1").len(), 1);
    // Tables of another labtrack are made anew, and come out the same.
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("UPDATE meta SET value = '0' WHERE key = 'tables'; DELETE FROM nodes; DROP TABLE inputs").unwrap();
    drop(db);
    drop(Store::open(&path).unwrap());
    assert_eq!(all(), first);
}

/// One sample's entry in the metadata file, as JSON: the same thing a QR code holds.
fn shared(t: &Track, n: &Node, lib: &Library) -> Value {
    let text = share::document(&[(t, n)], lib).unwrap();
    let body: String = text.lines().filter(|l| !l.starts_with('#')).collect();
    serde_json::from_str::<Value>(&body).unwrap()["items"][0].clone()
}

/// What a sample is made from and what is later measured from it are two phases of the same step,
/// kept apart: recording a reading leaves the making alone, and a step that measures nothing says so.
#[test]
fn a_step_keeps_what_was_measured_apart_from_how_it_was_made() {
    let (_tmp, mut s, lib) = open();
    let (t, plate) = culture(&mut s, &lib, "A1-A3", "");
    let source = Target::well(plate, "A1");
    let lysate = Take {
        sample: "rna_lysate".into(),
        from: vec![source.clone()],
        fields: rec(json!({"buffer": "TRIzol", "volume": "500", "volume_unit": "µL"})),
        place: put("FRZ-1", "B1"),
        ..Default::default()
    };
    let rl = take(&mut s, &lib, t, on(5), lysate).unwrap()[0];

    // nothing is measured yet, and the making is already there
    let before = s.track(t).unwrap().node(rl).unwrap().clone();
    assert!(before.data.is_empty(), "a lysate starts with no reading: {:?}", before.data);
    assert!(!before.fields.is_empty(), "how it was made is recorded when it is made");

    let read = rec(json!({"concentration": "420", "concentration_unit": "ng/µL", "a260_280": "2.01", "read_on": "NanoDrop One"}));
    make::record(&mut s, &lib, t, on(2), rl, read.clone()).unwrap();
    let after = s.track(t).unwrap().node(rl).unwrap().clone();
    assert_eq!(after.data, read, "the reading is kept as its data");
    assert_eq!(after.fields, before.fields, "recording a reading does not touch how it was made");

    // read again: the later reading stands, and both entries are in the log
    let again = rec(json!({"concentration": "395", "concentration_unit": "ng/µL", "a260_280": "1.98"}));
    make::record(&mut s, &lib, t, on(1), rl, again.clone()).unwrap();
    assert_eq!(s.track(t).unwrap().node(rl).unwrap().data, again, "the last reading is the one that stands");
    let said = s.track(t).unwrap().events.iter().filter(|e| matches!(e.action, Action::Recorded { .. })).count();
    assert_eq!(said, 2, "both readings stay in the log");

    // a step that measures nothing refuses, rather than keeping a record nothing reads
    let pl =
        Take { sample: "protein_lysate".into(), from: vec![Target::well(plate, "A2")], place: put("FRZ-1", "B2"), ..Default::default() };
    let pl = take(&mut s, &lib, t, on(5), pl).unwrap()[0];
    let e = make::record(&mut s, &lib, t, on(1), pl, read).unwrap_err().to_string();
    assert!(e.contains("no data of its own"), "{e}");
}

/// Entries are replayed for the life of a graph, so a field added to one later has to be optional.
/// `detail` was added to a reading after the first were written, and those still have to read.
#[test]
fn a_reading_written_before_detail_existed_still_reads() {
    let id = Uuid::now_v7();
    let without = format!(r#"{{"action":"recorded","node":"{id}","fields":{{"concentration":"420"}}}}"#);
    let action: Action = serde_json::from_str(&without).expect("an older reading still reads");
    let Action::Recorded { node, fields, detail } = action else { panic!("not a reading") };
    assert_eq!((node, detail.as_str()), (id, ""), "it reads, with nothing written out");
    assert_eq!(fields.get("concentration").and_then(Value::as_str), Some("420"), "the values are still there");
}
