//! Against a real PostgreSQL. Set LABTRACK_PG to its URL to run these; without it they are skipped,
//! so a laptop with no server still gets a green build.

use chrono::{Duration, Utc};
use labtrack_core::event::{Action, Event};
use labtrack_core::library::Library;
use labtrack_core::make::{self, Entry, NewVessel, Start};
use labtrack_core::store::Store;
use labtrack_server::admin;
use labtrack_server::{Server, Worker};
use serde_json::json;
use uuid::Uuid;

fn base() -> Option<String> {
    std::env::var("LABTRACK_PG").ok().filter(|s| !s.is_empty())
}
/// The same connection, signed in as somebody else. Each person is a role of their own, because the
/// role is where the server gets their name from, so this is also how the lab would really be set up.
fn as_user(base: &str, who: &str) -> String {
    let mut parts: Vec<String> = base.split_whitespace().map(str::to_string).collect();
    match parts.iter_mut().find(|p| p.starts_with("user=")) {
        Some(p) => *p = format!("user={who}"),
        None => parts.push(format!("user={who}")),
    }
    parts.join(" ")
}
/// Each test works on graphs of its own, so they can share one database.
fn open_as(who: &str, computer: &str) -> Option<Server> {
    let base = base()?;
    let mut lab = Server::open(&base, "setting-up").expect("the server is there");
    // Already there is not a failure: the tests run at the same time and all want the same people.
    let _ = lab.run(&format!("CREATE ROLE {who} LOGIN SUPERUSER"));
    Some(Server::open(&as_user(&base, who), computer).expect("signing in as that person"))
}
fn entry(track: Uuid, by: &str) -> Event {
    Event {
        id: Uuid::now_v7(),
        track,
        date: Utc::now().date_naive(),
        at: None,
        by: by.into(),
        by_name: String::new(),
        note: String::new(),
        recorded: Utc::now(),
        origin: Uuid::now_v7(),
        plan: None,
        action: Action::Reopened,
    }
}
fn soon() -> chrono::DateTime<chrono::FixedOffset> {
    (Utc::now() + Duration::hours(1)).fixed_offset()
}

#[test]
fn what_is_written_under_a_lease_reads_back_the_same() {
    let Some(mut s) = open_as("sb", "bench-1") else { return };
    let track = Uuid::now_v7();
    s.take(track, soon()).unwrap();
    let written = vec![entry(track, "SB"), entry(track, "SB")];
    s.append(&written).unwrap();
    let read = s.events(track).unwrap();
    assert_eq!(read.len(), 2);
    assert_eq!(read.iter().map(|e| e.id).collect::<Vec<_>>(), written.iter().map(|e| e.id).collect::<Vec<_>>());
    assert_eq!(read[0].by, "SB");
    assert!(s.tracks().unwrap().contains(&track));
}

#[test]
fn the_database_itself_refuses_a_write_without_the_lease() {
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let Some(mut ld) = open_as("ld", "hood-2") else { return };
    let track = Uuid::now_v7();
    sb.take(track, soon()).unwrap();

    // LD has no lease on it, so LD cannot write, however LD asks.
    let e = ld.append(&[entry(track, "LD")]).unwrap_err().to_string();
    assert!(e.contains("isn't checked out to you"), "{e}");
    assert!(ld.events(track).unwrap().is_empty(), "and nothing of LD's got in");

    // Reading it is free: a lease is about writing.
    sb.append(&[entry(track, "SB")]).unwrap();
    assert_eq!(ld.events(track).unwrap().len(), 1, "LD sees SB's work without holding anything");
}

#[test]
fn two_people_cannot_hold_the_same_experiment() {
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let Some(mut ld) = open_as("ld", "hood-2") else { return };
    let track = Uuid::now_v7();
    sb.take(track, soon()).unwrap();
    let e = ld.take(track, soon()).unwrap_err().to_string();
    assert!(e.contains("sb has this experiment checked out"), "{e}");

    // Giving it back lets the next person have it.
    sb.release(track).unwrap();
    let held = ld.take(track, soon()).unwrap();
    assert_eq!((held.holder.as_str(), held.computer.as_str()), ("ld", "hood-2"));
}

