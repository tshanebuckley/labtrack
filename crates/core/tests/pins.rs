//! Every analysis is pinned to a commit: what that means when one is installed, tampered with, or moves on.

use labdomain::github::{Repo, Role};
use labdomain::stand_in::StandIn;
use labtrack_core::plugin::{self, Plugins};
use std::collections::BTreeMap;

/// A plugin.yaml and a module small enough to carry, and real enough to install.
fn files(id: &str, version: u32) -> (String, &'static str) {
    let yaml = format!("id: {id}\nversion: {version}\nname: {}\nfor: [thing_run]\nroles: [{{id: x, name: X}}]\n", id.to_uppercase());
    (yaml, "\0asm\u{1}\0\0\0")
}

fn save(repo: &Repo, files: &[(&str, &str)], message: &str) -> String {
    let there = repo.snapshot().unwrap();
    let changes: BTreeMap<String, Option<String>> = files.iter().map(|(p, t)| (p.to_string(), Some(t.to_string()))).collect();
    repo.commit(&there, &changes, message).unwrap().head().to_string()
}

#[test]
fn what_labtrack_carries_is_offered_and_installed_with_a_pin() {
    let library = tempfile::tempdir().unwrap();
    // Nothing is live until it is installed, whatever labtrack was built with.
    assert_eq!(Plugins::load(library.path()).all.len(), 0);
    let offered = plugin::carried(library.path());
    assert_eq!(offered.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(), ["qpcr", "bca", "plaque"]);
    assert!(offered.iter().all(|o| o.installed.is_none()), "none of them yet");
    assert!(offered.iter().all(|o| !o.name.is_empty() && !o.description.is_empty()), "each says what it is");

    // Two of the three: the one left out stays out, which is the point of offering them.
    for id in ["qpcr", "plaque"] {
        plugin::install_carried(library.path(), id, "2026-12-24").unwrap();
    }
    let now = Plugins::load(library.path());
    assert_eq!(now.problems, Vec::<String>::new());
    assert_eq!(now.all.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["plaque", "qpcr"]);
    assert!(plugin::carried(library.path()).iter().find(|o| o.id == "bca").unwrap().installed.is_none());

    // Pinned to where it came from, and to the module itself.
    let pin = now.get("qpcr").unwrap().pin.clone().unwrap();
    assert_eq!((pin.repo.as_str(), pin.path.as_str(), pin.carried), (plugin::HOME, "library/plugins/qpcr", true));
    assert_eq!(pin.hash, labdomain::github::hash_bytes(&now.get("qpcr").unwrap().wasm));
    assert!(pin.version >= 1 && pin.installed == "2026-12-24");
    assert!(pin.in_short().contains(plugin::HOME));

    // Taking one out leaves the others alone.
    plugin::remove(library.path(), "qpcr").unwrap();
    assert_eq!(Plugins::load(library.path()).all.len(), 1);
    assert!(plugin::remove(library.path(), "qpcr").is_err(), "it is already gone");
}

#[test]
fn a_module_changed_under_labtrack_is_not_run() {
    let library = tempfile::tempdir().unwrap();
    plugin::install_carried(library.path(), "bca", "2026-12-24").unwrap();
    let dir = library.path().join("plugins/bca");
    // Someone drops another module in, keeping the declaration and the pin.
    std::fs::write(dir.join("analysis.wasm"), b"\0asm\x01\0\0\0").unwrap();
    let after = Plugins::load(library.path());
    assert!(after.get("bca").is_none(), "it isn't run");
    assert!(after.problems[0].contains("not the one it is pinned to"), "{:?}", after.problems);
}

