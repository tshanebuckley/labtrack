//! The shared backend: a lab's entries in PostgreSQL, and the leases that say who is writing.
//!
//! When labtrack can reach the server, the server is the data (see `docs/server.md`). The entries
//! are the same entries the local SQLite file holds, so the laptop's copy is a copy and not a
//! translation, and a graph is still rebuilt by replaying them.
//!
//! The lease is enforced here rather than asked for politely: an entry is inserted by a statement
//! that only inserts if a live lease for that graph is held by the writer, so a labtrack that
//! forgot to check still cannot write over somebody.

use chrono::{DateTime, FixedOffset, Utc};
use labtrack_core::Result;
use labtrack_core::error::Error;
use labtrack_core::event::Event;
use labtrack_core::lease::Lease;
use labtrack_core::upstream::Sent;
use native_tls::{Certificate, TlsConnector};
use postgres::{Client, NoTls, Row};
use postgres_native_tls::MakeTlsConnector;
use uuid::Uuid;

/// What the database is built of. Appended to, never rewritten, as labtrack's own migrations are.
pub mod admin;

const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);

    -- The whole of it. Everything else is who is holding what, or what a graph was started with.
    CREATE TABLE events (
        id        UUID PRIMARY KEY,
        track     UUID NOT NULL,
        date      DATE NOT NULL,
        by        TEXT NOT NULL,
        recorded  TIMESTAMPTZ NOT NULL,
        origin    UUID NOT NULL,            -- the database it was first recorded in
        body      JSONB NOT NULL            -- the whole entry
    );
    CREATE INDEX events_track ON events (track);
    CREATE INDEX events_date ON events (date);

    -- Entries are never changed and never deleted, here as in the file on a laptop.
    CREATE FUNCTION events_keep() RETURNS trigger AS $$
        BEGIN RAISE EXCEPTION 'entries are never changed or deleted'; END;
    $$ LANGUAGE plpgsql;
    CREATE TRIGGER events_keep BEFORE UPDATE OR DELETE ON events
        FOR EACH ROW EXECUTE FUNCTION events_keep();

    -- Who has a graph now. Not an entry: it is not replayed, and it is forgotten when let go.
    CREATE TABLE leases (
        track     UUID PRIMARY KEY,
        holder    TEXT NOT NULL,            -- initials, as entries are signed
        computer  TEXT NOT NULL,
        taken     TIMESTAMPTZ NOT NULL,
        until     TIMESTAMPTZ NOT NULL
    );

    -- The lease, enforced by the database rather than by whoever is writing. A labtrack that
    -- forgot to check, a script, or somebody at a psql prompt all meet the same refusal.
    --
    -- Who is writing is the role they signed in as, which they cannot say otherwise: a client that
    -- claimed to be a colleague would only be claiming it to itself. The computer is the client's
    -- own word, which is safe because it only tells a person's two machines apart.
    CREATE FUNCTION events_leased() RETURNS trigger AS $$
        BEGIN
            IF NOT EXISTS (
                SELECT 1 FROM leases
                WHERE track = NEW.track
                  AND holder = current_user::text
                  AND computer = current_setting('labtrack.computer', true)
                  AND until > now()
            ) THEN
                RAISE EXCEPTION 'this experiment is not checked out to you, so nothing was written';
            END IF;
            RETURN NEW;
        END;
    $$ LANGUAGE plpgsql;
    CREATE TRIGGER events_leased BEFORE INSERT ON events
        FOR EACH ROW EXECUTE FUNCTION events_leased();

    -- What a graph was started with, so everyone's analyses are the same ones.
    CREATE TABLE pins (track UUID NOT NULL, module TEXT NOT NULL, commit_id TEXT NOT NULL,
                       PRIMARY KEY (track, module));
    CREATE TABLE templates (id TEXT NOT NULL, version INTEGER NOT NULL, body JSONB NOT NULL,
                            PRIMARY KEY (id, version));