#[test]
fn a_lease_that_has_run_out_holds_nothing() {
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let Some(mut ld) = open_as("ld", "hood-2") else { return };
    let track = Uuid::now_v7();
    sb.take(track, (Utc::now() - Duration::minutes(1)).fixed_offset()).unwrap();

    // SB's lease has lapsed, so SB cannot write either: run out is run out, even for the holder.
    let e = sb.append(&[entry(track, "SB")]).unwrap_err().to_string();
    assert!(e.contains("isn't checked out to you"), "{e}");
    ld.take(track, soon()).expect("a lapsed experiment is free to take");
    ld.append(&[entry(track, "LD")]).unwrap();
}

#[test]
fn renewing_keeps_the_lease_rather_than_starting_it_again() {
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let track = Uuid::now_v7();
    let first = sb.take(track, (Utc::now() + Duration::minutes(10)).fixed_offset()).unwrap();
    let again = sb.take(track, soon()).unwrap();
    assert_eq!(again.taken, first.taken, "it is the same checkout, still running");
    assert!(again.until > first.until, "and it now lasts longer");
}

#[test]
fn an_administrator_can_take_an_experiment_from_someone() {
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let Some(mut admin) = open_as("adm", "server") else { return };
    let track = Uuid::now_v7();
    sb.take(track, soon()).unwrap();
    let taken = admin.take_over(track, soon()).unwrap();
    assert_eq!(taken.holder, "adm");
    // And now SB cannot write, which is exactly the cost the design says it has.
    let e = sb.append(&[entry(track, "SB")]).unwrap_err().to_string();
    assert!(e.contains("isn't checked out to you"), "{e}");
}

#[test]
fn an_entry_the_server_already_has_is_not_a_failure() {
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let track = Uuid::now_v7();
    sb.take(track, soon()).unwrap();
    let one = entry(track, "SB");
    sb.append(std::slice::from_ref(&one)).unwrap();
    sb.append(std::slice::from_ref(&one)).expect("a laptop catching up may send what is already there");
    assert_eq!(sb.events(track).unwrap().len(), 1, "and it is not written twice");
}

#[test]
fn entries_cannot_be_changed_or_deleted() {
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let track = Uuid::now_v7();
    sb.take(track, soon()).unwrap();
    sb.append(&[entry(track, "SB")]).unwrap();
    for sql in ["UPDATE events SET by = 'XX'", "DELETE FROM events"] {
        let e = sb.run(&format!("{sql} WHERE track = '{track}'")).unwrap_err().to_string();
        assert!(e.contains("never changed or deleted"), "{sql}: {e}");
    }
    assert_eq!(sb.events(track).unwrap().len(), 1);
}

#[test]
fn the_pins_travel_with_the_graph() {
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let track = Uuid::now_v7();
    sb.pin(track, "qpcr", "abc123").unwrap();
    sb.pin(track, "core", "def456").unwrap();
    sb.pin(track, "qpcr", "zzz999").unwrap();
    assert_eq!(sb.pins(track).unwrap(), [("core".to_string(), "def456".to_string()), ("qpcr".to_string(), "abc123".to_string())]);
}

