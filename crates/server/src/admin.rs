//! Setting a lab up, and the handful of things an administrator does afterwards.
//!
//! None of this is needed to use labtrack. It exists so that nobody has to paste SQL they have not
//! read into a database they cannot afford to break.
//!
//! Two rules run through it. Names that reach SQL are checked here and quoted by PostgreSQL
//! itself, through `format('%I')`, rather than by escaping code of mine. And nothing a person
//! wrote is ever interpolated into a statement: a password goes through `format('%L')` the same
//! way, so there is no quoting of mine to get wrong.

use crate::{Error, Result, Server, bad, connect};

/// The lab's own role: it owns the database and everyone is a member of it. Nobody logs in as it.
pub const LAB: &str = "a_whole_lab";

/// What setting up found or made.
pub struct SetUp {
    pub lab: String,
    pub database: String,
    pub lab_was_there: bool,
    pub database_was_there: bool,
    /// Whether a database that already existed had to be handed to the lab.
    pub database_handed_over: bool,
    /// Who owns the tables, read back from the database rather than assumed. Saying they belong to
    /// the lab when they do not is worse than saying nothing: it is the one thing being checked.
    pub tables_belong_to: String,
    /// Who the administrator turned out to be, for telling them what they just did and as what.
    pub as_whom: String,
}

/// What removing somebody did.
pub struct Removed {
    pub who: String,
    /// Experiments they were still holding, which are now free for the rest of the lab.
    pub let_go: u64,
    /// Whether the role is gone, as against still there but unable to sign in.
    pub dropped: bool,
}

/// Set a lab up: the lab's role, a database it owns, and the tables inside it.
///
/// The tables are built while acting as the lab, so they belong to the lab from the first minute.
/// The alternative — letting the first person's labtrack build them on its first connection — makes
/// that person the owner of the lab's data, and the day they leave is the day it matters.
pub fn set_up(url: &str, lab: &str, database: &str) -> Result<SetUp> {
    let lab = a_name(lab, "the lab's role")?;
    let database = a_name(database, "the database")?;
    let mut db = connect(url)?;
    let as_whom: String = db.query_one("SELECT current_user::text", &[]).map_err(bad)?.get(0);

    let lab_was_there = there(&mut db, "SELECT 1 FROM pg_roles WHERE rolname = $1", &lab)?;
    if !lab_was_there {
        run(&mut db, "CREATE ROLE %I NOLOGIN", &[&lab])?;
    }
    // Without this, handing the database to the lab is refused with "must be able to SET ROLE".
    // PostgreSQL 16 makes whoever creates a role its administrator but does not let them act as
    // it, and giving a database away means acting as the role receiving it. A superuser is exempt,
    // which is exactly why this is easy to miss: it only fails on the managed providers, where the
    // administrator role is not a superuser.
    run(&mut db, "GRANT %I TO CURRENT_USER", &[&lab])?;

    let database_was_there = there(&mut db, "SELECT 1 FROM pg_database WHERE datname = $1", &database)?;
    if !database_was_there {
        // CREATE DATABASE cannot run inside a transaction, so this goes straight out.
        run(&mut db, "CREATE DATABASE %I OWNER %I", &[&database, &lab])?;
    }

    // A database that was made by hand — in a provider's console, say — belongs to whoever made it,
    // and then every table built in it would belong to them too and nobody else in the lab could
    // read a row. Quietly building a lab only its administrator can use is the worst of the
    // options, so it is put right here, or said plainly.
    let owner: String =
        db.query_one("SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname = $1", &[&database]).map_err(bad)?.get(0);
    let database_handed_over = owner != lab;
    if database_handed_over {
        run(&mut db, "ALTER DATABASE %I OWNER TO %I", &[&database, &lab]).map_err(|e| {
            Error::Rule(format!(
                "{database} belongs to {owner}, and it has to belong to {lab} or only {owner} could use it. \
                 Handing it over was refused ({e}). An administrator can do it with: \
                 ALTER DATABASE {database} OWNER TO {lab}"
            ))
        })?;
    }

    // Now into the database itself to build the tables, which happens as whoever owns it.
    let mut inside = Server::open(&with_database(url, &database), "set-up")?;
    let tables_belong_to: String =
        inside.one("SELECT coalesce((SELECT tableowner FROM pg_tables WHERE tablename = 'events'), '?')").unwrap_or_else(|_| "?".into());

    Ok(SetUp { lab, database, lab_was_there, database_was_there, database_handed_over, tables_belong_to, as_whom })
}