",
    // A second migration rather than a line added to the first: a lab that is already running has
    // the first one applied and will never run it again.
    "
    -- What this lab fills in, where labtrack has no sensible answer and the lab does: which
    -- microscope, which plate reader, the kit they buy. Keyed by the field it fills in, as
    -- `<condition>.<field>`, so a default is attached to the question rather than to a form.
    CREATE TABLE defaults (
        key    TEXT PRIMARY KEY,
        value  TEXT NOT NULL,
        set_by TEXT NOT NULL,
        at     TIMESTAMPTZ NOT NULL DEFAULT now()
    );
",
];

/// The lock several labtracks starting at once wait on, so only one builds the database.
const LOCK: i64 = 0x1ab_71ac_c01d;

/// A lab's server.
pub struct Server {
    db: Client,
    /// How to open it again, because a laptop that slept comes back to a connection that is gone.
    url: String,
    /// Who is writing, and from where: every write is checked against the lease this pair holds.
    pub holder: String,
    pub computer: String,
}

/// What went wrong while writing: the connection, the writer's right to write, or the entry itself.
/// Kept apart because only the first is worth trying again.
enum Oops {
    Pg(postgres::Error),
    Json(serde_json::Error),
    Refused,
}

impl Oops {
    fn into_error(self) -> Error {
        match self {
            Oops::Pg(e) => bad(e),
            Oops::Json(e) => e.into(),
            Oops::Refused => Error::Rule("this experiment isn't checked out to you, so nothing was written".into()),
        }
    }
}

/// Build as whoever the database belongs to, for the length of this transaction only.
///
/// PostgreSQL gives an object to whoever created it, so without this the first person to open a
/// new version of labtrack would own whatever that version's migration added, and nobody else in
/// the lab could read it. Setting the lab up puts the tables in the lab's name; this is what keeps
/// them there every time afterwards. Checked by wiping a lab's schema and letting an ordinary
/// member rebuild it: without this the tables come back in that member's name.
///
/// `SET LOCAL`, deliberately: it lapses when this transaction ends, so the session goes back to
/// being the person who signed in. Everything the lease rests on is `current_user`, and a role
/// left switched would quietly make every member of the lab look like the lab itself.
///
/// Where it cannot be done — whoever connected is not a member of the owning role, or may not act
/// as it — the work goes on as them, and `share_with_the_lab` below is what keeps such a lab
/// working.
fn become_the_lab(tx: &mut postgres::Transaction<'_>) -> Result<()> {
    let owner: String =
        tx.query_one("SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname = current_database()", &[]).map_err(bad)?.get(0);
    let me: String = tx.query_one("SELECT current_user::text", &[]).map_err(bad)?.get(0);
    if owner == me {
        return Ok(());
    }
    // Under a savepoint, because a refusal would otherwise abort the whole transaction, and there
    // is nothing wrong with a lab whose people are not members of the role that owns it.
    tx.batch_execute("SAVEPOINT becoming_the_lab").map_err(bad)?;
    let sql: String = tx.query_one("SELECT format('SET LOCAL ROLE %I', $1::text)", &[&owner]).map_err(bad)?.get(0);
    match tx.batch_execute(&sql) {
        Ok(()) => tx.batch_execute("RELEASE SAVEPOINT becoming_the_lab").map_err(bad),
        Err(_) => tx.batch_execute("ROLLBACK TO SAVEPOINT becoming_the_lab").map_err(bad),
    }
}