#[test]
fn the_lease_holds_against_raw_sql_too() {
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let Some(mut ld) = open_as("ld", "hood-2") else { return };
    let track = Uuid::now_v7();
    sb.take(track, soon()).unwrap();

    // Straight at the table, going around append() entirely: the database still says no.
    let raw = |e: &Event| {
        let body = serde_json::to_string(e).unwrap();
        format!(
            "INSERT INTO events (id, track, date, by, recorded, origin, body)
             VALUES ('{}', '{}', now(), '{}', now(), '{}', $json${body}$json$::jsonb)",
            e.id, e.track, e.by, e.origin
        )
    };
    let theirs = entry(track, "LD");
    let e = ld.run(&raw(&theirs)).unwrap_err().to_string();
    assert!(e.contains("not checked out to you"), "{e}");
    assert!(sb.events(track).unwrap().is_empty(), "and nothing got in");

    // The holder's own raw write is allowed, because the connection says who it is.
    let mine = entry(track, "SB");
    sb.run(&raw(&mine)).expect("the holder may write");
    assert_eq!(sb.events(track).unwrap().iter().map(|e| e.id).collect::<Vec<_>>(), [mine.id]);
}

/// These tests skip themselves without a server, which is right for a laptop and for the Windows
/// and macOS runners — and would also quietly hide the whole suite if the Linux runner ever stopped
/// offering one. A skipped test and a passing test look alike in a log, so this one says the
/// difference out loud.
#[test]
fn linux_ci_really_has_a_server_to_test_against() {
    if std::env::var("CI").is_ok() && cfg!(target_os = "linux") {
        assert!(base().is_some(), "Linux CI is meant to start a PostgreSQL, but LABTRACK_PG was empty, so every server test skipped");
    }
}

/// The TLS the URL asked for is the TLS that happened. Run the suite against a hosted database and
/// this says so; run it against a socket with sslmode=disable and it says that instead. Either way
/// nobody has to take the connection's word for it.
#[test]
fn the_connection_is_encrypted_unless_it_was_told_not_to_be() {
    let Some(base) = base() else { return };
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let wanted = !base.contains("sslmode=disable");
    assert_eq!(sb.encrypted().unwrap(), wanted, "asked for TLS: {wanted}");
}

/// A pooler that works a transaction at a time gives it whichever connection is free, so anything
/// the connection was told at sign-in may be gone. Writing has to work anyway, because the hosted
/// pooled endpoints are exactly that, and a lab will reach for one the day it has six laptops.
#[test]
fn writing_works_even_when_the_connection_has_forgotten_which_computer_it_is() {
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let track = Uuid::now_v7();
    sb.take(track, soon()).unwrap();
    sb.run("SELECT set_config('labtrack.computer', '', false)").unwrap();
    sb.append(&[entry(track, "sb")]).expect("the transaction says which computer it is");
    assert_eq!(sb.events(track).unwrap().len(), 1);
}

/// A laptop closed on the bench and opened at a desk comes back to a connection the server let go
/// hours ago. Killing it from another connection is what that looks like from in here.
#[test]
fn a_connection_that_went_away_is_opened_again() {
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let Some(mut adm) = open_as("adm", "server") else { return };
    let track = Uuid::now_v7();
    sb.take(track, soon()).unwrap();
    sb.append(&[entry(track, "sb")]).unwrap();

    // This connection and no other. Killing everything signed in as sb, which is what this did
    // at first, also kills the connections of every other test signed in as sb: harmless while
    // two tests run at once, and a reliable failure on a machine with enough cores to run six.
    let this_one: i32 = sb.one("SELECT pg_backend_pid()").unwrap();
    let killed: bool = adm.one(&format!("SELECT pg_terminate_backend({this_one})")).unwrap();
    assert!(killed, "the connection has to actually be killed, or the rest of this proves nothing");

    // Nothing about the lid being shut should reach the person who opens it.
    assert_eq!(sb.events(track).unwrap().len(), 1, "reading opened another connection");
    sb.append(&[entry(track, "sb")]).expect("and so did writing");
    assert_eq!(sb.events(track).unwrap().len(), 2);
    // The lease is a row on the server, not something the connection was holding, so it survived.
    assert_eq!(sb.lease(track).unwrap().unwrap().holder, "sb");
}