/// Add somebody to the lab. The password is the caller's to generate or ask for.
///
/// Their name is what the rest of the lab sees on a held experiment, and what signs their entries,
/// so it should be what the lab already calls them.
pub fn add_user(url: &str, who: &str, lab: &str, password: &str) -> Result<()> {
    let who = a_name(who, "the person's name")?;
    let lab = a_name(lab, "the lab's role")?;
    if password.trim().is_empty() {
        return Err(Error::Rule("that password is empty".into()));
    }
    let mut db = connect(url)?;
    if there(&mut db, "SELECT 1 FROM pg_roles WHERE rolname = $1", &who)? {
        return Err(Error::Rule(format!("{who} is already here")));
    }
    if !there(&mut db, "SELECT 1 FROM pg_roles WHERE rolname = $1", &lab)? {
        return Err(Error::Rule(format!("there is no {lab} to join: set the lab up first")));
    }
    run(&mut db, "CREATE ROLE %I LOGIN PASSWORD %L IN ROLE %I", &[&who, &password, &lab])
}

/// Take somebody out of the lab, without touching a word of what they recorded.
///
/// Their entries stay: who wrote one is stored as text, and the events table refuses deletions
/// outright. What does need attention is anything they were still holding when they left, which
/// would otherwise keep the rest of the lab out until it lapsed on its own.
pub fn remove_user(url: &str, who: &str, lab: &str, database: &str, suspend: bool) -> Result<Removed> {
    let who = a_name(who, "the person's name")?;
    let lab = a_name(lab, "the lab's role")?;
    let database = a_name(database, "the database")?;
    // Inside the lab's own database, wherever the administrator's connection happens to point:
    // the leases are there, and so is anything that might still be owned, both being per-database
    // while the role itself is not.
    let mut db = connect(&with_database(url, &database))?;
    if !there(&mut db, "SELECT 1 FROM pg_roles WHERE rolname = $1", &who)? {
        return Err(Error::Rule(format!("there is no {who} here")));
    }
    if suspend {
        run(&mut db, "ALTER ROLE %I NOLOGIN", &[&who])?;
        return Ok(Removed { who, let_go: 0, dropped: false });
    }

    // All of it together. Half a removal — their experiments freed but the role still there, or
    // the reverse — is worse than none, and PostgreSQL is willing to roll every part of this back.
    let mut db = db.transaction().map_err(bad)?;
    let let_go = db.execute("DELETE FROM leases WHERE holder = $1", &[&who]).map_err(bad)?;

    // Where a lab was set up by this tool the lab owns everything and a person owns nothing, so
    // the usual case needs none of what follows. A lab whose tables were instead built by
    // whoever connected first has an owner who might be the person now leaving, and PostgreSQL
    // refuses to drop a role while anything is theirs.
    let owns: bool = db
        .query_one(
            "SELECT EXISTS (
                 SELECT 1 FROM pg_class WHERE relowner = (SELECT oid FROM pg_roles WHERE rolname = $1)
                 UNION ALL
                 SELECT 1 FROM pg_namespace WHERE nspowner = (SELECT oid FROM pg_roles WHERE rolname = $1)
                 UNION ALL
                 SELECT 1 FROM pg_proc WHERE proowner = (SELECT oid FROM pg_roles WHERE rolname = $1)
             )",
            &[&who],
        )
        .map_err(bad)?
        .get(0);
    if owns {
        // Handing their work over means acting as them as well as as the lab, which an
        // administrator who is not a superuser cannot do until it is granted. We may have the
        // right to grant it (PostgreSQL 16 gives that to whoever created the role); where we do
        // not, the reassignment below says so plainly.
        let _ = run(&mut db, "GRANT %I TO CURRENT_USER", &[&who]);
        run(&mut db, "REASSIGN OWNED BY %I TO %I", &[&who, &lab])?;
        let _ = run(&mut db, "DROP OWNED BY %I", &[&who]);
    }
    run(&mut db, "DROP ROLE %I", &[&who])?;
    db.commit().map_err(bad)?;
    Ok(Removed { who, let_go, dropped: true })
}

