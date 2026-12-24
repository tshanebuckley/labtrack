//! Every module is pinned to a commit: what that means when one is installed, tampered with, or moves on.

use labdomain::github::{Repo, Role};
use labdomain::stand_in::StandIn;
use labtrack_core::library::Library;
use labtrack_core::module::{self, Modules};
use labtrack_core::plugin::Plugins;
use std::collections::BTreeMap;

/// A module small enough to carry, and real enough to install: a sample, a graph that takes it, and an analysis.
fn files(id: &str, version: u32) -> Vec<(String, String)> {
    vec![
        (format!("{id}/module.yaml"), format!("id: {id}\nversion: {version}\nname: {}\n", id.to_uppercase())),
        (format!("{id}/samples/{id}_thing.yaml"), format!("id: {id}_thing\nversion: 1\nname: Thing\nprefix: TH\nform: tube\n")),
        (
            format!("{id}/plugin.yaml"),
            format!("id: {id}\nversion: {version}\nname: {}\nfor: [{id}_thing]\nroles: [{{id: x, name: X}}]\n", id.to_uppercase()),
        ),
        (format!("{id}/analysis.wasm"), "\0asm\u{1}\0\0\0".to_string()),
    ]
}

fn save(repo: &Repo, files: &[(String, String)], message: &str) -> String {
    let there = repo.snapshot().unwrap();
    let changes: BTreeMap<String, Option<String>> = files.iter().map(|(p, t)| (p.clone(), Some(t.clone()))).collect();
    repo.commit(&there, &changes, message).unwrap().head().to_string()
}

#[test]
fn a_fresh_library_gets_core_and_is_offered_the_rest() {
    let library = tempfile::tempdir().unwrap();
    assert_eq!(Modules::load(library.path()).all.len(), 0, "nothing until it is installed");

    Library::prepare(library.path()).unwrap();
    let installed = Modules::load(library.path());
    assert_eq!(installed.problems, Vec::<String>::new());
    assert_eq!(installed.all.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), [module::CORE], "core only");

    // Core holds what a graph is made of, and the library reads it.
    let lib = Library::load(library.path());
    assert_eq!(lib.problems, Vec::<String>::new());
    assert!(lib.vessels.iter().any(|v| v.id == "plate_24") && lib.samples.iter().any(|s| s.id == "slide"));
    assert!(lib.tracks.iter().any(|t| t.id == "organoid"), "the graph templates too");
    // What core doesn't hold isn't there: the qPCR plate comes with its own module.
    assert!(!lib.samples.iter().any(|s| s.id == "qpcr_run"));
    assert_eq!(Plugins::load(library.path()).all.len(), 0, "and no analysis");

    // The rest are offered, each saying what it holds.
    let offered = module::carried(library.path());
    assert_eq!(offered.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["core", "bca", "plaque", "qpcr"]);
    assert!(offered[0].installed.is_some() && offered.iter().skip(1).all(|o| o.installed.is_none()));
    let qpcr = offered.iter().find(|o| o.id == "qpcr").unwrap();
    assert!(
        qpcr.holds.contains("1 sample") && qpcr.holds.contains("1 graph template") && qpcr.holds.contains("an analysis"),
        "{}",
        qpcr.holds
    );

    // Putting one in brings its sample, its graph template and its analysis together.
    module::install_carried(library.path(), "qpcr", "2026-12-24").unwrap();
    let lib = Library::load(library.path());
    assert!(lib.samples.iter().any(|s| s.id == "qpcr_run") && lib.tracks.iter().any(|t| t.id == "qpcr"));
    assert_eq!(Plugins::load(library.path()).all.len(), 1);
    assert_eq!(lib.problems, Vec::<String>::new());
}