/// The window draws on one thread. Work handed to the server must not stop it.
#[test]
fn work_goes_to_a_thread_of_its_own_and_the_caller_carries_on() {
    let Some(base) = base() else { return };
    let Some(_) = open_as("sb", "making-sure-the-role-is-there") else { return };
    let worker = Worker::start(&as_user(&base, "sb"), "bench-1").expect("a worker");
    let track = Uuid::now_v7();
    worker.go(move |s| s.take(track, soon())).recv().unwrap().unwrap();

    let slow = worker.go(|s| s.run("SELECT pg_sleep(1)"));
    let watch = std::time::Instant::now();
    assert!(slow.try_recv().is_err(), "it cannot have finished already");
    assert!(watch.elapsed() < std::time::Duration::from_millis(100), "and we were not kept waiting for it");

    slow.recv().unwrap().unwrap();
    assert!(watch.elapsed() >= std::time::Duration::from_secs(1), "the work did happen, on the other thread");
}

/// The whole way through: a store on a laptop, a real server, and the write-ahead log between them.
#[test]
fn a_store_writes_through_to_the_server_and_keeps_nothing_owed() {
    let Some(base) = base() else { return };
    let Some(_) = open_as("sb", "setting-up") else { return };
    let Some(_) = open_as("ld", "setting-up") else { return };
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(&tmp.path().join("lab.db")).unwrap();
    let lib = Library::built_in();

    // The graph has to be checked out before anything can be written to it.
    let server = Server::open(&as_user(&base, "sb"), "bench-1").unwrap();
    store.serves(Some(Box::new(server)));

    let about = [("cell_line".to_string(), json!({"value": "H9"}).as_object().unwrap().clone())].into();
    let flask = NewVessel { vessel: "flask_t75".into(), count: Some(1), ..Default::default() };
    let start = Start { kind: "culture".into(), name: "Written through".into(), day: None, about, vessels: vec![flask] };
    // Now, not a time of day: a fixed one is in the future wherever the clock has not reached it.
    let at = Entry { at: chrono::Local::now().fixed_offset(), by: "SB".into(), ..Default::default() };

    // Starting it checks it out, because there was nothing to check out before.
    let made = make::start(&mut store, &lib, at.clone(), start).unwrap();
    assert!(store.waiting().unwrap().is_empty(), "nothing is owed: the server took it as it went");

    let mut watching = Server::open(&as_user(&base, "ld"), "hood-2").unwrap();
    assert_eq!(watching.lease(made).unwrap().unwrap().holder, "sb", "whoever started it holds it");
    assert_eq!(watching.events(made).unwrap().len(), store.track(made).unwrap().events.len(), "both hold the same entries");

    // Somebody else now holds it, and what they refuse is not written down here either.
    watching.take_over(made, soon()).unwrap();
    let note = Entry { note: "Looked at it".into(), ..at };
    let refused = make::other(&mut store, made, note, Action::Noted { targets: vec![] }).unwrap_err().to_string();
    assert!(refused.contains("checked out"), "{refused}");
    assert!(store.waiting().unwrap().is_empty(), "a refusal leaves nothing owed");
}