/// Let everyone the database belongs to use what was just built.
///
/// Whoever opens labtrack first builds the tables and owns them, and in PostgreSQL that means
/// nobody else can read a row of them. The second person in a lab would meet "permission denied
/// for table events" and have no idea why, so the tables are handed to whoever owns the database
/// — the lab's own role, which each person is a member of. Signing in stays personal, which is
/// what the lease depends on; only the right to use the tables is shared.
fn share_with_the_lab(tx: &mut postgres::Transaction<'_>) -> Result<()> {
    let owner: String =
        tx.query_one("SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname = current_database()", &[]).map_err(bad)?.get(0);
    let me: String = tx.query_one("SELECT current_user::text", &[]).map_err(bad)?.get(0);
    if owner == me {
        return Ok(());
    }
    // Only whoever built the tables may give them away, and everyone else connects to tables that
    // are already shared, so there is nothing for them to do and no error worth raising.
    let mine: bool = tx
        .query_one("SELECT coalesce((SELECT tableowner = current_user FROM pg_tables WHERE tablename = 'events'), false)", &[])
        .map_err(bad)?
        .get(0);
    if !mine {
        return Ok(());
    }
    // The owner's name comes from the catalogue, not from anything anybody typed.
    let owner = owner.replace('"', "\"\"");
    for what in ["TABLES", "SEQUENCES"] {
        tx.batch_execute(&format!("GRANT ALL ON ALL {what} IN SCHEMA public TO \"{owner}\"")).map_err(bad)?;
    }
    tx.batch_execute(&format!("GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA public TO \"{owner}\"")).map_err(bad)?;
    Ok(())
}

/// Whether this error means the connection itself is gone, rather than the statement being wrong.
///
/// A connection that was cut does not always say so straight away: the server sends a last word
/// first, and the client only notices the socket afterwards. So the kind of error matters as much
/// as whether the client has caught up — a laptop coming back from sleep arrives here with the
/// server's "terminating connection due to administrator command", and nothing closed yet.
fn gone(e: &postgres::Error, db: &Client) -> bool {
    use postgres::error::SqlState as S;
    if e.is_closed() || db.is_closed() {
        return true;
    }
    matches!(e.code(), Some(c) if [
        S::ADMIN_SHUTDOWN,
        S::CRASH_SHUTDOWN,
        S::CANNOT_CONNECT_NOW,
        S::CONNECTION_EXCEPTION,
        S::CONNECTION_DOES_NOT_EXIST,
        S::CONNECTION_FAILURE,
        S::SQLCLIENT_UNABLE_TO_ESTABLISH_SQLCONNECTION,
        S::SQLSERVER_REJECTED_ESTABLISHMENT_OF_SQLCONNECTION,
    ]
    .contains(c))
}

fn bad(e: postgres::Error) -> Error {
    // postgres::Error shows itself as "db error" and keeps what actually went wrong inside, which
    // is no use to the person reading it or to whoever is looking at the log.
    let said = match e.as_db_error() {
        // The message alone is often not enough to act on: "role sb5 cannot be dropped because
        // some objects depend on it" does not say where they are, and PostgreSQL puts that in the
        // detail. The hint is the server's own advice and is worth passing on unchanged.
        Some(d) => {
            let mut said = d.message().to_string();
            for more in [d.detail(), d.hint()].into_iter().flatten() {
                said.push_str(&format!(" ({more})"));
            }
            said
        }
        // A connection that never got there has no database error, and says only "error connecting
        // to server" while keeping the reason underneath it.
        None => {
            let mut said = e.to_string();
            let mut cause: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(&e);
            while let Some(c) = cause {
                said.push_str(&format!(": {c}"));
                cause = c.source();
            }
            said
        }
    };
    Error::Rule(format!("the server: {said}"))
}

impl Server {
    /// Connect and bring the database up to date.
    ///
    /// The URL is the ordinary libpq one, and so is how TLS is asked for: a hosted database wants
    /// `sslmode=require` and usually its own certificate, named as `sslrootcert=/path/ca.crt`,
    /// which is how DigitalOcean and the rest hand theirs out. `sslmode=disable` is for a socket
    /// on the same machine, which is the only place it is reasonable.
    ///
    /// Who the holder is comes from the role signed in as, not from an argument: a lease is only
    /// worth anything if the person holding it cannot be claimed by somebody else.
    pub fn open(url: &str, computer: &str) -> Result<Self> {
        let mut db = connect(url)?;
        let holder: String = db.query_one("SELECT current_user::text", &[]).map_err(bad)?.get(0);
        let mut server = Self { db, url: url.into(), holder, computer: computer.into() };
        server.migrate()?;
        Ok(server)
    }