#[test]
fn core_stays_and_a_module_that_is_needed_stays_with_it() {
    let library = tempfile::tempdir().unwrap();
    Library::prepare(library.path()).unwrap();
    module::install_carried(library.path(), "qpcr", "2026-12-24").unwrap();

    // Core can't go: a graph can hold nothing without its vessels and samples.
    let said = module::remove(library.path(), module::CORE).unwrap_err().to_string();
    assert!(said.contains("can't be taken out"), "{said}");
    // qPCR needs core, and says so when core is asked for.
    assert!(Modules::load(library.path()).get("qpcr").unwrap().needs.contains(&module::CORE.to_string()));
    // Taking qPCR out takes its sample and its graph template with it.
    module::remove(library.path(), "qpcr").unwrap();
    let lib = Library::load(library.path());
    assert!(!lib.samples.iter().any(|s| s.id == "qpcr_run") && !lib.tracks.iter().any(|t| t.id == "qpcr"));
    assert_eq!(lib.problems, Vec::<String>::new(), "and leaves nothing dangling");
}

#[test]
fn a_file_changed_under_labtrack_is_not_used() {
    let library = tempfile::tempdir().unwrap();
    Library::prepare(library.path()).unwrap();
    // Someone edits a sample of a pinned module by hand.
    let at = library.path().join("modules/core/samples/slide.yaml");
    let was = std::fs::read_to_string(&at).unwrap();
    std::fs::write(&at, was.replace("name:", "name: changed ")).unwrap();
    let after = Modules::load(library.path());
    assert!(after.get(module::CORE).is_none(), "it isn't used");
    assert!(after.problems[0].contains("not the one it is pinned to"), "{:?}", after.problems);
}

#[test]
fn a_module_is_installed_from_a_repository_at_a_commit_and_stays_there() {
    let hub = StandIn::new();
    hub.create("lab/modules", false, "t1");
    let repo = Repo::new("lab/modules", Some("t1")).unwrap().at(&hub.address);
    repo.mark(Role::Modules).unwrap();
    let library = tempfile::tempdir().unwrap();
    Library::prepare(library.path()).unwrap();

    assert!(module::install_from(library.path(), &repo, "ours", None, "2026-12-24").is_err(), "nothing of that name yet");
    let one = save(&repo, &files("ours", 1), "ours");
    let put = module::install_from(library.path(), &repo, "ours", None, "2026-12-24").unwrap();
    assert_eq!(put.id, "ours");
    let pin = put.pin.clone().unwrap();
    assert_eq!((pin.repo.as_str(), pin.commit.as_str(), pin.version, pin.carried), ("lab/modules", one.as_str(), 1, false));
    // Every file of it is pinned, not just the one that names it.
    assert_eq!(pin.files.len(), 4, "{:?}", pin.files.keys().collect::<Vec<_>>());
    assert!(Library::load(library.path()).samples.iter().any(|s| s.id == "ours_thing"));
    assert_eq!(module::look_for_newer(&Modules::load(library.path()), &repo).0, vec![]);

    // The repository moves on. labtrack says so, and what is installed does not change by itself.
    let two = save(&repo, &files("ours", 2), "ours v2");
    let (newer, problems) = module::look_for_newer(&Modules::load(library.path()), &repo);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(newer.len(), 1);
    assert_eq!((newer[0].id.as_str(), newer[0].commit.as_str()), ("ours", two.as_str()));
    assert_eq!(Modules::load(library.path()).get("ours").unwrap().version, 1, "nothing moved on its own");

    // The old commit still reads as it was, which is what a pin is for.
    let was = module::fetch(&repo, "ours", &one).unwrap();
    let said = String::from_utf8(was.iter().find(|(f, _)| f == "module.yaml").unwrap().1.clone()).unwrap();
    assert!(said.contains("version: 1"), "{said}");

    // Moving up is a choice, and it is a different pin afterwards.
    let moved = module::install_from(library.path(), &repo, "ours", Some(&two), "2026-12-25").unwrap();
    assert_eq!((moved.version, moved.pin.unwrap().commit.as_str()), (2, two.as_str()));
    assert_eq!(module::look_for_newer(&Modules::load(library.path()), &repo).0, vec![]);
    // Core is pinned to labtrack, not to this repository, so it was never asked about.
    assert_eq!(Modules::load(library.path()).get(module::CORE).unwrap().pin.clone().unwrap().repo, module::HOME);
}