/// A lease must not lapse under the person doing the work, and a long step must not be measured
/// by a short step's clock.
#[test]
fn working_on_a_graph_holds_it_for_as_long_as_the_step_takes() {
    let Some(base) = base() else { return };
    let Some(_) = open_as("sb", "setting-up") else { return };
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(&tmp.path().join("lab.db")).unwrap();
    let lib = Library::built_in();
    store.serves(Some(Box::new(Server::open(&as_user(&base, "sb"), "bench-1").unwrap())));

    let about = [("cell_line".to_string(), json!({"value": "H9"}).as_object().unwrap().clone())].into();
    let flask = NewVessel { vessel: "flask_t75".into(), count: Some(1), ..Default::default() };
    let at = Entry { at: chrono::Local::now().fixed_offset(), by: "SB".into(), ..Default::default() };
    let start = Start { kind: "culture".into(), name: "Held".into(), day: None, about, vessels: vec![flask] };
    let made = make::start(&mut store, &lib, at, start).unwrap();

    let mut watching = Server::open(&as_user(&base, "ld"), "hood-2").unwrap();
    let first = watching.lease(made).unwrap().unwrap().until;

    // Somebody counting a plate by eye writes nothing for an hour; holding it says they are there.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    store.hold(made, "imaging").unwrap();
    let longer = watching.lease(made).unwrap().unwrap().until;
    assert!(longer > first, "the lease was pushed back: {first} then {longer}");

    // And a step that takes an afternoon is given one, rather than the ordinary half hour.
    let held_for = longer - store.now().fixed_offset();
    assert!(held_for.num_minutes() > 200, "imaging holds it for hours, not minutes: {held_for}");
}

/// What the window shows above a graph: who has it, asked through the store.
#[test]
fn the_store_can_say_who_holds_a_graph() {
    let Some(base) = base() else { return };
    let Some(_) = open_as("sb", "setting-up") else { return };
    let tmp = tempfile::tempdir().unwrap();
    let mut store = Store::open(&tmp.path().join("lab.db")).unwrap();
    let lib = Library::built_in();
    store.serves(Some(Box::new(Server::open(&as_user(&base, "sb"), "bench-1").unwrap())));

    let about = [("cell_line".to_string(), json!({"value": "H9"}).as_object().unwrap().clone())].into();
    let flask = NewVessel { vessel: "flask_t75".into(), count: Some(1), ..Default::default() };
    let at = Entry { at: chrono::Local::now().fixed_offset(), by: "SB".into(), ..Default::default() };
    let start = Start { kind: "culture".into(), name: "Whose".into(), day: None, about, vessels: vec![flask] };
    let made = make::start(&mut store, &lib, at, start).unwrap();

    let held = store.held_by(made).expect("somebody holds a graph that was just started here");
    assert_eq!((held.holder.as_str(), held.computer.as_str()), ("sb", "bench-1"));
    assert!(held.live(store.now().fixed_offset()), "and it has not lapsed already");
}

/// The second person in a lab can use the tables the first person built.
///
/// PostgreSQL gives a table to whoever created it and to nobody else, so without this the second
/// labtrack in a lab meets "permission denied for table events" and no explanation. This is the
/// whole thing as a lab meets it: a database owned by the lab's group, two people in that group,
/// one of them opens labtrack first and builds the tables, then the other goes to work.
#[test]
fn the_tables_belong_to_the_lab_not_to_whoever_opened_it_first() {
    let Some(base) = base() else { return };
    let Some(mut boss) = open_as("sb", "setting-up") else { return };
    if !boss.one::<bool>("SELECT usesuper FROM pg_user WHERE usename = current_user").unwrap() {
        return; // Making a database needs a superuser, which a lab's own people are not.
    }
    for sql in [
        "DROP DATABASE IF EXISTS labtrack_sharing",
        "DROP ROLE IF EXISTS lab_two",
        "DROP ROLE IF EXISTS lab_one",
        "DROP ROLE IF EXISTS a_lab_of_its_own",
        "CREATE ROLE a_lab_of_its_own NOLOGIN",
        "CREATE ROLE lab_one LOGIN IN ROLE a_lab_of_its_own",
        "CREATE ROLE lab_two LOGIN IN ROLE a_lab_of_its_own",
        "CREATE DATABASE labtrack_sharing OWNER a_lab_of_its_own",
    ] {
        boss.outside_a_transaction(sql).unwrap_or_else(|e| panic!("setting up the lab: {sql}: {e}"));
    }
    let theirs = |who: &str| {
        let url = as_user(&base, who);
        url.split_whitespace()
            .map(|bit| if bit.starts_with("dbname=") { "dbname=labtrack_sharing".to_string() } else { bit.to_string() })
            .collect::<Vec<_>>()
            .join(" ")
    };

    let first = Server::open(&theirs("lab_one"), "bench-1").map(|_| ());
    let second = Server::open(&theirs("lab_two"), "bench-2");
    let read = second.and_then(|mut s| s.one::<i64>("SELECT count(*) FROM events"));

    // Tidy up before asserting, so a failure does not leave roles behind for the next run.
    for sql in [
        "DROP DATABASE IF EXISTS labtrack_sharing",
        "DROP ROLE IF EXISTS lab_two",
        "DROP ROLE IF EXISTS lab_one",
        "DROP ROLE IF EXISTS a_lab_of_its_own",
    ] {
        let _ = boss.outside_a_transaction(sql);
    }
    first.expect("the first person in the lab can open a database the lab owns");
    assert_eq!(read.expect("the second person can read the events the first person's labtrack built"), 0);
}

