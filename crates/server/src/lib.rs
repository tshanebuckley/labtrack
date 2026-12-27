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
use postgres::{Client, NoTls, Row};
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
    -- forgot to check, a script, or somebody at a psql prompt all meet the same refusal. Who is
    -- writing comes from the connection, set when it is opened.
    CREATE FUNCTION events_leased() RETURNS trigger AS $$
        BEGIN
            IF NOT EXISTS (
                SELECT 1 FROM leases
                WHERE track = NEW.track
                  AND holder = current_setting('labtrack.holder', true)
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
        None => e.to_string(),
    };
    Error::Rule(format!("the server: {said}"))
}

impl Server {
    /// Connect and bring the database up to date. The URL is the ordinary libpq one.
    pub fn open(url: &str, holder: &str, computer: &str) -> Result<Self> {
        let db = Client::connect(url, NoTls).map_err(bad)?;
        let mut server = Self { db, holder: holder.into(), computer: computer.into() };
        server.migrate()?;
        server.say_who()?;
        Ok(server)
    }

    /// Tell the connection who is writing on it, which is what the lease trigger reads.
    fn say_who(&mut self) -> Result<()> {
        self.db
            .query(
                "SELECT set_config('labtrack.holder', $1, false), set_config('labtrack.computer', $2, false)",
                &[&self.holder.clone(), &self.computer.clone()],
            )
            .map_err(bad)?;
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
                "INSERT INTO leases (track, holder, computer, taken, until) VALUES ($1, $2, $3, now(), $4)
                 ON CONFLICT (track) DO UPDATE SET
                     holder = $2, computer = $3, until = $4,
                     taken = CASE WHEN leases.holder = $2 AND leases.computer = $3 AND leases.until > now()
                                  THEN leases.taken ELSE now() END
                 WHERE leases.until <= now()
                    OR (leases.holder = $2 AND leases.computer = $3)
                 RETURNING track, holder, computer, taken, until",
                &[&track, &self.holder, &self.computer, &until],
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
            .execute("DELETE FROM leases WHERE track = $1 AND holder = $2 AND computer = $3", &[&track, &self.holder, &self.computer])
            .map_err(bad)?;
        Ok(())
    }

    /// Take a graph from whoever has it. Only an administrator, and never quietly: this is the case
    /// where somebody is offline and still writing, and it will cost them a merge.
    pub fn take_over(&mut self, track: Uuid, until: DateTime<FixedOffset>) -> Result<Lease> {
        let row = self
            .db
            .query_one(
                "INSERT INTO leases (track, holder, computer, taken, until) VALUES ($1, $2, $3, now(), $4)
                 ON CONFLICT (track) DO UPDATE SET holder = $2, computer = $3, taken = now(), until = $4
                 RETURNING track, holder, computer, taken, until",
                &[&track, &self.holder, &self.computer, &until],
            )
            .map_err(bad)?;
        Ok(lease_of(&row))
    }

    /// Write entries, which only happens while their graph is checked out to this person on this
    /// computer. The lease is part of the statement, so the database refuses rather than labtrack.
    pub fn append(&mut self, events: &[Event]) -> Result<()> {
        let mut tx = self.db.transaction().map_err(bad)?;
        for e in events {
            let body = serde_json::to_value(e)?;
            let n = tx
                .execute(
                    "INSERT INTO events (id, track, date, by, recorded, origin, body)
                     SELECT $1, $2, $3, $4, $5, $6, $7
                     WHERE EXISTS (SELECT 1 FROM leases
                                   WHERE track = $2 AND holder = $8 AND computer = $9 AND until > now())
                     ON CONFLICT (id) DO NOTHING",
                    &[&e.id, &e.track, &e.date, &e.by, &e.recorded, &e.origin, &body, &self.holder, &self.computer],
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

fn lease_of(r: &Row) -> Lease {
    let taken: DateTime<Utc> = r.get(3);
    let until: DateTime<Utc> = r.get(4);
    Lease { track: r.get(0), holder: r.get(1), computer: r.get(2), taken: taken.into(), until: until.into() }
}
