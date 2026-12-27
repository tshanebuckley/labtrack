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
use native_tls::{Certificate, TlsConnector};
use postgres::{Client, NoTls, Row};
use postgres_native_tls::MakeTlsConnector;
use uuid::Uuid;

/// What the database is built of. Appended to, never rewritten, as labtrack's own migrations are.
const MIGRATIONS: &[&str] = &["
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
"];

/// The lock several labtracks starting at once wait on, so only one builds the database.
const LOCK: i64 = 0x1ab_71ac_c01d;

/// A lab's server.
pub struct Server {
    db: Client,
    /// Who is writing, and from where: every write is checked against the lease this pair holds.
    pub holder: String,
    pub computer: String,
}

fn bad(e: postgres::Error) -> Error {
    // postgres::Error shows itself as "db error" and keeps what actually went wrong inside, which
    // is no use to the person reading it or to whoever is looking at the log.
    let said = match e.as_db_error() {
        Some(d) => d.message().to_string(),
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
        let (url, ca) = split_root_cert(url);
        let mut db = match url.contains("sslmode=disable") {
            true => Client::connect(&url, NoTls).map_err(bad)?,
            false => Client::connect(&url, tls(ca.as_deref())?).map_err(bad)?,
        };
        let holder: String = db.query_one("SELECT current_user::text", &[]).map_err(bad)?.get(0);
        let mut server = Self { db, holder, computer: computer.into() };
        server.migrate()?;
        server.say_who()?;
        Ok(server)
    }

    /// Tell the connection which computer is writing on it, which the lease trigger reads. The
    /// person is not sent: the database already knows who signed in.
    fn say_who(&mut self) -> Result<()> {
        let computer = self.computer.clone();
        self.db.query("SELECT set_config('labtrack.computer', $1, false)", &[&computer]).map_err(bad)?;
        Ok(())
    }

    fn migrate(&mut self) -> Result<()> {
        // Every labtrack in the lab connects at once in the morning, so this has to be safe to run
        // by several at the same time: one transaction, under a lock the others wait on.
        let mut tx = self.db.transaction().map_err(bad)?;
        tx.query("SELECT pg_advisory_xact_lock($1)", &[&LOCK]).map_err(bad)?;
        tx.batch_execute("CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL)").map_err(bad)?;
        let at: i32 = tx.query_opt("SELECT version FROM schema_version", &[]).map_err(bad)?.map_or(0, |r| r.get(0));
        if at as usize >= MIGRATIONS.len() {
            return Ok(());
        }
        for step in MIGRATIONS.iter().skip(at as usize) {
            tx.batch_execute(step).map_err(bad)?;
        }
        tx.execute("DELETE FROM schema_version", &[]).map_err(bad)?;
        tx.execute("INSERT INTO schema_version (version) VALUES ($1)", &[&(MIGRATIONS.len() as i32)]).map_err(bad)?;
        tx.commit().map_err(bad)?;
        Ok(())
    }

    /// Check a graph out until `until`, or say who has it. Taking one you already hold renews it.
    pub fn take(&mut self, track: Uuid, until: DateTime<FixedOffset>) -> Result<Lease> {
        let row = self
            .db
            .query_opt(
                "INSERT INTO leases (track, holder, computer, taken, until) VALUES ($1, current_user::text, $2, now(), $3)
                 ON CONFLICT (track) DO UPDATE SET
                     holder = current_user::text, computer = $2, until = $3,
                     taken = CASE WHEN leases.holder = current_user::text AND leases.computer = $2 AND leases.until > now()
                                  THEN leases.taken ELSE now() END
                 WHERE leases.until <= now()
                    OR (leases.holder = current_user::text AND leases.computer = $2)
                 RETURNING track, holder, computer, taken, until",
                &[&track, &self.computer, &until],
            )
            .map_err(bad)?;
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
        let row = self.db.query_opt("SELECT track, holder, computer, taken, until FROM leases WHERE track = $1", &[&track]).map_err(bad)?;
        Ok(row.as_ref().map(lease_of))
    }

    /// Give a graph back, so somebody else can have it without waiting.
    pub fn release(&mut self, track: Uuid) -> Result<()> {
        self.db
            .execute("DELETE FROM leases WHERE track = $1 AND holder = current_user::text AND computer = $2", &[&track, &self.computer])
            .map_err(bad)?;
        Ok(())
    }

    /// Take a graph from whoever has it. Only an administrator, and never quietly: this is the case
    /// where somebody is offline and still writing, and it will cost them a merge.
    pub fn take_over(&mut self, track: Uuid, until: DateTime<FixedOffset>) -> Result<Lease> {
        let row = self
            .db
            .query_one(
                "INSERT INTO leases (track, holder, computer, taken, until) VALUES ($1, current_user::text, $2, now(), $3)
                 ON CONFLICT (track) DO UPDATE SET holder = current_user::text, computer = $2, taken = now(), until = $3
                 RETURNING track, holder, computer, taken, until",
                &[&track, &self.computer, &until],
            )
            .map_err(bad)?;
        Ok(lease_of(&row))
    }

    /// Write entries, which only happens while their graph is checked out to this person on this
    /// computer. The lease is part of the statement, so the database refuses rather than labtrack.
    pub fn append(&mut self, events: &[Event]) -> Result<()> {
        let mut tx = self.db.transaction().map_err(bad)?;
        // Said again inside the transaction, and only for it. A pooler that hands out a connection
        // per transaction rather than per session — which is what the hosted pooled endpoints are —
        // may give this transaction a connection that never heard of us, and the lease trigger
        // would then refuse a write the person is perfectly entitled to make.
        let computer = self.computer.clone();
        tx.query("SELECT set_config('labtrack.computer', $1, true)", &[&computer]).map_err(bad)?;
        for e in events {
            let body = serde_json::to_value(e)?;
            let n = tx
                .execute(
                    "INSERT INTO events (id, track, date, by, recorded, origin, body)
                     SELECT $1, $2, $3, $4, $5, $6, $7
                     WHERE EXISTS (SELECT 1 FROM leases
                                   WHERE track = $2 AND holder = current_user::text AND computer = $8 AND until > now())
                     ON CONFLICT (id) DO NOTHING",
                    &[&e.id, &e.track, &e.date, &e.by, &e.recorded, &e.origin, &body, &self.computer],
                )
                .map_err(bad)?;
            if n == 0 {
                // Either the lease is not ours, or the entry was already here: the second is not a
                // failure, since a laptop catching up may send what the server already has.
                let already = tx.query_opt("SELECT 1 FROM events WHERE id = $1", &[&e.id]).map_err(bad)?.is_some();
                if !already {
                    return Err(Error::Rule("this experiment isn't checked out to you, so nothing was written".into()));
                }
            }
        }
        tx.commit().map_err(bad)?;
        Ok(())
    }

    /// Every entry of a graph, oldest first, to replay into the graph itself.
    pub fn events(&mut self, track: Uuid) -> Result<Vec<Event>> {
        let rows = self.db.query("SELECT body FROM events WHERE track = $1 ORDER BY recorded, id", &[&track]).map_err(bad)?;
        rows.iter().map(|r| Ok(serde_json::from_value(r.get(0))?)).collect()
    }

    /// Which graphs the server knows of.
    pub fn tracks(&mut self) -> Result<Vec<Uuid>> {
        let rows = self.db.query("SELECT DISTINCT track FROM events ORDER BY track", &[]).map_err(bad)?;
        Ok(rows.iter().map(|r| r.get(0)).collect())
    }

    /// Whether this connection is encrypted. Worth showing a person setting a lab server up, since
    /// the difference between a database reached over TLS and one reached in the clear is not
    /// visible anywhere else, and the second is only reasonable over a socket on the same machine.
    pub fn encrypted(&mut self) -> Result<bool> {
        let row = self.db.query_one("SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()", &[]).map_err(bad)?;
        Ok(row.get(0))
    }

    /// A statement straight to the server, for a person looking after it. Not a way around the
    /// lease: the triggers on `events` hold whatever is run here.
    pub fn run(&mut self, sql: &str) -> Result<u64> {
        self.db.execute(sql, &[]).map_err(bad)
    }

    /// What a graph was started with, so another computer runs the same analyses.
    pub fn pin(&mut self, track: Uuid, module: &str, commit: &str) -> Result<()> {
        self.db
            .execute(
                "INSERT INTO pins (track, module, commit_id) VALUES ($1, $2, $3)
                 ON CONFLICT (track, module) DO NOTHING",
                &[&track, &module, &commit],
            )
            .map_err(bad)?;
        Ok(())
    }

    pub fn pins(&mut self, track: Uuid) -> Result<Vec<(String, String)>> {
        let rows = self.db.query("SELECT module, commit_id FROM pins WHERE track = $1 ORDER BY module", &[&track]).map_err(bad)?;
        Ok(rows.iter().map(|r| (r.get(0), r.get(1))).collect())
    }
}

/// libpq takes `sslrootcert` in the URL; postgres::Config does not know it and refuses the lot, so
/// it is taken out here and used to build the connector instead.
fn split_root_cert(url: &str) -> (String, Option<String>) {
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

/// TLS, trusting the machine's own roots, and the database's certificate as well when one is named.
/// A hosted PostgreSQL signs its certificate with the provider's CA rather than a public one, so
/// without that file the connection is refused by us rather than by them.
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