/// The whole of setting a lab up, from nothing, as an administrator who is not a superuser.
///
/// This is what `labtrack server set-up` does, and the point of it is the ownership: no person
/// owns the lab's tables, so the day the person who set it up leaves is an ordinary day.
#[test]
fn a_lab_can_be_set_up_and_people_added_and_taken_out() {
    let Some(base) = base() else { return };
    let Some(mut boss) = open_as("sb", "setting-up") else { return };
    if !boss.one::<bool>("SELECT usesuper FROM pg_user WHERE usename = current_user").unwrap() {
        return; // Making a database needs a superuser, which a lab's own people are not.
    }
    // An administrator shaped like a managed provider's: may make databases and roles, is not a
    // superuser. Setting up as a superuser hides a missing GRANT that every real lab would meet.
    let tidy = [
        "DROP DATABASE IF EXISTS labtrack_setup_test",
        "DROP ROLE IF EXISTS pat",
        "DROP ROLE IF EXISTS a_test_lab",
        "DROP ROLE IF EXISTS an_admin",
    ];
    for sql in tidy {
        let _ = boss.outside_a_transaction(sql);
    }
    boss.outside_a_transaction("CREATE ROLE an_admin LOGIN CREATEDB CREATEROLE").unwrap();

    let as_admin = as_user(&base, "an_admin");
    let made = admin::set_up(&as_admin, "a_test_lab", "labtrack_setup_test");
    let out = made.and_then(|made| {
        admin::add_user(&as_admin, "pat", &made.lab, &admin::a_password())?;
        Ok(made)
    });

    // What a lab actually depends on, read back as the administrator.
    let answers = out.as_ref().ok().map(|_| {
        let inside = admin::with_database(&as_admin, "labtrack_setup_test");
        let mut inside = Server::open(&inside, "checking").expect("the new database can be opened");
        let owners: String = inside.one("SELECT string_agg(DISTINCT tableowner, ',') FROM pg_tables WHERE schemaname = 'public'").unwrap();
        let can: bool = inside.one("SELECT has_table_privilege('pat', 'events', 'INSERT')").unwrap();
        (owners, can)
    });

    let gone = out.as_ref().ok().map(|made| admin::remove_user(&as_admin, "pat", &made.lab, &made.database, false));
    let still_there: Option<bool> =
        gone.as_ref().map(|_| boss.one::<bool>("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'pat')").unwrap());

    for sql in tidy {
        let _ = boss.outside_a_transaction(sql);
    }

    out.expect("a lab can be set up by an administrator who is not a superuser");
    let (owners, can) = answers.expect("the lab's tables can be looked at");
    assert_eq!(owners, "a_test_lab", "every table belongs to the lab and none to a person");
    assert!(can, "somebody added to the lab may write entries");
    gone.unwrap().expect("and can be taken out again");
    assert_eq!(still_there, Some(false), "the role is gone");
}