    /// Do something with the connection, and if the connection turns out to be gone, open another
    /// and do it once more.
    ///
    /// A laptop closed on the bench and opened at a desk comes back to a connection the server let
    /// go hours ago, and the person who opens the lid should not have to know that. Trying again is
    /// safe because of what is being tried: an entry carries its own id and is written with "do
    /// nothing if it is already there", and taking, giving back and reading a lease all say the
    /// same thing the second time as the first.
    fn with<T>(&mut self, mut go: impl FnMut(&mut Client) -> std::result::Result<T, postgres::Error>) -> Result<T> {
        match go(&mut self.db) {
            Ok(got) => Ok(got),
            Err(e) if gone(&e, &self.db) => {
                self.db = connect(&self.url)?;
                go(&mut self.db).map_err(bad)
            }
            Err(e) => Err(bad(e)),
        }
    }

    fn migrate(&mut self) -> Result<()> {
        // Every labtrack in the lab connects at once in the morning, so this has to be safe to run
        // by several at the same time: one transaction, under a lock the others wait on.
        let mut tx = self.db.transaction().map_err(bad)?;
        tx.query("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).map_err(bad)?;
        become_the_lab(&mut tx)?;
        // Asked of the catalogue, which needs no rights at all, rather than by trying to create it:
        // CREATE TABLE IF NOT EXISTS wants the right to create in the schema even when the table is
        // already there, so opening a database that was built long ago would fail with "permission
        // denied for schema public" for anybody who may only read it.
        let built: bool = tx.query_one("SELECT to_regclass('schema_version') IS NOT NULL", &[]).map_err(bad)?.get(0);
        if !built {
            tx.batch_execute("CREATE TABLE schema_version (version INTEGER NOT NULL)").map_err(bad)?;
        }
        let at: i32 = tx.query_opt("SELECT version FROM schema_version", &[]).map_err(bad)?.map_or(0, |r| r.get(0));
        if (at as usize) < MIGRATIONS.len() {
            for step in MIGRATIONS.iter().skip(at as usize) {
                tx.batch_execute(step).map_err(bad)?;
            }
            tx.execute("DELETE FROM schema_version", &[]).map_err(bad)?;
            tx.execute("INSERT INTO schema_version (version) VALUES ($1)", &[&(MIGRATIONS.len() as i32)]).map_err(bad)?;
        }
        // Every time, not only when something was built: a lab that already had a schema before
        // this existed would otherwise never share it, and its second person would stay locked out.
        share_with_the_lab(&mut tx)?;
        tx.commit().map_err(bad)?;
        Ok(())
    }

    /// Check a graph out until `until`, or say who has it. Taking one you already hold renews it.
    pub fn take(&mut self, track: Uuid, until: DateTime<FixedOffset>) -> Result<Lease> {
        let computer = self.computer.clone();
        let row = self.with(|db| {
            db.query_opt(
                "INSERT INTO leases (track, holder, computer, taken, until) VALUES ($1, current_user::text, $2, now(), $3)
                 ON CONFLICT (track) DO UPDATE SET
                     holder = current_user::text, computer = $2, until = $3,
                     taken = CASE WHEN leases.holder = current_user::text AND leases.computer = $2 AND leases.until > now()
                                  THEN leases.taken ELSE now() END
                 WHERE leases.until <= now()
                    OR (leases.holder = current_user::text AND leases.computer = $2)
                 RETURNING track, holder, computer, taken, until",
                &[&track, &computer, &until],
            )
        })?;
        match row {
            Some(r) => Ok(lease_of(&r)),
            None => match self.lease(track)? {
                Some(l) => Err(Error::Rule(format!("{} has this experiment checked out until {}", l.holder, l.until.format("%H:%M")))),
                None => Err(Error::Rule("the experiment could not be checked out".into())),
            },
        }
    }

    /// Who holds a graph, if anyone. A lease that has run out is still a row; `Lease::live` says.
    pub fn lease(&mut self, track: Uuid) -> Result<Option<Lease>> {
        let row = self.with(|db| db.query_opt("SELECT track, holder, computer, taken, until FROM leases WHERE track = $1", &[&track]))?;
        Ok(row.as_ref().map(lease_of))
    }

    /// Give a graph back, so somebody else can have it without waiting.
    pub fn release(&mut self, track: Uuid) -> Result<()> {
        let computer = self.computer.clone();
        self.with(|db| {
            db.execute("DELETE FROM leases WHERE track = $1 AND holder = current_user::text AND computer = $2", &[&track, &computer])
        })?;
        Ok(())
    }

    /// Take a graph from whoever has it. Only an administrator, and never quietly: this is the case
    /// where somebody is offline and still writing, and it will cost them a merge.
    pub fn take_over(&mut self, track: Uuid, until: DateTime<FixedOffset>) -> Result<Lease> {
        let computer = self.computer.clone();
        let row = self.with(|db| {
            db.query_one(
                "INSERT INTO leases (track, holder, computer, taken, until) VALUES ($1, current_user::text, $2, now(), $3)
                 ON CONFLICT (track) DO UPDATE SET holder = current_user::text, computer = $2, taken = now(), until = $3
                 RETURNING track, holder, computer, taken, until",
                &[&track, &computer, &until],
            )
        })?;
        Ok(lease_of(&row))
    }

    /// Write entries, which only happens while their graph is checked out to this person on this
    /// computer. The lease is part of the statement, so the database refuses rather than labtrack.
    pub fn append(&mut self, events: &[Event]) -> Result<()> {
        match self.append_once(events) {
            Ok(()) => Ok(()),
            Err(Oops::Pg(e)) if gone(&e, &self.db) => {
                self.db = connect(&self.url)?;
                self.append_once(events).map_err(Oops::into_error)
            }
            Err(other) => Err(other.into_error()),
        }
    }

    fn append_once(&mut self, events: &[Event]) -> std::result::Result<(), Oops> {
        let computer = self.computer.clone();
        let mut tx = self.db.transaction().map_err(Oops::Pg)?;
        // Said inside the transaction, and only for it. A pooler that works a transaction at a time
        // gives it whichever connection is free, so nothing told to a connection at sign-in can be
        // relied on here.
        tx.query("SELECT set_config('labtrack.computer', $1, true)", &[&computer]).map_err(Oops::Pg)?;
        for e in events {
            let body = serde_json::to_value(e).map_err(Oops::Json)?;
            let n = tx
                .execute(
                    "INSERT INTO events (id, track, date, by, recorded, origin, body)
                     SELECT $1, $2, $3, $4, $5, $6, $7
                     WHERE EXISTS (SELECT 1 FROM leases
                                   WHERE track = $2 AND holder = current_user::text AND computer = $8 AND until > now())
                     ON CONFLICT (id) DO NOTHING",
                    &[&e.id, &e.track, &e.date, &e.by, &e.recorded, &e.origin, &body, &computer],
                )
                .map_err(Oops::Pg)?;
            if n == 0 {
                // Either the lease is not ours, or the entry was already here: the second is not a
                // failure, since a laptop catching up may send what the server already has.
                let already = tx.query_opt("SELECT 1 FROM events WHERE id = $1", &[&e.id]).map_err(Oops::Pg)?.is_some();
                if !already {
                    return Err(Oops::Refused);
                }
            }
        }
        tx.commit().map_err(Oops::Pg)?;
        Ok(())
    }

    /// Every entry of a graph, oldest first, to replay into the graph itself.
    pub fn events(&mut self, track: Uuid) -> Result<Vec<Event>> {
        let rows = self.with(|db| db.query("SELECT body FROM events WHERE track = $1 ORDER BY recorded, id", &[&track]))?;
        rows.iter().map(|r| Ok(serde_json::from_value(r.get(0))?)).collect()
    }

    /// Which graphs the server knows of.
    pub fn tracks(&mut self) -> Result<Vec<Uuid>> {
        let rows = self.with(|db| db.query("SELECT DISTINCT track FROM events ORDER BY track", &[]))?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    /// Whether this connection is encrypted. Worth showing a person setting a lab server up, since
    /// the difference between a database reached over TLS and one reached in the clear is not
    /// visible anywhere else, and the second is only reasonable over a socket on the same machine.
    pub fn encrypted(&mut self) -> Result<bool> {
        let row = self.with(|db| db.query_one("SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()", &[]))?;
        Ok(row.get(0))
    }

    /// A statement straight to the server, for a person looking after it. Not a way around the
    /// lease: the triggers on `events` hold whatever is run here.
    /// What this lab fills in by default, keyed by `<condition>.<field>`.
    pub fn defaults(&mut self) -> Result<std::collections::BTreeMap<String, String>> {
        let rows = self.with(|db| db.query("SELECT key, value FROM defaults", &[]))?;
        Ok(rows.into_iter().map(|r| (r.get(0), r.get(1))).collect())
    }

    /// Set one, over whatever was there, signed by whoever is connected.
    pub fn set_default(&mut self, key: &str, value: &str) -> Result<()> {
        let (key, value) = (key.to_string(), value.to_string());
        self.with(move |db| {
            db.execute(
                "INSERT INTO defaults (key, value, set_by, at) VALUES ($1, $2, current_user::text, now())
                 ON CONFLICT (key) DO UPDATE SET value = $2, set_by = current_user::text, at = now()",
                &[&key, &value],
            )
        })?;
        Ok(())
    }

    /// Take one away, so the field goes back to whatever labtrack itself suggests.
    pub fn forget_default(&mut self, key: &str) -> Result<()> {
        let key = key.to_string();
        self.with(move |db| db.execute("DELETE FROM defaults WHERE key = $1", &[&key]))?;
        Ok(())
    }

    /// One value from one row, for the small questions: who am I, what time is it there.
    pub fn one<T: for<'a> postgres::types::FromSql<'a>>(&mut self, sql: &str) -> Result<T> {
        Ok(self.with(|db| db.query_one(sql, &[]))?.get(0))
    }

    /// Run something PostgreSQL refuses to do inside a transaction, such as making a database.
    pub fn outside_a_transaction(&mut self, sql: &str) -> Result<()> {
        let sql = sql.to_string();
        self.with(move |db| db.batch_execute(sql.as_str()))
    }

    pub fn run(&mut self, sql: &str) -> Result<u64> {
        let computer = self.computer.clone();
        let sql = sql.to_string();
        self.with(move |db| {
            let mut tx = db.transaction()?;
            tx.query("SELECT set_config('labtrack.computer', $1, true)", &[&computer])?;
            let n = tx.execute(sql.as_str(), &[])?;
            tx.commit()?;
            Ok(n)
        })
    }

    /// What a graph was started with, so another computer runs the same analyses.
    pub fn pin(&mut self, track: Uuid, module: &str, commit: &str) -> Result<()> {
        self.with(|db| {
            db.execute(
                "INSERT INTO pins (track, module, commit_id) VALUES ($1, $2, $3)
                 ON CONFLICT (track, module) DO NOTHING",
                &[&track, &module, &commit],
            )
        })?;
        Ok(())
    }

    pub fn pins(&mut self, track: Uuid) -> Result<Vec<(String, String)>> {
        let rows = self.with(|db| db.query("SELECT module, commit_id FROM pins WHERE track = $1 ORDER BY module", &[&track]))?;
        Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
    }
}

/// libpq takes `sslrootcert` in the URL; postgres::Config does not know it and refuses the lot, so
/// it is taken out here and used to build the connector instead.
pub(crate) fn split_root_cert(url: &str) -> (String, Option<String>) {
    // A URI keeps its options in a query string, and the Rust client refuses the whole connection
    // with "unknown option `sslrootcert`" rather than ignoring it, so both shapes are handled here.
    // libpq takes it in either, and a lab that was given a certificate should not have to know
    // which shape labtrack happens to prefer.
    if url.starts_with("postgres://") || url.starts_with("postgresql://") {
        let Some((before, query)) = url.split_once('?') else { return (url.to_string(), None) };
        let mut kept: Vec<&str> = vec![];
        let mut ca = None;
        for part in query.split('&') {
            match part.strip_prefix("sslrootcert=") {
                Some(path) => ca = Some(undo_percent(path)),
                None => kept.push(part),
            }
        }
        let out = match kept.is_empty() {
            true => before.to_string(),
            false => format!("{before}?{}", kept.join("&")),
        };
        return (out, ca);
    }
    let mut kept: Vec<&str> = vec![];
    let mut ca = None;
    for part in url.split_whitespace() {
        match part.strip_prefix("sslrootcert=") {
            Some(path) => ca = Some(path.to_string()),
            None => kept.push(part),
        }
    }
    (kept.join(" "), ca)
}

/// Enough of percent-decoding for a file path in a query string: a path with a space in it arrives
/// as %20, and opening a file called "my%20certs" would be a poor error to puzzle over.
fn undo_percent(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text.chars();
    while let Some(c) = rest.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let pair: String = rest.clone().take(2).collect();
        match u8::from_str_radix(&pair, 16) {
            Ok(byte) if pair.len() == 2 => {
                out.push(byte as char);
                rest.next();
                rest.next();
            }
            _ => out.push('%'),
        }
    }
    out
}

/// TLS, trusting the machine's own roots, and the database's certificate as well when one is named.
/// A hosted PostgreSQL signs its certificate with the provider's CA rather than a public one, so
/// without that file the connection is refused by us rather than by them.
/// Open a connection, encrypted unless the URL says plainly not to be.
fn connect(url: &str) -> Result<Client> {
    let (url, ca) = split_root_cert(url);
    match url.contains("sslmode=disable") {
        true => Client::connect(&url, NoTls).map_err(bad),
        false => Client::connect(&url, tls(ca.as_deref())?).map_err(bad),
    }
}

fn tls(ca: Option<&str>) -> Result<MakeTlsConnector> {
    let mut build = TlsConnector::builder();
    if let Some(path) = ca {
        let pem = std::fs::read(path)?;
        let cert = Certificate::from_pem(&pem).map_err(|e| Error::Rule(format!("that certificate can't be read: {e}")))?;
        build.add_root_certificate(cert);
    }
    let made = build.build().map_err(|e| Error::Rule(format!("TLS could not be set up: {e}")))?;
    Ok(MakeTlsConnector::new(made))
}

fn lease_of(r: &Row) -> Lease {
    let taken: DateTime<Utc> = r.get(3);
    let until: DateTime<Utc> = r.get(4);
    Lease { track: r.get(0), holder: r.get(1), computer: r.get(2), taken: taken.into(), until: until.into() }
}

/// The server on a thread of its own.
///
/// Every call here waits on the network, and labtrack draws its window on one thread: a query on
/// that thread stops the window until the server answers, which over a lab's wifi is long enough
/// to see. So the connection lives on a thread of its own and work is handed to it, with the
/// answer coming back when it comes.
pub struct Worker {
    jobs: Option<std::sync::mpsc::Sender<Job>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

type Job = Box<dyn FnOnce(&mut Server) + Send>;

impl Worker {
    /// Open the connection and put it on its own thread. The opening happens here, so a URL that
    /// is wrong, or a server that cannot be reached, is an error now rather than a silence later.
    pub fn start(url: &str, computer: &str) -> Result<Self> {
        let mut server = Server::open(url, computer)?;
        let (jobs, taking) = std::sync::mpsc::channel::<Job>();
        let thread = std::thread::spawn(move || {
            for job in taking {
                job(&mut server);
            }
        });
        Ok(Self { jobs: Some(jobs), thread: Some(thread) })
    }