/// What `pg_dump` is on this machine, and whether it is new enough for the server.
///
/// An older `pg_dump` refuses a newer server outright, which is the right thing for it to do and a
/// confusing thing to meet at the end of a long day, so it is said plainly before anything runs.
pub fn can_back_up(url: &str) -> Result<(u32, u32)> {
    let mut db = connect(url)?;
    let server: String = db.query_one("SHOW server_version", &[]).map_err(bad)?.get(0);
    let server = major(&server).ok_or_else(|| Error::Rule(format!("cannot read the server's version: {server}")))?;
    let out = std::process::Command::new("pg_dump")
        .arg("--version")
        .output()
        .map_err(|e| Error::Rule(format!("pg_dump is not on this machine, or not on the path: {e}")))?;
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    let tool = major(&said).ok_or_else(|| Error::Rule(format!("cannot read pg_dump's version: {said}")))?;
    if tool < server {
        return Err(Error::Rule(format!(
            "pg_dump is version {tool} and the server is {server}; an older pg_dump refuses a newer server, so install PostgreSQL {server}'s client tools"
        )));
    }
    Ok((tool, server))
}

/// Copy the whole database into a file, using PostgreSQL's own `pg_dump`.
///
/// Custom format, because it is compressed and `pg_restore` can take one table out of it without
/// replaying the lot. The event log is append-only, so a backup is worth more here than it usually
/// is: restoring one loses only what happened since, and nothing was overwritten in place.
pub fn back_up(url: &str, to: &std::path::Path) -> Result<u64> {
    can_back_up(url)?;
    // The whole connection, sslrootcert included. labtrack strips that option for itself because
    // the Rust client will not take it, but pg_dump is libpq and libpq invented it: handing it on
    // is the difference between a verified backup and one that cannot connect at all.
    let out = std::process::Command::new("pg_dump")
        .args(["--format=custom", "--no-owner", "--file"])
        .arg(to)
        .arg("--dbname")
        .arg(url)
        .output()
        .map_err(|e| Error::Rule(format!("pg_dump would not run: {e}")))?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        return Err(Error::Rule(format!("pg_dump refused: {}", said.trim())));
    }
    Ok(std::fs::metadata(to)?.len())
}

/// A password nobody has to think of: 128 bits from the system's own source of randomness,
/// in groups, because somebody is going to read it out loud over a bench.
pub fn a_password() -> String {
    let raw = uuid::Uuid::new_v4().simple().to_string();
    raw.as_bytes().chunks(8).map(|c| String::from_utf8_lossy(c).to_string()).collect::<Vec<_>>().join("-")
}

/// Run a statement whose names and values PostgreSQL quotes itself.
///
/// The statement is built by the server from `format`, so `%I` and `%L` do the quoting and nothing
/// written by a person is ever pasted into SQL by this program.
fn run<C: postgres::GenericClient>(db: &mut C, shape: &str, args: &[&(dyn postgres::types::ToSql + Sync)]) -> Result<()> {
    // Cast each one: format() takes "any", so without this PostgreSQL cannot work out the type
    // and refuses with "could not determine data type of parameter $1".
    let holes = (1..=args.len()).map(|n| format!("${n}::text")).collect::<Vec<_>>().join(", ");
    let ask = format!("SELECT format('{shape}', {holes})");
    let sql: String = db.query_one(&ask, args).map_err(bad)?.get(0);
    db.batch_execute(&sql).map_err(bad)
}

fn there<C: postgres::GenericClient>(db: &mut C, sql: &str, name: &str) -> Result<bool> {
    Ok(db.query_opt(sql, &[&name]).map_err(bad)?.is_some())
}

/// Names are checked rather than only quoted, so that a typo is a sentence instead of a role
/// called `sb ` that nobody can see the end of.
fn a_name(name: &str, what: &str) -> Result<String> {
    let ok = !name.is_empty()
        && name.len() <= 63
        && !name.starts_with(|c: char| c.is_ascii_digit())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    match ok {
        true => Ok(name.to_string()),
        false => Err(Error::Rule(format!(
            "{what} should be letters, digits and underscores, up to 63 of them, not starting with a digit: {name:?}"
        ))),
    }
}

/// The same connection, pointed at another database.
///
/// Both shapes are in use: a managed provider hands out a `postgres://` URI, and labtrack's own
/// settings screen builds the keyword form.
pub fn with_database(url: &str, database: &str) -> String {
    if let Some(rest) = url.strip_prefix("postgres://").or_else(|| url.strip_prefix("postgresql://")) {
        let scheme = &url[..url.len() - rest.len()];
        let (before, query) = rest.split_once('?').map_or((rest, None), |(a, b)| (a, Some(b)));
        let authority = before.split('/').next().unwrap_or(before);
        let mut out = format!("{scheme}{authority}/{database}");
        if let Some(q) = query {
            out.push('?');
            out.push_str(q);
        }
        return out;
    }
    let mut parts: Vec<String> = url.split_whitespace().filter(|p| !p.starts_with("dbname=")).map(str::to_string).collect();
    parts.push(format!("dbname={database}"));
    parts.join(" ")
}

