//! The app, used as a person does: real clicks and typing in a window that isn't shown.

use crate::shell::{Screen, Shell, Studies};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, App, AppContext as _, Entity, TestAppContext, Window, base::Root, px, size};
use labtrack_core::{event::Class, library::Library, store::Store};
use std::time::Duration;

struct Bench<'a> {
    cx: &'a mut TestAppContext,
    window: AnyWindowHandle,
    shell: Entity<Shell>,
    _folder: tempfile::TempDir,
}

impl<'a> Bench<'a> {
    fn open(cx: &'a mut TestAppContext, demo: bool) -> Self {
        Self::sized(cx, demo, size(px(1440.), px(900.)))
    }
    /// A window tall enough that a whole analysis, charts and all, is in view at once.
    fn tall(cx: &'a mut TestAppContext, demo: bool) -> Self {
        Self::sized(cx, demo, size(px(1440.), px(2600.)))
    }
    fn sized(cx: &'a mut TestAppContext, demo: bool, window_size: gpui_kit::Size<gpui_kit::Pixels>) -> Self {
        // The real way round: prepare the library folder, then read what its modules hold.
        let folder = tempfile::tempdir().unwrap();
        let library = folder.path().join("library");
        Library::prepare(&library).unwrap();
        let mut lib = Library::load(&library);
        for unit in labtrack_core::demo::units() {
            lib.save_unit(&library, unit).unwrap();
        }
        let mut store = Store::open(&folder.path().join("t.db")).unwrap();
        store.set("initials", "SB").unwrap();
        if demo {
            labtrack_core::demo::fill(&mut store, &mut lib, &library).unwrap();
            lib = Library::load(&library);
            for unit in labtrack_core::demo::units() {
                lib.save_unit(&library, unit).unwrap();
            }
        }
        store.settle(&mut lib).unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.set_reduce_motion(true);
        });
        let mut shell = None;
        let path = folder.path().to_path_buf();
        let window = cx.open_window(window_size, |window, cx| {
            let view = cx.new(|cx| Shell::new(store, lib, path, window, cx));
            shell = Some(view.clone());
            Root::new(view, window, cx)
        });
        Bench { cx, window: window.into(), shell: shell.unwrap(), _folder: folder }
    }
    fn run<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        let r = self.cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            f(window, cx)
        });
        self.cx.run_until_parked();
        r.unwrap()
    }
    fn click(&mut self, id: impl Into<gpui_kit::ElementId>) {
        self.run(|w, cx| w.click(id, cx));
    }
    fn wait(&mut self, there: bool) {
        for _ in 0..100 {
            if self.run(|w, _| w.try_find("dialog").is_some()) == there {
                return;
            }
            self.cx.executor().advance_clock(Duration::from_millis(20));
        }
        panic!("the dialog {}", if there { "did not open" } else { "did not close" });
    }
    /// Open a dialog with a button of the window.
    fn ask(&mut self, id: &'static str) {
        self.click(id);
        self.wait(true);
    }
    fn press(&mut self, id: impl Into<gpui_kit::ElementId>) {
        self.run(|w, cx| w.within("dialog").click(id, cx));
    }
    fn fill(&mut self, id: impl Into<gpui_kit::ElementId> + Clone, text: &str) {
        self.run(|w, cx| {
            w.within("dialog").click(id, cx);
            w.press(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" }, cx);
            w.input(text, cx);
        });
    }
    /// Choose the nth line of a menu.
    fn pick(&mut self, id: &'static str, n: usize) {
        self.press(id);
        for _ in 0..=n {
            self.run(|w, cx| w.press("down", cx));
        }
        self.run(|w, cx| w.press("enter", cx));
    }
    fn ok(&mut self) {
        self.press("ok");
        self.wait(false);
    }
    /// Type into a box that is on the screen itself, not in a dialog.
    fn type_in(&mut self, id: impl Into<gpui_kit::ElementId> + Clone, text: &str) {
        self.run(|w, cx| {
            w.click(id, cx);
            w.press(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" }, cx);
            w.input(text, cx);
        });
    }
    fn read<R>(&mut self, f: impl FnOnce(&Shell) -> R) -> R {
        self.cx.read(|cx| f(self.shell.read(cx)))
    }
}

#[gpui_kit::test]
fn from_a_source_plate_to_a_fixed_tube(cx: &mut TestAppContext) {
    let mut b = Bench::open(cx, false);
    b.ask("new-track");
    b.fill("track-name", "First");
    b.fill("day", "60");
    b.fill(("count", 0usize), "12");
    // Two forms have a field "value" (organoid type, cell line): the first one missing is named.
    b.press("ok");
    b.run(|w, _| assert!(w.within("dialog").try_find("error").is_some(), "the organoid type is missing"));
    assert!(b.read(|s| s.store.tracks().is_empty()));
    b.press("cancel");
    b.wait(false);

    let mut b = Bench::open(b.cx, true);
    let organoids = b.read(|s| s.store.tracks().iter().find(|t| t.counted).map(|t| (t.id, t.nodes[0].id)).unwrap());
    let shell = b.shell.clone();
    b.run(|_, cx| shell.update(cx, |s, cx| s.select(organoids.0, Some(organoids.1), cx)));
    b.ask("do-passage");
    b.fill(("count", 0usize), "9");
    b.press("ok");
    b.run(|w, _| assert!(w.within("dialog").try_find("error").is_some(), "6 are left; 9 can't be moved"));
    b.fill(("count", 0usize), "4");
    b.ok();
    let (left, dish) = b.read(|s| {
        let t = s.store.track(organoids.0).unwrap();
        (t.nodes[0].count(), t.nodes.iter().rfind(|n| n.class == Class::Vessel).unwrap().id)
    });
    assert_eq!(left, Some(2));
    b.run(|_, cx| shell.update(cx, |s, cx| s.select(organoids.0, Some(dish), cx)));
    b.ask("do-take");
    b.fill("taken", "4");
    b.ok();
    b.read(|s| {
        let t = s.store.track(organoids.0).unwrap();
        let tube = t.nodes.last().unwrap();
        assert_eq!((tube.kind.as_str(), tube.count(), t.node(dish).unwrap().active()), ("fixed_organoids", Some(4), false));
        assert_eq!(tube.detail, "Fixative: 4% PFA");
    });
}

#[gpui_kit::test]
fn wells_are_chosen_infected_and_lysed(cx: &mut TestAppContext) {
    let mut b = Bench::open(cx, true);
    b.click("nav-plates");
    assert_eq!(b.read(|s| (s.screen, s.selected().unwrap().1.code.clone())), (Screen::Plates, "P-0001".into()));
    b.click("well-C1");
    b.click("well-C5");
    b.click("well-A1"); // used up: chosen, but nothing can be done to it
    assert_eq!(b.read(|s| s.targets().len()), 2);
    b.ask("do-apply");
    b.press("condition-virus_infection");
    b.fill("field-virus", "Zika virus");
    b.fill("field-moi", "0.5");
    b.ok();
    b.ask("do-take");
    b.press("sample-rna_lysate");
    b.press("ok");
    b.run(|w, _| assert!(w.within("dialog").try_find("error").is_some(), "a frozen sample needs its unit and box"));
    b.pick("storage-unit", 0); // FRG-1, by name
    b.fill("box", "RNA 2");
    b.ok();
    b.read(|s| {
        let (t, plate) = s.selected().unwrap();
        assert!(!plate.spot(Some("C1")).unwrap().active() && plate.spot(Some("C3")).unwrap().active());
        let lysates: Vec<_> = t.nodes.iter().rev().take(2).collect();
        for l in lysates {
            assert_eq!(l.kind, "rna_lysate");
            assert_eq!(l.location, "FRG-1 (4 °C), box RNA 2");
            assert!(l.exposures().iter().any(|x| x.text == "ZIKV MOI 0.5"), "{:?}", l.exposures());
        }
    });
}

#[gpui_kit::test]
fn slides_are_stained_on_one_sheet(cx: &mut TestAppContext) {
    let mut b = Bench::open(cx, true);
    b.click("nav-staining");
    let waiting = b.read(|s| {
        s.store
            .tracks()
            .iter()
            .flat_map(|t| t.nodes.iter().map(move |n| (t, n)))
            .filter(|(t, n)| n.kind == "slide" && t.ahead().node(n.id).unwrap().stains().is_empty()) // (two have a plan)
            .map(|(_, n)| n.id)
            .collect::<Vec<_>>()
    });
    assert_eq!(waiting.len(), 2);
    let (shell, tick) = (b.shell.clone(), waiting.clone());
    b.run(|_, cx| {
        shell.update(cx, |s, cx| {
            s.ticked = tick.into_iter().collect();
            cx.notify();
        })
    });
    b.ask("stain-ticked");
    b.fill("stain-0-0-target", "ICP8");
    b.fill("stain-0-0-color", "Green");
    b.press("region-2"); // these slides have no third section
    b.fill("stain-0-1-target", "SOX2");
    b.fill("stain-0-1-color", "Red");
    b.ok();
    b.read(|s| {
        let all: Vec<_> = s.store.tracks().iter().flat_map(|t| &t.nodes).filter(|n| waiting.contains(&n.id)).collect();
        for n in all {
            let stains = n.stains();
            let regions = labtrack_core::report::stain_regions(stains[0]);
            assert_eq!(regions.iter().map(|r| (r.0.as_str(), r.1.len())).collect::<Vec<_>>(), [("Left", 1), ("Middle", 1)]);
        }
    });
}

#[gpui_kit::test]
fn every_screen_draws_with_and_without_data(cx: &mut TestAppContext) {
    let mut b = Bench::open(cx, false);
    for demo in [false, true] {
        for screen in ["nav-tracking", "nav-plates", "nav-samples", "nav-staining", "nav-search", "nav-settings"] {
            b.click(screen);
            b.run(|_, _| ());
        }
        if !demo {
            b = Bench::open(b.cx, true);
        }
    }
}

#[gpui_kit::test]
fn a_study_is_completed_found_and_reopened(cx: &mut TestAppContext) {
    let mut b = Bench::open(cx, true);
    let organoids = b.read(|s| s.active().find(|t| t.counted).map(|t| (t.id, t.nodes[0].id)).unwrap());
    let shell = b.shell.clone();
    b.run(|_, cx| shell.update(cx, |s, cx| s.select(organoids.0, Some(organoids.1), cx)));
    b.ask("complete");
    b.press("ok");
    b.run(|w, _| assert!(w.within("dialog").try_find("error").is_some(), "steps are planned"));
    b.press("cancel");
    b.wait(false);
    b.run(|_, cx| {
        shell.update(cx, |s, _| {
            let plans: Vec<_> = s.store.track(organoids.0).unwrap().plans.iter().rev().map(|p| p.event).collect();
            for p in plans {
                s.store.void(organoids.0, p, "SB", "no time").unwrap();
            }
        })
    });
    b.ask("complete");
    b.press("ok");
    b.run(|w, _| assert!(w.within("dialog").try_find("error").is_some(), "dishes are still in culture"));
    b.press("discard-growing");
    b.ok();
    assert_eq!(
        b.read(|s| (s.studies, s.active().count(), s.store.track(organoids.0).unwrap().completed.is_some())),
        (Studies::Completed, 5, true)
    );
    b.click("studies-active");
    assert!(b.read(|s| s.selected().unwrap().0.completed.is_none()));
    b.click("studies-completed");
    b.run(|_, cx| shell.update(cx, |s, cx| s.select(organoids.0, Some(organoids.1), cx)));
    b.ask("reopen");
    b.ok();
    assert_eq!(b.read(|s| (s.studies, s.active().count())), (Studies::Active, 6));
}

#[gpui_kit::test]
fn a_storage_unit_is_added_where_it_is_needed(cx: &mut TestAppContext) {
    let mut b = Bench::open(cx, true);
    let vial = b.read(|s| {
        s.store
            .tracks()
            .iter()
            .flat_map(|t| t.nodes.iter().map(move |n| (t.id, n)))
            .find(|(_, n)| n.kind == "frozen_vial")
            .map(|(t, n)| (t, n.id))
            .unwrap()
    });
    let shell = b.shell.clone();
    b.run(|_, cx| shell.update(cx, |s, cx| s.select(vial.0, Some(vial.1), cx)));
    b.ask("do-store");
    b.pick("storage-unit", 3); // after the three there are: add one
    b.fill("unit-id", "FRZ-7");
    b.fill("unit-temperature", "\u{2212}80 °C"); // as copied from a document
    b.fill("box", "Vials 1");
    b.fill("time", "0:00");
    b.ok();
    b.read(|s| {
        assert_eq!(s.lib.unit("FRZ-7").unwrap().temperature, -80.);
        let node = s.store.track(vial.0).unwrap().node(vial.1).unwrap();
        assert_eq!(node.location, "FRZ-7 (-80 °C), box Vials 1");
    });
}

#[gpui_kit::test]
fn labels_are_shown_as_codes(cx: &mut TestAppContext) {
    let mut b = Bench::open(cx, true);
    b.click("nav-samples");
    b.click("kind-rna_lysate");
    b.click("tick-all");
    assert_eq!(b.read(|s| s.ticked.len()), 10);
    b.ask("labels");
    b.run(|w, _| {
        let code = w.within("dialog").find("qr").bounds();
        assert!(code.size.width > px(300.) && code.bottom() < w.viewport_size().height);
    });
    b.press("ok");
    b.wait(false);
    // A label of its own, from the panel.
    b.click(("row", 0usize));
    b.ask("do-label");
}

fn select(b: &mut Bench, find: impl Fn(&labtrack_core::state::Node) -> bool) {
    let at = b.read(|s| {
        s.store.tracks().iter().find_map(|t| t.ahead().nodes.iter().find(|n| find(n)).map(|n| (t.id, n.id))).expect("nothing like that")
    });
    let shell = b.shell.clone();
    b.run(|_, cx| shell.update(cx, |s, cx| s.select(at.0, Some(at.1), cx)));
}

#[gpui_kit::test]
fn a_step_is_planned_then_recorded_as_done(cx: &mut TestAppContext) {
    let mut b = Bench::open(cx, true);
    select(&mut b, |n| n.label == "HSV-1");
    let count = |b: &mut Bench| b.read(|s| s.selected().unwrap().1.count());
    assert_eq!(count(&mut b), Some(2));
    let tomorrow = (chrono::Local::now() + chrono::Duration::minutes(5)).format("%H:%M").to_string();
    b.ask("do-take");
    b.press("sample-fixed_organoids");
    b.fill("taken", "2");
    b.press("is-planned");
    b.fill("time", &tomorrow); // (later than now: fine for a plan)
    b.ok();
    assert_eq!(count(&mut b), Some(2), "a plan takes nothing");
    let plan = b.read(|s| {
        let (t, n) = s.selected().unwrap();
        t.plans_about(n.id)[0].event
    });
    // On what it will make, more can be planned, and nothing else.
    select(&mut b, |n| n.planned && n.kind == "fixed_organoids" && n.code == "FX-0006");
    b.ask("do-take");
    b.fill("taken", "1");
    b.ok();
    select(&mut b, |n| n.label == "HSV-1");
    b.ask(Box::leak(format!("carry-out-{plan}").into_boxed_str()));
    b.fill(("carried", 0usize), "1"); // one was lost
    b.ok();
    assert_eq!(count(&mut b), Some(1));
    b.read(|s| {
        let t = s.selected().unwrap().0;
        let tube = t.nodes.iter().find(|n| n.code == "FX-0006").unwrap();
        assert_eq!((tube.count(), tube.planned, t.plans_about(tube.id).len()), (Some(1), false, 1));
    });
}

#[gpui_kit::test]
fn a_planned_staining_is_recorded_with_changes(cx: &mut TestAppContext) {
    let mut b = Bench::open(cx, true);
    b.click("nav-staining");
    b.click("stains-planned");
    let (plan, slides) = b.read(|s| {
        let t = s.active().find(|t| t.counted).unwrap();
        let p = t.plans.iter().find(|p| matches!(p.step, labtrack_core::event::Action::Applied { .. })).unwrap();
        (p.event, t.plans_about(p.step_targets()[0]).len())
    });
    assert_eq!(slides, 1);
    b.ask(Box::leak(format!("carry-out-{plan}").into_boxed_str()));
    b.fill("stain-0-1-target", "TMEM119");
    b.ok();
    b.read(|s| {
        let t = s.active().find(|t| t.counted).unwrap();
        let stained: Vec<_> = t.nodes.iter().filter(|n| n.stains().iter().any(|x| x.detail.contains("TMEM119"))).collect();
        assert_eq!(stained.len(), 2);
        assert!(stained[0].stains()[0].detail.contains("GFAP") && !stained[0].stains()[0].detail.contains("IBA1"));
    });
    b.click("to-stain");
}

#[gpui_kit::test]
fn a_run_is_made_from_ticked_cdna_and_a_planned_one_done(cx: &mut TestAppContext) {
    let mut b = Bench::open(cx, true);
    b.click("nav-samples");
    b.click("kind-cdna");
    b.click("tick-all");
    b.ask("run-ticked");
    b.fill("track-name", "Third run");
    b.fill("field-targets", "ICP0");
    b.press("input-CD-0001");
    b.ok();
    assert_eq!(
        b.read(|s| (s.screen, s.selected().map(|(t, n)| (t.name.clone(), n.inputs.len())).unwrap())),
        (Screen::Tracking, ("Third run".into(), 9))
    );
    select(&mut b, |n| n.kind == "qpcr_run" && n.planned);
    b.ask("do-run");
    b.press("input-CD-0002");
    b.ok();
    assert_eq!(b.read(|s| s.selected().map(|(_, n)| (n.planned, n.inputs.len())).unwrap()), (false, 9));
    // Through the New dialog, with another type of graph.
    b.ask("new-track");
    b.pick("track-kind", 2);
    b.press("ok");
    b.run(|w, _| assert!(w.within("dialog").try_find("error").is_some(), "it has no name"));
}

#[gpui_kit::test]
fn things_are_found_on_three_levels(cx: &mut TestAppContext) {
    use labtrack_core::query::{Filter, Having, Op, Part, save};
    let mut b = Bench::open(cx, true);
    // The list, by graph type.
    let shell = b.shell.clone();
    b.run(|_, cx| shell.update(cx, |s, cx| s.show_graph_kind(Some("qpcr".into()), cx)));
    assert_eq!(b.read(|s| s.selected().unwrap().0.kind.clone()), "qpcr");
    b.run(|_, cx| shell.update(cx, |s, cx| s.show_graph_kind(None, cx)));
    // The graph.
    select(&mut b, |n| n.label == "Dose plate");
    b.click("filter");
    b.run(|w, cx| {
        w.click("filter-codes", cx);
        w.input("RL-1 to RL-3", cx);
    });
    b.run(|_, _| ());
    let track = b.read(|s| s.track.unwrap());
    b.run(|_, cx| {
        let s = shell.read(cx);
        let f = s.filter.read(track, cx).unwrap();
        assert_eq!(labtrack_core::query::find(&s.store, &f).unwrap().len(), 3);
    });
    b.click("filter"); // closed: all of it again
    b.run(|_, cx| assert!(shell.read(cx).filter.read(track, cx).unwrap().is_empty()));
    // Everything: a saved search comes back as it was, into the inputs.
    let part = |key: &str, op, value: &str| Part { key: key.into(), op, value: value.into() };
    let f = Filter {
        kinds: vec!["cdna".into()],
        conditions: vec![Having {
            condition: "virus_infection".into(),
            parts: vec![part("strain", Op::Is, "17syn+"), part("moi", Op::AtMost, "0.1")],
            ..Default::default()
        }],
        fields: vec![part("rna", Op::AtLeast, "100")],
        ..Default::default()
    };
    b.run(|_, cx| shell.update(cx, |s, _| save(&s.store, "17 cDNA", Some(f.clone())).unwrap()));
    b.click("nav-search");
    b.click(("saved", 0usize));
    b.run(|_, cx| assert_eq!(shell.read(cx).search_filter(cx), f));
    b.click("tick-all");
    assert_eq!(b.read(|s| s.ticked.len()), 6);
    b.click(("row", 0usize));
    b.click("show-in-graph");
    assert_eq!(b.read(|s| (s.screen, s.selected().unwrap().1.kind.clone())), (Screen::Tracking, "cdna".into()));
}

#[gpui_kit::test]
fn a_graph_is_shared_kept_up_to_date_and_a_clash_decided(cx: &mut TestAppContext) {
    use labdomain::{data, github::Repo, stand_in::StandIn};
    use labtrack_core::event::Target;
    use labtrack_core::make::{self, Entry, Put, Take};
    use labtrack_core::sync;
    let hub = StandIn::new();
    hub.create("lab/data", true, "github_pat_x");
    // Tall, because this works the settings screen and the lab's server sits above GitHub there.
    let mut b = Bench::tall(cx, true);
    let shell = b.shell.clone();
    b.run(|_, cx| {
        shell.update(cx, |s, _| {
            s.github.api = Some(hub.address.clone());
            s.github.tokens.only_here = true;
        })
    });
    b.click("nav-settings");
    b.ask("add-repo");
    b.fill("repo-name", "https://github.com/lab/data");
    b.fill("repo-token", "github_pat_wrong");
    b.press("ok");
    b.run(|w, _| assert!(w.within("dialog").try_find("error").is_some(), "GitHub doesn't know this token"));
    b.fill("repo-token", "github_pat_x");
    b.press("ok");
    b.wait(false);
    b.run(|_, _| ());
    assert_eq!(b.read(|s| (s.store.tag(), sync::repos(&s.store).len())), ("A".into(), 1));
    assert!(hub.files("lab/data").keys().any(|p| p.starts_with("computers/")), "its letter is taken");
    // Nothing goes there by being connected.
    assert!(!hub.files("lab/data").keys().any(|p| p.starts_with("graphs/")));

    b.click("nav-tracking");
    select(&mut b, |n| n.label == "Dose plate");
    b.click("share-with");
    b.run(|w, cx| w.press("down", cx));
    b.run(|w, cx| w.press("down", cx));
    b.run(|w, cx| w.press("enter", cx));
    let (track, plate) = b.read(|s| (s.track.unwrap(), s.node.unwrap()));
    assert!(b.read(|s| sync::shares(&s.store).contains_key(&track)));
    b.click("push-now");
    b.run(|_, _| ());
    assert_eq!(hub.files("lab/data").keys().filter(|p| p.starts_with("graphs/")).count(), 1, "only this graph");
    assert_eq!(b.read(|s| sync::waiting(&s.store, "lab/data", track)), 0);

    // Automatic: an entry goes by itself after a moment.
    b.click("automatic");
    let lyse = |store: &mut Store, lib: &Library, well: &str, by: &str| {
        let place = Some(Put { unit: "FRZ-1".into(), box_name: "R".into(), position: String::new() });
        let form = Take { sample: "rna_lysate".into(), from: vec![Target::well(plate, well)], place, ..Default::default() };
        let entry = Entry { at: chrono::Local::now().fixed_offset(), by: by.into(), ..Default::default() };
        make::take(store, lib, track, entry, form).unwrap();
    };
    b.run(|_, cx| {
        shell.update(cx, |s, _| {
            let lib = s.lib.clone();
            lyse(&mut s.store, &lib, "C1", "SB")
        })
    });
    assert_eq!(b.read(|s| sync::waiting(&s.store, "lab/data", track)), 2);
    let tick = |b: &mut Bench| {
        for _ in 0..3 {
            b.cx.executor().advance_clock(Duration::from_secs(5));
            b.run(|_, _| ());
        }
    };
    tick(&mut b);
    assert_eq!(b.read(|s| sync::waiting(&s.store, "lab/data", track)), 0);

    // Another computer takes a well; this one took the same, without a connection.
    let folder = tempfile::tempdir().unwrap();
    let mut other = Store::open(&folder.path().join("t.db")).unwrap();
    let repo = Repo::new("lab/data", Some("github_pat_x")).unwrap().at(&hub.address);
    let mut lib = Library::built_in();
    lib.storage = labtrack_core::demo::units();
    let there = data::fetch(&repo).unwrap();
    sync::take_in(&mut other, "lab/data", &there).unwrap();
    lyse(&mut other, &lib, "C3", "LD");
    let push = sync::outgoing(&mut other, &lib, &there, &[track], "PC 2").unwrap();
    assert_eq!(other.tag(), "B");
    hub.offline(true);
    b.run(|_, cx| {
        shell.update(cx, |s, _| {
            let lib = s.lib.clone();
            lyse(&mut s.store, &lib, "C3", "SB")
        })
    });
    tick(&mut b);
    hub.offline(false);
    data::push(&repo, &there, &push, "x").unwrap();
    b.click("push-now");
    b.run(|_, _| ());
    assert_eq!(b.read(|s| s.github.clashes.len()), 1);
    b.ask("clash");
    b.press("keep-mine");
    b.wait(false);
    b.run(|_, _| ());
    assert_eq!(b.read(|s| (s.github.clashes.len(), sync::waiting(&s.store, "lab/data", track))), (0, 0));
    sync::take_in(&mut other, "lab/data", &data::fetch(&repo).unwrap()).unwrap();
    let took =
        |s: &Store| s.track(track).unwrap().nodes.iter().filter(|n| n.kind == "rna_lysate").map(|n| n.code.clone()).collect::<Vec<_>>();
    let ours = b.read(|s| took(&s.store));
    assert!(took(&other) == ours && ours.contains(&"RL-A0011".to_string()) && !ours.iter().any(|c| c.contains("-B")), "{ours:?}");
}

/// The whole way through an analysis: load the readings, mark the cells, work it out, look at the chart.
#[gpui_kit::test]
fn qpcr_readings_are_loaded_marked_and_worked_out(cx: &mut TestAppContext) {
    use labtrack_core::plugin::Mark;
    let mut b = Bench::open(cx, true);
    b.click("nav-analysis");
    // The runs of every study are here, a qPCR plate and a BCA plate among them.
    let runs = b.read(|s| s.store.tracks().iter().flat_map(|t| t.nodes.iter()).filter(|n| n.kind == "qpcr_run").count());
    assert!(runs >= 1, "a qPCR run in the demo");
    let code = b.read(|s| {
        s.store.tracks().iter().flat_map(|t| t.nodes.iter()).find(|n| n.kind == "qpcr_run" && !n.planned).map(|n| n.code.clone()).unwrap()
    });
    b.click(gpui_kit::SharedString::from(format!("run-{code}")));
    assert!(b.read(|s| s.work.run.is_some() && s.work.plugin.as_deref() == Some("qpcr")));

    // The file as the instrument wrote it, header block and all.
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/qpcr-quantstudio.csv");
    b.type_in("analysis-path", file);
    b.click("analysis-open");
    let (rows, columns) = b.read(|s| {
        let sheet = s.work.sheet().unwrap();
        (sheet.rows.len(), sheet.rows.iter().map(|r| r.len()).max().unwrap_or(0))
    });
    assert_eq!((rows, columns), (64, 6), "every line of the file, the header block too");
    assert_eq!(b.read(|s| s.work.sheet().unwrap().rows[6][0].clone()), "[Results]");

    // Three wells of one cDNA and gene, marked at once: they are its technical replicates 1, 2 and 3.
    b.click("role-ct");
    b.type_in("field-gene", "GAPDH");
    b.type_in("field-sample", "CD-0001");
    for r in 8..11 {
        b.click(gpui_kit::SharedString::from(format!("cell-{}", labtrack_core::sheet::Sheet::cell_name(r, 4))));
    }
    assert_eq!(b.read(|s| s.work.picked.len()), 3);
    b.click("analysis-mark");
    let marked = b.read(|s| s.work.marks.clone());
    assert_eq!(marked.len(), 3);
    assert_eq!(marked.iter().map(|m| m.values["replicate"].clone()).collect::<Vec<_>>(), ["1", "2", "3"], "numbered down the cells");
    assert!(marked.iter().all(|m| m.values["sample"] == "CD-0001" && m.values["gene"] == "GAPDH"));
    assert!(b.read(|s| s.work.picked.is_empty()), "the cells are let go once marked");

    // The rest of the plate the same way. Nine cDNAs of two genes, then a no-template control each.
    let cdnas = ["CD-0001", "CD-0002", "CD-0003", "CD-0004", "CD-0005", "CD-0006", "CD-0007", "CD-0008", "CD-0009"];
    let mut marks: Vec<Mark> = vec![];
    let mut row = 8;
    for gene in ["GAPDH", "ICP27"] {
        for code in cdnas {
            for replicate in 1..=3 {
                let values = [("gene", gene), ("sample", code), ("replicate", &replicate.to_string())]
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .into();
                marks.push(Mark { row, col: 4, role: "ct".into(), values });
                row += 1;
            }
        }
        marks.push(Mark { row, col: 4, role: "ntc".into(), values: [("gene".to_string(), gene.to_string())].into() });
        row += 1;
    }
    b.run(|_, _| ());
    let shell = b.shell.clone();
    b.cx.update(|cx| shell.update(cx, |s, _| s.work.marks = marks));

    b.click("analysis-run");
    let out = b.read(|s| s.work.outcome.clone()).expect("it worked out");
    assert_eq!(out.problems, Vec::<String>::new(), "{:?}", out.notes);
    let fold = out.charts.iter().find(|c| c.id == "fold").expect("a fold change chart");
    let bar = |group: &str| fold.bars.iter().find(|b| b.group.contains(group)).unwrap_or_else(|| panic!("{group}: {:?}", fold.bars));
    // Mock is the control, so it sits at one; the infected condition is hundreds of times that, and acyclovir
    // knocks it back. Three cDNAs behind each bar, drawn as three points.
    assert!((bar("Mock").value - 1.0).abs() < 0.001, "{}", bar("Mock").value);
    assert!((500.0..800.0).contains(&bar("17syn+ MOI 0.1").value), "{}", bar("17syn+ MOI 0.1").value);
    // Acyclovir knocks it back, but doesn't stop it.
    let acv = bar("Acyclovir");
    assert!((20.0..40.0).contains(&acv.value), "{}", acv.value);
    assert!(fold.bars.iter().all(|b| b.points.len() == 3), "three biological replicates a bar");
    assert!(fold.bars.iter().filter(|b| !b.group.contains("Mock")).all(|b| b.error.is_some_and(|e| e > 0.0)), "error bars");

    // Every condition in one chart to start with, then one chart each.
    assert!(b.read(|s| s.work.panels.values().all(|p| *p == 0)), "one chart to begin with");
    b.click("panels-each");
    assert!(
        b.read(|s| {
            let mut seen: Vec<usize> = s.work.panels.values().copied().collect();
            seen.sort_unstable();
            seen.dedup();
            seen.len() == s.work.panels.len()
        }),
        "a chart each"
    );

    // Recorded, it comes back with the run: the plate, the marks and the answer.
    b.click("analysis-keep");
    assert!(b.read(|s| s.work.recorded && s.work.problem.is_none()), "{:?}", b.read(|s| s.work.problem.clone()));
    let kept = b.read(|s| {
        let (t, n) = s.work.run.unwrap();
        let track = s.store.track(t).unwrap();
        labtrack_core::analysis::of_node(track, n).last().map(|(_, a)| (a.marks.len(), a.sheet.rows.len(), a.outcome.charts.len()))
    });
    assert_eq!(kept, Some((56, 64, out.charts.len())));
}

/// The BCA, the same way: the readings, the standards, the dilutions, and the curve to look at.
#[gpui_kit::test]
fn bca_readings_make_a_curve_and_loading_volumes(cx: &mut TestAppContext) {
    use labtrack_core::plugin::Mark;
    let mut b = Bench::open(cx, true);
    b.click("nav-analysis");
    let code =
        b.read(|s| s.store.tracks().iter().flat_map(|t| t.nodes.iter()).find(|n| n.kind == "bca_run").map(|n| n.code.clone()).unwrap());
    b.click(gpui_kit::SharedString::from(format!("run-{code}")));
    assert_eq!(b.read(|s| s.work.plugin.clone()), Some("bca".into()));
    let lysates = b.read(|s| {
        let (t, n) = s.work.run.unwrap();
        let run = s.store.track(t).unwrap().node(n).unwrap();
        labtrack_core::analysis::inputs(&s.store, run).iter().map(|i| i.code.clone()).collect::<Vec<_>>()
    });
    assert_eq!(lysates.len(), 3, "a lysate for each condition: {lysates:?}");

    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/bca-plate.csv");
    b.type_in("analysis-path", file);
    b.click("analysis-open");
    assert!(b.read(|s| s.work.sheet().unwrap().rows.len()) > 20);

    // The standards, in duplicate, down the first two columns; then each lysate at two dilutions.
    let mut marks: Vec<Mark> = vec![];
    let mut row = 2;
    for conc in [0.0, 25.0, 125.0, 250.0, 500.0, 750.0, 1000.0, 2000.0] {
        for _ in 0..2 {
            let role = if conc == 0.0 { "blank" } else { "standard" };
            marks.push(Mark { row, col: 3, role: role.into(), values: [("conc".to_string(), conc.to_string())].into() });
            row += 1;
        }
    }
    for code in &lysates {
        for dilution in [10, 20] {
            for replicate in 1..=2 {
                let values = [("sample", code.as_str()), ("dilution", &dilution.to_string()), ("replicate", &replicate.to_string())]
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .into();
                marks.push(Mark { row, col: 3, role: "sample".into(), values });
                row += 1;
            }
        }
    }
    b.run(|_, _| ());
    let shell = b.shell.clone();
    b.cx.update(|cx| {
        shell.update(cx, |s, _| {
            s.work.marks = marks;
            // 20 µg to load in 30 µL, and a curve that bends.
            s.work.settings.insert("fit".into(), "quadratic".into());
            s.work.settings.insert("target_ug".into(), "20".into());
            s.work.settings.insert("target_volume".into(), "30".into());
        })
    });
    b.click("analysis-run");
    let out = b.read(|s| s.work.outcome.clone()).expect("it worked out");
    assert_eq!(out.problems, Vec::<String>::new(), "{:?}", out.notes);

    // The standard curve, to look at: the standards, the line through them, and each lysate on it.
    let curve = out.charts.iter().find_map(|c| c.curve.as_ref().map(|k| (c, k))).expect("a curve");
    assert_eq!(curve.1.points.len(), 14, "the standards, the blank apart");
    assert!(curve.1.unknowns.len() == 6, "each lysate at each dilution, on the curve");
    assert!(curve.1.fit_text.contains("R²"), "{}", curve.1.fit_text);
    assert!(curve.0.name.to_lowercase().contains("curve") || curve.0.id.contains("curve"), "{}", curve.0.name);

    // The dilutions of one lysate must agree, which is what the dilution chart is for.
    let dilutions = out.charts.iter().find(|c| c.id == "dilutions").expect("a chart of the dilutions");
    assert_eq!(dilutions.bars.len(), 6);
    for code in &lysates {
        let mine: Vec<f64> = dilutions.bars.iter().filter(|b| b.group == *code).map(|b| b.value).collect();
        assert_eq!(mine.len(), 2, "{code}");
        let off = (mine[0] - mine[1]).abs() / mine[0];
        assert!(off < 0.1, "{code}: ×10 and ×20 should agree, got {mine:?}");
    }
    // What was in them, and how much of each to load.
    let table = out.tables.iter().find(|t| t.id == "lysates").unwrap();
    assert_eq!(table.rows.len(), 6);
    assert!(table.columns.iter().any(|c| c.contains("Load")) && table.columns.iter().any(|c| c.contains("Buffer")));
    let first: f64 = table.rows[0][5].parse().unwrap();
    assert!((1400.0..2300.0).contains(&first), "a lysate of a few mg/mL: {first}");
    let load: f64 = table.rows[0][6].parse().unwrap();
    assert!((20.0 / (first / 1000.0) - load).abs() < 0.2, "20 µg of it: {load} µL");
}

/// A plaque assay from end to end, and the figure that comes off it.
#[gpui_kit::test]
fn plaque_counts_become_a_titre_and_a_figure(cx: &mut TestAppContext) {
    use labtrack_core::plugin::Mark;
    let mut b = Bench::tall(cx, true);
    b.click("nav-analysis");
    let code =
        b.read(|s| s.store.tracks().iter().flat_map(|t| t.nodes.iter()).find(|n| n.kind == "plaque_run").map(|n| n.code.clone()).unwrap());
    b.click(gpui_kit::SharedString::from(format!("run-{code}")));
    assert_eq!(b.read(|s| s.work.plugin.clone()), Some("plaque".into()));
    let supernatants = b.read(|s| {
        let (t, n) = s.work.run.unwrap();
        let run = s.store.track(t).unwrap().node(n).unwrap();
        labtrack_core::analysis::inputs(&s.store, run).iter().map(|i| i.code.clone()).collect::<Vec<_>>()
    });
    assert_eq!(supernatants.len(), 2, "one off each infected condition: {supernatants:?}");

    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/plaque-counts.csv");
    b.type_in("analysis-path", file);
    b.click("analysis-open");

    // Three wells of each dilution of each supernatant, as they lie in the file.
    let mut marks: Vec<Mark> = vec![];
    let rows = b.read(|s| s.work.sheet().unwrap().rows.clone());
    let mut counted: std::collections::BTreeMap<String, usize> = Default::default();
    for (row, line) in rows.iter().enumerate() {
        let (sample, dilution) = (line.get(1).cloned().unwrap_or_default(), line.get(2).cloned().unwrap_or_default());
        if !sample.starts_with("SN-") || dilution.parse::<f64>().is_err() {
            continue;
        }
        let n = counted.entry(format!("{sample}/{dilution}")).or_default();
        *n += 1;
        let values = [("sample", sample.as_str()), ("dilution", dilution.as_str()), ("replicate", &n.to_string())]
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .into();
        marks.push(Mark { row, col: 3, role: "count".into(), values });
    }
    assert_eq!(marks.len(), 24, "a 24-well plate");
    b.run(|_, _| ());
    let shell = b.shell.clone();
    b.cx.update(|cx| shell.update(cx, |s, _| s.work.marks = marks));
    b.click("analysis-run");

    let out = b.read(|s| s.work.outcome.clone()).expect("it worked out");
    assert_eq!(out.problems, Vec::<String>::new(), "{:?}", out.notes);
    let titres = out.tables.iter().find(|t| t.id == "titres").unwrap();
    let log = |code: &str| titres.rows.iter().find(|r| r[0] == code).unwrap()[3].parse::<f64>().unwrap();
    // The counts were made from 4 × 10⁶ and 2.5 × 10⁵ PFU/mL, 250 µL a well.
    assert!((log("SN-0001") - 4e6f64.log10()).abs() < 0.03, "{}", log("SN-0001"));
    assert!((log("SN-0002") - 2.5e5f64.log10()).abs() < 0.03, "{}", log("SN-0002"));
    // Acyclovir held it back, which is what the two bars are there to show.
    let chart = out.charts.iter().find(|c| c.id == "titre").unwrap();
    assert_eq!(chart.bars.len(), 2);
    assert!(chart.bars.iter().any(|b| b.group.contains("Acyclovir")), "{:?}", chart.bars);
    assert!(chart.bars.iter().any(|b| b.group.starts_with("No ")), "the one that had none says so: {:?}", chart.bars);

    // The figure: what is on the screen is what is written, as SVG and as a TIFF at 300 dpi.
    b.click("save-titre-svg");
    b.click("save-titre-tiff");
    let folder = b.read(|s| s.folder.join("figures"));
    let svg = std::fs::read_to_string(folder.join(format!("{code} titre.svg"))).expect("the SVG");
    assert!(svg.starts_with("<svg xmlns=") && svg.contains("PFU/mL") && svg.contains("Acyclovir"));
    let tiff = std::fs::read(folder.join(format!("{code} titre.tiff"))).expect("the TIFF");
    assert!(tiff.starts_with(b"II") || tiff.starts_with(b"MM"));
    assert!(b.read(|s| s.work.saved.clone()).is_some_and(|s| s.starts_with("Saved")));

    // The figure follows what is on the screen: split the conditions and it has two panels, not one.
    let one = b.read(|s| s.work.width_mm);
    assert_eq!(one, None, "the width suits what is in it until it is set");
    b.click("panels-each");
    b.click("save-titre-svg");
    let split = std::fs::read_to_string(folder.join(format!("{code} titre.svg"))).unwrap();
    assert!(split.len() > svg.len() && split.matches("rotate(-90").count() == 1, "two panels, one value axis");
}

/// Counting a plaque assay by eye: an empty plate, typed into well by well, then worked out.
#[gpui_kit::test]
fn a_plate_is_counted_by_eye(cx: &mut TestAppContext) {
    use labtrack_core::plugin::Mark;
    let mut b = Bench::tall(cx, true);
    b.click("nav-analysis");
    let code =
        b.read(|s| s.store.tracks().iter().flat_map(|t| t.nodes.iter()).find(|n| n.kind == "plaque_run").map(|n| n.code.clone()).unwrap());
    b.click(gpui_kit::SharedString::from(format!("run-{code}")));
    b.click("analysis-plate");
    // The shape of the plate the run was done on, read off the run itself.
    let (rows, columns) = b.read(|s| {
        let sheet = s.work.sheet().unwrap();
        (sheet.rows.len(), sheet.rows[0].len())
    });
    assert_eq!((rows, columns), (5, 7), "a 24-well plate, with its letters and numbers");
    assert!(b.read(|s| s.work.sheet().unwrap().typed()));
    assert_eq!(b.read(|s| s.work.editing), Some((1, 1)), "the cursor starts in A1");

    // Type a count, press Enter, and the next well is ready: a plate is counted without the mouse.
    b.type_in("cell-B2", "12");
    assert_eq!(b.read(|s| s.work.sheet().unwrap().rows[1][1].clone()), "12", "A1");
    b.run(|w, cx| w.press("enter", cx));
    assert_eq!(b.read(|s| s.work.editing), Some((1, 2)), "on to A2");
    b.type_in("cell-C2", "9");
    b.run(|w, cx| w.press("enter", cx));
    b.type_in("cell-D2", "15");
    // Shift-Enter goes back to the well before.
    b.run(|w, cx| w.press("shift-enter", cx));
    assert_eq!(b.read(|s| s.work.editing), Some((1, 2)), "back to A2");
    assert_eq!(b.read(|s| s.work.sheet().unwrap().rows[1][1..4].to_vec()), ["12", "9", "15"]);

    // The end of a row carries on at the start of the next.
    b.cx.update({
        let shell = b.shell.clone();
        move |cx| shell.update(cx, |s, _| s.work.editing = Some((1, 6)))
    });
    b.run(|w, cx| w.press("enter", cx));
    assert_eq!(b.read(|s| s.work.editing), Some((2, 1)), "A6 is followed by B1");

    // Mark the three wells as one supernatant at one dilution and work it out.
    let supernatant = b.read(|s| {
        let (t, n) = s.work.run.unwrap();
        let run = s.store.track(t).unwrap().node(n).unwrap();
        labtrack_core::analysis::inputs(&s.store, run)[0].code.clone()
    });
    let marks: Vec<Mark> = (1..=3)
        .map(|c| Mark {
            row: 1,
            col: c,
            role: "count".into(),
            values: [("sample", supernatant.as_str()), ("dilution", "4"), ("replicate", &c.to_string())]
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .into(),
        })
        .collect();
    let shell = b.shell.clone();
    b.cx.update(|cx| shell.update(cx, |s, _| s.work.marks = marks));
    b.click("analysis-run");
    let out = b.read(|s| s.work.outcome.clone()).expect("it worked out");
    assert_eq!(out.problems, Vec::<String>::new(), "{:?}", out.notes);
    // 12 is the mean of 12, 9 and 15, and 12 ÷ (0.25 mL × 10⁻⁴) is 4.8 × 10⁵ PFU/mL.
    let titres = out.tables.iter().find(|t| t.id == "titres").unwrap();
    let log: f64 = titres.rows[0][3].parse().unwrap();
    assert!((log - 4.8e5f64.log10()).abs() < 0.01, "{log}");

    // What was typed is what is recorded: the plate goes in as it stands.
    b.click("analysis-keep");
    let kept = b.read(|s| {
        let (t, n) = s.work.run.unwrap();
        let track = s.store.track(t).unwrap();
        labtrack_core::analysis::of_node(track, n).last().map(|(_, a)| (a.sheet.rows[1][1..4].to_vec(), a.sheet.typed()))
    });
    assert_eq!(kept, Some((vec!["12".to_string(), "9".into(), "15".into()], true)));
}

/// A condition can be called something else on the figure, and what it is called never changes what it is.
#[gpui_kit::test]
fn a_condition_can_be_renamed_on_the_figure(cx: &mut TestAppContext) {
    let mut b = Bench::tall(cx, true);
    b.click("nav-analysis");
    let code =
        b.read(|s| s.store.tracks().iter().flat_map(|t| t.nodes.iter()).find(|n| n.kind == "plaque_run").map(|n| n.code.clone()).unwrap());
    b.click(gpui_kit::SharedString::from(format!("run-{code}")));
    let groups = b.read(|s| s.work.panels.keys().cloned().collect::<Vec<_>>());
    assert_eq!(groups.len(), 2, "{groups:?}");
    let long = groups.iter().find(|g| g.contains("Acyclovir")).unwrap().clone();

    // The figure says what the condition says, until it is given another name.
    b.click("save-titre-svg");
    let file = b.read(|s| s.folder.join("figures").join(format!("{code} titre.svg")));
    assert!(std::fs::read_to_string(&file).unwrap().contains("Acyclovir"));

    b.type_in(gpui_kit::SharedString::from(format!("label-{long}")), "ACV");
    assert_eq!(b.read(|s| s.work.labels.get(&long).cloned()), Some("ACV".into()));
    // The condition's own words are untouched: the label stands for them, it does not replace them.
    assert!(b.read(|s| s.work.panels.contains_key(&long)), "still keyed by what the condition says");
    assert!(b.read(|s| {
        let (t, n) = s.work.run.unwrap();
        let run = s.store.track(t).unwrap().node(n).unwrap();
        labtrack_core::analysis::inputs(&s.store, run).iter().any(|i| i.conditions.iter().any(|c| c.text == "Acyclovir 50µM"))
    }));
    b.click("save-titre-svg");
    let renamed = std::fs::read_to_string(&file).unwrap();
    assert!(renamed.contains(">ACV<") && !renamed.contains("Acyclovir"), "the figure says what it was told to");

    // Recorded with the analysis, so the figure comes back the same; and the arrow puts it back.
    b.click("analysis-keep");
    let kept = b.read(|s| {
        let (t, n) = s.work.run.unwrap();
        let track = s.store.track(t).unwrap();
        labtrack_core::analysis::of_node(track, n).last().map(|(_, a)| a.labels.clone()).unwrap_or_default()
    });
    assert_eq!(kept.get(&long).map(String::as_str), Some("ACV"));
    b.click(gpui_kit::SharedString::from(format!("unname-{long}")));
    assert_eq!(b.read(|s| s.work.labels.get(&long).cloned()), None, "back to what the condition says");
}

/// A result says what worked it out, and keeps saying it when a newer analysis is installed.
#[gpui_kit::test]
fn an_analysis_keeps_the_pin_it_was_worked_out_with(cx: &mut TestAppContext) {
    use labtrack_core::module::{self, Pin};
    let mut b = Bench::tall(cx, true);
    b.click("nav-analysis");
    // The demo installed every module labtrack carries, each pinned to the commit it was built from.
    let pins = b.read(|s| s.lib.modules.all.iter().map(|m| m.pin.clone().unwrap_or_default()).collect::<Vec<_>>());
    assert_eq!(pins.len(), 4, "core and the three that hold an analysis");
    assert!(pins.iter().all(|p| p.repo == module::HOME && p.carried && !p.files.is_empty()), "{pins:?}");

    let code = b.read(|s| {
        s.store.tracks().iter().flat_map(|t| t.nodes.iter()).find(|n| n.kind == "qpcr_run" && !n.planned).map(|n| n.code.clone()).unwrap()
    });
    b.click(gpui_kit::SharedString::from(format!("run-{code}")));
    // What was recorded says which analysis worked it out, down to the commit.
    let pin = b
        .read(|s| {
            let (t, n) = s.work.run.unwrap();
            labtrack_core::analysis::of_node(s.store.track(t).unwrap(), n).last().and_then(|(_, a)| a.pin.clone())
        })
        .expect("a pin");
    assert_eq!(pin.repo, module::HOME);
    assert_eq!(pin.files, b.read(|s| s.work.plugins.get("qpcr").unwrap().pin.clone().unwrap().files));
    let (said, behind) = b.read(|s| s.work.ran_with.clone()).unwrap();
    assert!(said.starts_with("qPCR v1") && said.contains(&pin.short()), "{said}");
    assert!(!behind, "it is the one that is installed");

    // A newer one goes in. The entry is untouched, and labtrack says the two are not the same.
    let library = b.read(|s| s.folder.join("library"));
    let folder = library.join("modules/qpcr");
    let files: Vec<(String, Vec<u8>)> = walk(&folder)
        .into_iter()
        .map(|f| (f.strip_prefix(&folder).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(&f).unwrap()))
        .filter(|(name, _)| name != "pin.yaml")
        .collect();
    let moved = Pin {
        repo: module::HOME.into(),
        commit: "b7e4d10ff00ba5eca11ab1ec0ffee00dd15ea5e0".into(),
        path: "library/modules/qpcr".into(),
        ..Default::default()
    };
    module::install(&library, "qpcr", &files, moved.clone()).unwrap();
    b.run(|_, _| ());
    let shell = b.shell.clone();
    b.cx.update(|cx| shell.update(cx, |s, cx| s.reload_plugins(cx)));
    b.click(gpui_kit::SharedString::from(format!("run-{code}")));
    let (said, behind) = b.read(|s| s.work.ran_with.clone()).unwrap();
    assert!(behind, "the installed one has moved on");
    assert!(said.contains(&pin.short()), "it still says what worked it out: {said}");
    let again = b.read(|s| {
        let (t, n) = s.work.run.unwrap();
        labtrack_core::analysis::of_node(s.store.track(t).unwrap(), n).last().map(|(_, a)| a.pin.clone()).unwrap()
    });
    assert_eq!(again, Some(pin.clone()), "the entry was not touched");

    // Working it out again records a second entry, with the newer pin; the first one stays.
    b.click("analysis-run");
    b.click("analysis-keep");
    let all = b.read(|s| {
        let (t, n) = s.work.run.unwrap();
        labtrack_core::analysis::of_node(s.store.track(t).unwrap(), n)
            .iter()
            .map(|(_, a)| a.pin.clone().unwrap_or_default().commit)
            .collect::<Vec<_>>()
    });
    assert_eq!(all.len(), 2, "both are there");
    assert_eq!(all[0], pin.commit, "the first keeps what it was worked out with");
    assert_eq!(all[1], moved.commit, "the second says the newer one");
}

/// Taking an analysis out leaves what it worked out exactly where it was.
#[gpui_kit::test]
fn taking_an_analysis_out_leaves_its_results(cx: &mut TestAppContext) {
    let mut b = Bench::tall(cx, true);
    b.click("nav-analysis");
    let code =
        b.read(|s| s.store.tracks().iter().flat_map(|t| t.nodes.iter()).find(|n| n.kind == "bca_run").map(|n| n.code.clone()).unwrap());
    b.click("nav-settings");
    b.click("remove-bca");
    assert_eq!(b.read(|s| s.work.plugins.all.len()), 2);
    b.click("nav-analysis");
    b.click(gpui_kit::SharedString::from(format!("run-{code}")));
    // The numbers are still there, and still say what worked them out.
    let (said, behind) = b.read(|s| s.work.ran_with.clone()).unwrap();
    assert!(said.starts_with("BCA protein assay v1"), "{said}");
    assert!(!behind, "there is nothing newer to compare with");
    assert!(b.read(|s| s.work.outcome.is_some()), "what it worked out is recorded, not worked out again");
    // Put it back and it is the same one.
    b.click("nav-settings");
    b.click("install-bca");
    assert_eq!(b.read(|s| s.work.plugins.all.len()), 3);
}

/// Every file under a folder, for copying a module about in a test.
fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.path().is_dir() {
            true => out.extend(walk(&entry.path())),
            false => out.push(entry.path()),
        }
    }
    out.sort();
    out
}