/// A later version's migration still leaves the lab owning its tables.
///
/// The first person to open a new labtrack is the one whose connection runs that version's
/// migration, and PostgreSQL gives what it creates to whoever created it. Without care that person
/// becomes the owner of whatever the new version added and nobody else in the lab can read it —
/// which is the very thing setting up as the lab was meant to prevent, returning by the back door.
/// Proven the only way that means anything: wipe a lab's schema and let an ordinary member, who is
/// nobody special, open labtrack and build it again.
#[test]
fn a_migration_run_by_an_ordinary_member_still_belongs_to_the_lab() {
    let Some(base) = base() else { return };
    let Some(mut boss) = open_as("sb", "setting-up") else { return };
    if !boss.one::<bool>("SELECT usesuper FROM pg_user WHERE usename = current_user").unwrap() {
        return;
    }
    let tidy = [
        "DROP DATABASE IF EXISTS labtrack_later_test",
        "DROP ROLE IF EXISTS kim",
        "DROP ROLE IF EXISTS a_later_lab",
        "DROP ROLE IF EXISTS a_later_admin",
    ];
    for sql in tidy {
        let _ = boss.outside_a_transaction(sql);
    }
    boss.outside_a_transaction("CREATE ROLE a_later_admin LOGIN CREATEDB CREATEROLE").unwrap();
    let as_admin = as_user(&base, "a_later_admin");

    let out = admin::set_up(&as_admin, "a_later_lab", "labtrack_later_test").and_then(|made| {
        admin::add_user(&as_admin, "kim", &made.lab, &admin::a_password())?;
        Ok(made)
    });
    let answers = out.as_ref().ok().map(|_| {
        let inside = admin::with_database(&as_admin, "labtrack_later_test");
        // Wipe it, as the lab, so that opening labtrack has the whole migration to run again.
        let mut as_lab = Server::open(&inside, "wiping").unwrap();
        // Whatever is actually there, rather than a list written by hand: a list drifts the day
        // somebody adds a table, and then this test fails for a reason that has nothing to do with
        // what it is checking.
        as_lab
            .outside_a_transaction(
                "SET ROLE a_later_lab;
                 DO $$
                 DECLARE r record;
                 BEGIN
                     FOR r IN SELECT tablename FROM pg_tables WHERE schemaname = 'public' LOOP
                         EXECUTE 'DROP TABLE IF EXISTS public.' || quote_ident(r.tablename) || ' CASCADE';
                     END LOOP;
                     FOR r IN SELECT p.proname, pg_get_function_identity_arguments(p.oid) AS args
                              FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
                              WHERE n.nspname = 'public' LOOP
                         EXECUTE 'DROP FUNCTION IF EXISTS public.' || quote_ident(r.proname) || '(' || r.args || ') CASCADE';
                     END LOOP;
                 END $$;",
            )
            .unwrap();
        drop(as_lab);

        // Kim is an ordinary member of the lab, and it is Kim's labtrack that rebuilds it.
        let mut kim = Server::open(&admin::with_database(&as_user(&base, "kim"), "labtrack_later_test"), "bench-1")
            .expect("an ordinary member can open a lab whose tables are not built yet");
        let owners: String = kim.one("SELECT string_agg(DISTINCT tableowner, ',') FROM pg_tables WHERE schemaname = 'public'").unwrap();
        // And having built them, Kim is still Kim: the lease is worth nothing if a member can be
        // mistaken for the role the whole lab shares.
        let who: String = kim.one("SELECT current_user::text").unwrap();
        (owners, who, kim.holder.clone())
    });

    for sql in tidy {
        let _ = boss.outside_a_transaction(sql);
    }
    out.expect("the lab can be set up");
    let (owners, who, holder) = answers.expect("the lab can be looked at");
    assert_eq!(owners, "a_later_lab", "a member rebuilt the tables and they still belong to the lab");
    assert_eq!(who, "kim", "and that member is still themselves afterwards, not the lab");
    assert_eq!(holder, "kim", "which is who labtrack thinks is holding things");
}