#[test]
fn a_file_taken_out_upstream_is_taken_out_here() {
    let hub = StandIn::new();
    hub.create("lab/modules", false, "t1");
    let repo = Repo::new("lab/modules", Some("t1")).unwrap().at(&hub.address);
    repo.mark(Role::Modules).unwrap();
    let library = tempfile::tempdir().unwrap();
    Library::prepare(library.path()).unwrap();
    save(&repo, &files("ours", 1), "ours");
    module::install_from(library.path(), &repo, "ours", None, "2026-12-24").unwrap();
    assert!(library.path().join("modules/ours/samples/ours_thing.yaml").exists());

    // The sample goes upstream; moving up takes it out here rather than leaving it behind.
    let there = repo.snapshot().unwrap();
    let gone: BTreeMap<String, Option<String>> = [("ours/samples/ours_thing.yaml".to_string(), None)].into();
    let after = repo.commit(&there, &gone, "no more thing").unwrap();
    module::install_from(library.path(), &repo, "ours", Some(after.head()), "2026-12-25").unwrap();
    assert!(!library.path().join("modules/ours/samples/ours_thing.yaml").exists(), "it was left behind");
    let pin = Modules::load(library.path()).get("ours").unwrap().pin.clone().unwrap();
    assert_eq!(pin.files.len(), 3);
}

#[test]
fn a_build_with_uncommitted_modules_says_so() {
    let library = tempfile::tempdir().unwrap();
    let put = module::install_carried(library.path(), module::CORE, "2026-12-24").unwrap();
    let pin = put.pin.unwrap();
    assert_eq!(pin.changed, module::BUILT_CHANGED);
    let said = pin.in_short();
    match (module::BUILT_AT.is_empty(), pin.changed) {
        (true, _) => assert!(said.contains("outside a git working copy"), "{said}"),
        (_, true) => assert!(said.contains("with changes"), "{said}"),
        _ => assert!(said.contains(&pin.short()) && !said.contains("changes"), "{said}"),
    }
}

/// A graph records what the library held when it was started, so a node can be traced to its definitions.
#[test]
fn a_graph_records_the_modules_it_was_started_under() {
    use labtrack_core::store::Store;
    let folder = tempfile::tempdir().unwrap();
    let library = folder.path().join("library");
    Library::prepare(&library).unwrap();
    let mut lib = Library::load(&library);
    for unit in labtrack_core::demo::units() {
        lib.save_unit(&library, unit).unwrap();
    }
    let mut store = Store::open(&folder.path().join("t.db")).unwrap();
    labtrack_core::demo::fill(&mut store, &mut lib, &library).unwrap();

    let started = store.tracks()[0].modules.clone();
    assert!(!started.is_empty(), "it says what it was started under");
    assert_eq!(started.keys().cloned().collect::<Vec<_>>(), ["bca", "core", "plaque", "qpcr"]);
    // Each is the commit that module was pinned to, not a branch or a version.
    let installed = Modules::load(&library);
    for (id, commit) in &started {
        assert_eq!(Some(commit), installed.get(id).and_then(|m| m.pin.as_ref()).map(|p| &p.commit), "{id}");
        assert!(commit.len() >= 7, "{id}: {commit}");
    }

    // A module moves on. What was started before says what it was started under, not what is installed now.
    module::remove(&library, "plaque").unwrap();
    let after = Library::load(&library);
    assert!(after.modules.get("plaque").is_none());
    drop(store);
    let again = Store::open(&folder.path().join("t.db")).unwrap();
    assert_eq!(again.tracks()[0].modules, started, "the graph is untouched");
}