/// A module carries nodes, not only an analysis: taking it out takes its samples and graph
/// templates with it, and putting it back brings them back.
#[gpui_kit::test]
fn a_module_carries_what_a_graph_is_made_of(cx: &mut TestAppContext) {
    let mut b = Bench::tall(cx, true);
    let samples = |b: &mut Bench| b.read(|s| s.lib.samples.iter().map(|v| v.id.clone()).collect::<Vec<_>>());
    let graphs = |b: &mut Bench| b.read(|s| s.lib.tracks.iter().map(|g| g.id.clone()).collect::<Vec<_>>());
    assert!(samples(&mut b).contains(&"plaque_run".to_string()), "the plaque module's sample is in the library");
    assert!(graphs(&mut b).contains(&"plaque".to_string()));
    // Core's own nodes come from a module too.
    assert!(samples(&mut b).contains(&"slide".to_string()));

    b.click("nav-settings");
    b.click("remove-plaque");
    assert!(!samples(&mut b).contains(&"plaque_run".to_string()), "out with the module");
    assert!(!b.read(|s| s.folder.join("library/modules/plaque").exists()), "its files are gone");
    assert!(samples(&mut b).contains(&"slide".to_string()), "core is untouched");
    // A graph already started on its template keeps that template: the store holds what it started with.
    assert!(graphs(&mut b).contains(&"plaque".to_string()), "a graph that is using it still renders");

    b.click("install-plaque");
    assert!(samples(&mut b).contains(&"plaque_run".to_string()), "back with it");
    assert!(graphs(&mut b).contains(&"plaque".to_string()));
    // And it is pinned, like any other.
    let pin = b.read(|s| s.lib.modules.get("plaque").unwrap().pin.clone()).unwrap();
    assert!(!pin.commit.is_empty(), "pinned to a commit");
    assert!(!pin.files.is_empty(), "every file hashed");
}

/// Core cannot be taken out: everything else is built on it.
#[gpui_kit::test]
fn core_stays(cx: &mut TestAppContext) {
    let mut b = Bench::tall(cx, false);
    b.click("nav-settings");
    assert!(b.read(|s| s.lib.modules.get("core").is_some()));
    assert!(labtrack_core::module::remove(&b.read(|s| s.folder.join("library")), "core").is_err(), "it refuses");
}