/// The major version out of "16.16" or "pg_dump (PostgreSQL) 16.16 (Debian …)".
fn major(said: &str) -> Option<u32> {
    said.split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter(|bit| !bit.is_empty() && bit.contains('.') || bit.parse::<u32>().is_ok())
        .find_map(|bit| bit.split('.').next()?.parse().ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_connection_can_be_pointed_at_another_database() {
        // The keyword form, which labtrack's own settings screen builds.
        assert_eq!(
            with_database("host=db.example port=5432 user=sb dbname=postgres sslmode=require", "labtrack"),
            "host=db.example port=5432 user=sb sslmode=require dbname=labtrack"
        );
        // And with no database named at all.
        assert_eq!(with_database("host=db.example user=sb", "labtrack"), "host=db.example user=sb dbname=labtrack");
        // The URI form, which a managed provider hands out, query string and all.
        assert_eq!(
            with_database("postgres://sb:pw@ep-x.neon.tech/neondb?sslmode=require", "labtrack"),
            "postgres://sb:pw@ep-x.neon.tech/labtrack?sslmode=require"
        );
        assert_eq!(with_database("postgresql://sb@ep-x.neon.tech/neondb", "labtrack"), "postgresql://sb@ep-x.neon.tech/labtrack");
    }

    #[test]
    fn versions_are_read_from_what_the_tools_actually_say() {
        assert_eq!(major("16.16"), Some(16));
        assert_eq!(major("pg_dump (PostgreSQL) 17.2 (Debian 17.2-1)"), Some(17));
        assert_eq!(major("14.11 (Ubuntu 14.11-0ubuntu0.22.04.1)"), Some(14));
        assert_eq!(major("nothing of the sort"), None);
    }

    #[test]
    fn names_that_would_need_quoting_are_refused_instead() {
        assert!(a_name("sb", "x").is_ok());
        assert!(a_name("a_whole_lab", "x").is_ok());
        assert!(a_name("sb2", "x").is_ok());
        for bad in ["", "sb ", "sb;DROP", "2sb", "sb\"x", "o'brien", "a".repeat(64).as_str()] {
            assert!(a_name(bad, "x").is_err(), "{bad:?} should have been refused");
        }
    }

    #[test]
    fn a_password_is_long_and_different_every_time() {
        let (one, two) = (a_password(), a_password());
        assert_ne!(one, two);
        assert!(one.chars().filter(char::is_ascii_alphanumeric).count() >= 32, "{one}");
    }
}

#[cfg(test)]
mod certificates {
    #[test]
    fn a_certificate_is_taken_out_of_either_shape_of_connection() {
        use crate::split_root_cert;
        // The keyword form, which labtrack's settings screen builds.
        let (url, ca) = split_root_cert("host=db user=sb sslrootcert=/etc/ca.pem sslmode=require");
        assert_eq!((url.as_str(), ca.as_deref()), ("host=db user=sb sslmode=require", Some("/etc/ca.pem")));
        // The URI form, which a managed provider hands out. The client refuses the whole
        // connection over an option it does not know, so leaving it in is not an option.
        let (url, ca) = split_root_cert("postgres://sb@db/labtrack?sslmode=require&sslrootcert=/etc/ca.pem");
        assert_eq!((url.as_str(), ca.as_deref()), ("postgres://sb@db/labtrack?sslmode=require", Some("/etc/ca.pem")));
        // Nothing else in the query string.
        let (url, ca) = split_root_cert("postgresql://sb@db/labtrack?sslrootcert=/etc/ca.pem");
        assert_eq!((url.as_str(), ca.as_deref()), ("postgresql://sb@db/labtrack", Some("/etc/ca.pem")));
        // A path with a space in it, which arrives encoded.
        let (_, ca) = split_root_cert("postgres://sb@db/x?sslrootcert=/home/sb/my%20certs/ca.pem");
        assert_eq!(ca.as_deref(), Some("/home/sb/my certs/ca.pem"));
        // And a connection that mentions no certificate is handed back untouched.
        let (url, ca) = split_root_cert("postgres://sb@db/labtrack?sslmode=require");
        assert_eq!((url.as_str(), ca), ("postgres://sb@db/labtrack?sslmode=require", None));
    }
}