/// A database somebody made by hand first still ends up belonging to the lab.
///
/// An administrator who has already made `labtrack` in a provider's console owns it, and every
/// table built in it would then be theirs, leaving a lab that only its administrator can use. The
/// first version of this said "the tables belong to the lab" while they belonged to the
/// administrator, which is the kind of reassuring output that costs somebody an afternoon.
#[test]
fn a_database_made_by_hand_is_handed_to_the_lab() {
    let Some(base) = base() else { return };
    let Some(mut boss) = open_as("sb", "setting-up") else { return };
    if !boss.one::<bool>("SELECT usesuper FROM pg_user WHERE usename = current_user").unwrap() {
        return;
    }
    let tidy = ["DROP DATABASE IF EXISTS labtrack_byhand_test", "DROP ROLE IF EXISTS a_byhand_lab", "DROP ROLE IF EXISTS a_byhand_admin"];
    for sql in tidy {
        let _ = boss.outside_a_transaction(sql);
    }
    boss.outside_a_transaction("CREATE ROLE a_byhand_admin LOGIN CREATEDB CREATEROLE").unwrap();
    let as_admin = as_user(&base, "a_byhand_admin");

    // It exists already and belongs to the administrator, as it would had they made it in a
    // provider's console. Made here by the superuser, so that the test's own connections are not
    // part of what is being checked.
    boss.outside_a_transaction("CREATE DATABASE labtrack_byhand_test OWNER a_byhand_admin").unwrap();
    let out = admin::set_up(&as_admin, "a_byhand_lab", "labtrack_byhand_test");

    for sql in tidy {
        let _ = boss.outside_a_transaction(sql);
    }
    let made = out.expect("setting up on a database that already exists");
    assert!(made.database_was_there, "it was there before set-up ran");
    assert!(made.database_handed_over, "and it had to be handed to the lab");
    assert_eq!(made.tables_belong_to, "a_byhand_lab", "so the tables belong to the lab, not the administrator");
}

/// What one person sets as the lab's default, another person's labtrack picks up.
///
/// The point of putting these on the server rather than in each laptop's settings: one lab has one
/// microscope, and nobody should type its name into every form on every machine.
#[test]
fn what_the_lab_fills_in_reaches_everybody() {
    let Some(base) = base() else { return };
    let Some(mut sb) = open_as("sb", "bench-1") else { return };
    let Some(mut ld) = open_as("ld", "bench-2") else { return };

    sb.set_default("imaging.microscope", "Zeiss LSM 980").unwrap();
    sb.set_default("qpcr_run.instrument", "QuantStudio 5").unwrap();
    let theirs = ld.defaults().unwrap();
    assert_eq!(theirs.get("imaging.microscope").map(String::as_str), Some("Zeiss LSM 980"));
    assert_eq!(theirs.get("qpcr_run.instrument").map(String::as_str), Some("QuantStudio 5"));

    // Changed by somebody else, and it is the new answer rather than a second one.
    ld.set_default("imaging.microscope", "Leica SP8").unwrap();
    let after = sb.defaults().unwrap();
    assert_eq!(after.get("imaging.microscope").map(String::as_str), Some("Leica SP8"));
    assert_eq!(after.len(), theirs.len(), "changed, not added to");

    // Who set it is the role that was signed in, not anything the client said it was.
    let who: String = sb.one("SELECT set_by FROM defaults WHERE key = 'imaging.microscope'").unwrap();
    assert_eq!(who, "ld", "signed by whoever actually set it");

    sb.forget_default("imaging.microscope").unwrap();
    sb.forget_default("qpcr_run.instrument").unwrap();
    assert!(!ld.defaults().unwrap().contains_key("imaging.microscope"), "and one can be taken away again");
    let _ = base;
}