#[test]
fn an_analysis_is_installed_from_a_repository_at_a_commit_and_stays_there() {
    let hub = StandIn::new();
    hub.create("lab/modules", false, "t1");
    let repo = Repo::new("lab/modules", Some("t1")).unwrap().at(&hub.address);
    repo.mark(Role::Modules).unwrap();
    let library = tempfile::tempdir().unwrap();
    let (yaml, wasm) = files("thing", 1);

    // Nothing of that name in the repository yet.
    assert!(plugin::install_from(library.path(), &repo, "plugins/thing", None, "2026-12-24").is_err());

    let one = save(&repo, &[("plugins/thing/plugin.yaml", &yaml), ("plugins/thing/analysis.wasm", wasm)], "thing");
    let put = plugin::install_from(library.path(), &repo, "plugins/thing", None, "2026-12-24").unwrap();
    assert_eq!(put.id, "thing");
    let pin = put.pin.clone().unwrap();
    assert_eq!((pin.repo.as_str(), pin.commit.as_str(), pin.version), ("lab/modules", one.as_str(), 1));
    assert!(!pin.carried);
    let installed = Plugins::load(library.path());
    assert_eq!(installed.get("thing").unwrap().version, 1);
    // Nothing newer: it is at the commit it was taken from.
    assert_eq!(plugin::look_for_newer(&installed, &repo).0, vec![]);

    // The repository moves on. labtrack says so, and the installed one does not change by itself.
    let (newer_yaml, _) = files("thing", 2);
    let two = save(&repo, &[("plugins/thing/plugin.yaml", &newer_yaml)], "thing v2");
    let (newer, problems) = plugin::look_for_newer(&installed, &repo);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(newer.len(), 1);
    assert_eq!((newer[0].id.as_str(), newer[0].commit.as_str()), ("thing", two.as_str()));
    assert_eq!(newer[0].pin.commit, one, "what is installed is still the first one");
    assert_eq!(Plugins::load(library.path()).get("thing").unwrap().version, 1, "nothing moved on its own");

    // The old commit still reads as it was, which is what a pin is for.
    let (was, _) = plugin::fetch(&repo, "plugins/thing", &one).unwrap();
    assert!(was.contains("version: 1"), "{was}");

    // Moving up is a choice, and it is a different pin afterwards.
    let moved = plugin::install_from(library.path(), &repo, "plugins/thing", Some(&two), "2026-12-25").unwrap();
    assert_eq!(moved.version, 2);
    assert_eq!(moved.pin.unwrap().commit, two);
    assert_eq!(plugin::look_for_newer(&Plugins::load(library.path()), &repo).0, vec![]);

    // A commit that isn't there, and a folder that holds something else.
    assert!(plugin::install_from(library.path(), &repo, "plugins/thing", Some("deadbeef"), "2026-12-25").is_err());
    let (other, _) = files("other", 1);
    let three = save(&repo, &[("plugins/other/plugin.yaml", &other), ("plugins/other/analysis.wasm", wasm)], "other");
    let got = plugin::install_from(library.path(), &repo, "plugins/other", Some(&three), "2026-12-25").unwrap();
    assert_eq!(got.id, "other", "the id comes from the declaration, not from the folder");
}

#[test]
fn an_analysis_pinned_elsewhere_is_not_asked_about() {
    let hub = StandIn::new();
    hub.create("lab/modules", false, "t1");
    hub.create("other/modules", false, "t2");
    let repo = Repo::new("lab/modules", Some("t1")).unwrap().at(&hub.address);
    let elsewhere = Repo::new("other/modules", Some("t2")).unwrap().at(&hub.address);
    for r in [&repo, &elsewhere] {
        r.mark(Role::Modules).unwrap();
    }
    let library = tempfile::tempdir().unwrap();
    let (yaml, wasm) = files("thing", 1);
    save(&repo, &[("plugins/thing/plugin.yaml", &yaml), ("plugins/thing/analysis.wasm", wasm)], "thing");
    plugin::install_from(library.path(), &repo, "plugins/thing", None, "2026-12-24").unwrap();
    plugin::install_carried(library.path(), "bca", "2026-12-24").unwrap();
    let installed = Plugins::load(library.path());

    // The other repository is asked about nothing: neither analysis is pinned to it.
    let (newer, problems) = plugin::look_for_newer(&installed, &elsewhere);
    assert_eq!((newer, problems), (vec![], vec![]));
    assert!(hub.log().iter().all(|l| !l.contains("other")), "it wasn't even asked: {:?}", hub.log());
}

/// A build whose analyses were not committed says so, rather than naming a commit the module doesn't match.
#[test]
fn a_build_with_uncommitted_analyses_says_so() {
    let library = tempfile::tempdir().unwrap();
    let put = plugin::install_carried(library.path(), "qpcr", "2026-12-24").unwrap();
    let pin = put.pin.unwrap();
    assert_eq!(pin.changed, plugin::BUILT_CHANGED);
    // Either way it says which it is, and never quietly claims a commit it isn't.
    let said = pin.in_short();
    match (plugin::BUILT_AT.is_empty(), pin.changed) {
        (true, _) => assert!(said.contains("outside a git working copy"), "{said}"),
        (_, true) => assert!(said.contains("with changes"), "{said}"),
        _ => assert!(said.contains(&pin.short()) && !said.contains("changes"), "{said}"),
    }
}