    /// Hand the server something to do. Returns at once; the answer arrives on the receiver, which
    /// the window can look at whenever it is drawing anyway.
    pub fn go<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Server) -> Result<T> + Send + 'static,
    ) -> std::sync::mpsc::Receiver<Result<T>> {
        let (done, answer) = std::sync::mpsc::channel();
        let job: Job = Box::new(move |server| {
            let _ = done.send(work(server));
        });
        if let Some(jobs) = &self.jobs {
            // The thread is gone only if it panicked; the receiver then ends, which says the same.
            let _ = jobs.send(job);
        }
        answer
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Dropping the sender ends the thread's loop; then wait for whatever it was in the middle
        // of, so a connection is never cut off mid-write.
        self.jobs.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl labtrack_core::upstream::Upstream for Server {
    /// The three answers the store needs, told apart as carefully as they can be.
    ///
    /// Where it is not clear, the answer is out of reach rather than refused, and deliberately: an
    /// entry called out of reach is kept and sent again, while one called refused is thrown away.
    /// Keeping a entry nobody wanted costs a retry. Throwing away one that was only delayed costs
    /// somebody their afternoon.
    fn held_by(&mut self, track: Uuid) -> Option<Lease> {
        self.lease(track).ok().flatten()
    }

    fn now(&mut self) -> Option<DateTime<Utc>> {
        self.with(|db| db.query_one("SELECT now()", &[])).ok().map(|r| r.get(0))
    }

    fn defaults(&mut self) -> Option<std::collections::BTreeMap<String, String>> {
        Server::defaults(self).ok()
    }

    fn set_default(&mut self, key: &str, value: &str) -> bool {
        // Nothing is not an answer: it takes the lab's away, so the field falls back to whatever
        // the module file suggests rather than being answered with an empty string.
        match value.is_empty() {
            true => Server::forget_default(self, key).is_ok(),
            false => Server::set_default(self, key, value).is_ok(),
        }
    }

    fn hold(&mut self, track: Uuid, until: DateTime<Utc>) -> Sent {
        match self.take(track, until.fixed_offset()) {
            Ok(_) => Sent::Taken,
            Err(e) => match self.db.is_closed() {
                true => Sent::OutOfReach(e.to_string()),
                false => Sent::Refused(e.to_string()),
            },
        }
    }

    fn append(&mut self, events: &[Event]) -> labtrack_core::upstream::Sent {
        match self.append_once(events) {
            Ok(()) => Sent::Taken,
            Err(Oops::Pg(e)) if gone(&e, &self.db) => match connect(&self.url) {
                Ok(db) => {
                    self.db = db;
                    match self.append_once(events) {
                        Ok(()) => Sent::Taken,
                        Err(again) => said(again),
                    }
                }
                Err(e) => Sent::OutOfReach(e.to_string()),
            },
            Err(other) => said(other),
        }
    }
}

/// What to call a failure the store has to act on.
fn said(o: Oops) -> Sent {
    match o {
        // The trigger, or the lease check in the statement: the server knew and said no.
        Oops::Refused => Sent::Refused("this experiment isn't checked out to you".into()),
        Oops::Pg(e) => match e.as_db_error() {
            Some(d) => Sent::Refused(d.message().to_string()),
            None => Sent::OutOfReach(e.to_string()),
        },
        Oops::Json(e) => Sent::Refused(e.to_string()),
    }
}
