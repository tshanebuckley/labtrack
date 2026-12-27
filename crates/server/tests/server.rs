//! Against a real PostgreSQL. Set LABTRACK_PG to its URL to run these; without it they are skipped,
//! so a laptop with no server still gets a green build.

use chrono::{Duration, Utc};
use labtrack_core::event::{Action, Event};
use labtrack_server::Server;
use uuid::Uuid;

fn url() -> Option<String> {
    std::env::var("LABTRACK_PG").ok().filter(|s| !s.is_empty())
}
/// Each test works on graphs of its own, so they can share one database.
fn open(holder: &str, computer: &str) -> Option<Server> {
    Some(Server::open(&url()?, holder, computer).expect("the server is there"))
}
fn entry(track: Uuid, by: &str) -> Event {
    Event {
        id: Uuid::now_v7(),
        track,
        date: Utc::now().date_naive(),
        at: None,
        by: by.into(),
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
    let Some(mut s) = open("SB", "bench-1") else { return };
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
    let Some(mut sb) = open("SB", "bench-1") else { return };
    let Some(mut ld) = open("LD", "hood-2") else { return };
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
    let Some(mut sb) = open("SB", "bench-1") else { return };
    let Some(mut ld) = open("LD", "hood-2") else { return };
    let track = Uuid::now_v7();
    sb.take(track, soon()).unwrap();
    let e = ld.take(track, soon()).unwrap_err().to_string();
    assert!(e.contains("SB has this experiment checked out"), "{e}");

    // Giving it back lets the next person have it.
    sb.release(track).unwrap();
    let held = ld.take(track, soon()).unwrap();
    assert_eq!((held.holder.as_str(), held.computer.as_str()), ("LD", "hood-2"));
}

#[test]
fn a_lease_that_has_run_out_holds_nothing() {
    let Some(mut sb) = open("SB", "bench-1") else { return };
    let Some(mut ld) = open("LD", "hood-2") else { return };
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
    let Some(mut sb) = open("SB", "bench-1") else { return };
    let track = Uuid::now_v7();
    let first = sb.take(track, (Utc::now() + Duration::minutes(10)).fixed_offset()).unwrap();
    let again = sb.take(track, soon()).unwrap();
    assert_eq!(again.taken, first.taken, "it is the same checkout, still running");
    assert!(again.until > first.until, "and it now lasts longer");
}

#[test]
fn an_administrator_can_take_an_experiment_from_someone() {
    let Some(mut sb) = open("SB", "bench-1") else { return };
    let Some(mut admin) = open("ADM", "server") else { return };
    let track = Uuid::now_v7();
    sb.take(track, soon()).unwrap();
    let taken = admin.take_over(track, soon()).unwrap();
    assert_eq!(taken.holder, "ADM");
    // And now SB cannot write, which is exactly the cost the design says it has.
    let e = sb.append(&[entry(track, "SB")]).unwrap_err().to_string();
    assert!(e.contains("isn't checked out to you"), "{e}");
}

#[test]
fn an_entry_the_server_already_has_is_not_a_failure() {
    let Some(mut sb) = open("SB", "bench-1") else { return };
    let track = Uuid::now_v7();
    sb.take(track, soon()).unwrap();
    let one = entry(track, "SB");
    sb.append(std::slice::from_ref(&one)).unwrap();
    sb.append(std::slice::from_ref(&one)).expect("a laptop catching up may send what is already there");
    assert_eq!(sb.events(track).unwrap().len(), 1, "and it is not written twice");
}

#[test]
fn entries_cannot_be_changed_or_deleted() {
    let Some(mut sb) = open("SB", "bench-1") else { return };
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
    let Some(mut sb) = open("SB", "bench-1") else { return };
    let track = Uuid::now_v7();
    sb.pin(track, "qpcr", "abc123").unwrap();
    sb.pin(track, "core", "def456").unwrap();
    sb.pin(track, "qpcr", "zzz999").unwrap();
    assert_eq!(sb.pins(track).unwrap(), [("core".to_string(), "def456".to_string()), ("qpcr".to_string(), "abc123".to_string())]);
}

#[test]
fn the_lease_holds_against_raw_sql_too() {
    let Some(mut sb) = open("SB", "bench-1") else { return };
    let Some(mut ld) = open("LD", "hood-2") else { return };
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
        assert!(url().is_some(), "Linux CI is meant to start a PostgreSQL, but LABTRACK_PG was empty, so every server test skipped");
    }
}
