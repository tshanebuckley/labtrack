# Setting up the lab's server

Half an hour, once, by whoever administers the lab's computers. Everything here has been run
against a real PostgreSQL 16; the SQL is copied from a working setup rather than written from
memory.

labtrack works perfectly well with no server at all — this is for a lab where more than one person
needs to see the same experiments.

## What labtrack needs of it

- **PostgreSQL 14 or newer.** It uses `gen_random_uuid`, `jsonb` and advisory locks, all of which
  are older than that.
- **A login role for each person**, not one shared account. Who holds an experiment is taken from
  `current_user`, which the client cannot forge, and that is the whole of the lease's security. A
  lab that shares one account has no leases, only a convention.
- **A database owned by a group role** that each person belongs to. The first labtrack to connect
  builds the tables; it hands them to the database's owner so everyone else can use them.
- Somewhere around **a gigabyte**. An event is a small JSON row; 67 entries of the demo data come
  to well under a megabyte.

## Where to put it

| | Cost | Suits |
|---|---|---|
| A PostgreSQL on a machine the lab already has | nothing | a lab with a server room and someone who patches it |
| A small managed instance (DigitalOcean and the like) | about $15 a month | most labs |
| A free managed instance (Neon, Supabase) | nothing | trying it with real people before spending |

The free tiers idle off — Neon's compute sleeps after about five minutes and Supabase pauses a
project after a week — which labtrack survives, because it reconnects when it finds a connection
gone and keeps a write-ahead log while it cannot reach the server. Expect the first action after
lunch to take a moment longer.

On a managed instance, prefer the **direct** connection string to the pooled one. labtrack holds a
single connection per laptop, so a pooler buys nothing, and a pooler in transaction mode has to be
configured for prepared statements or every write fails with `prepared statement "s0" does not
exist`. Where there is no choice, a pooler works: labtrack is tested against PgBouncer in
transaction mode with `max_prepared_statements` set, and every write sets what it needs inside its
own transaction rather than relying on the session.

## Making it

As an administrator, connected to the server:

```sql
-- The lab itself. Nobody logs in as this; it exists to own things.
CREATE ROLE a_whole_lab NOLOGIN;

-- Without this the next line fails with "must be able to SET ROLE a_whole_lab".
-- PostgreSQL 16 makes whoever creates a role its administrator but does not let them
-- act as it, and handing a database to a role means acting as it. A superuser does not
-- need this line; a managed provider's administrator role is not a superuser, so it does.
GRANT a_whole_lab TO CURRENT_USER;

-- The database, owned by the lab rather than by a person who may leave.
CREATE DATABASE labtrack OWNER a_whole_lab;

-- One per person. The name is what their colleagues will see on a held experiment,
-- so use the initials or the name the lab already uses, not 'user1'.
CREATE ROLE sb LOGIN PASSWORD '…' IN ROLE a_whole_lab;
CREATE ROLE ld LOGIN PASSWORD '…' IN ROLE a_whole_lab;
```

Then the first person opens labtrack, fills in the lab's server in Settings and presses Connect.
That builds the tables and shares them with `a_whole_lab`. Everyone else connects afterwards and
finds a database ready for them.

To add someone later, the `CREATE ROLE … IN ROLE a_whole_lab` line is the whole of it.

### On Neon

The free plan does this fine. Work in the Neon console's SQL editor as `neondb_owner`, which has
the CREATEDB and CREATEROLE rights the script needs and is not a superuser, which is why the
`GRANT` line above is not optional there. Then in labtrack's settings:

- **Host** the project's host, and prefer the one **without** `-pooler` in it.
- **Database** `labtrack`, **User** that person's role, **Port** 5432.
- **Encrypted** on, **Certificate** left empty: Neon's certificate is signed by a public authority,
  which labtrack already trusts. Tested both ways — with the authority in the machine's store it
  connects with no file named, and without it the handshake is refused, so a made-up certificate
  still gets nowhere.

Compute sleeps after about five minutes of quiet, so the first action after a break waits a moment
while it wakes. Watch the compute-hours if the lab leaves labtrack open all day; moving to the
paid tier is a billing change, not a migration.

### If a lab already has a schema from an older labtrack

Any version before this sharing existed left the tables belonging to whoever connected first. The
fix is to open labtrack once as that person, which now shares them; or, as an administrator:

```sql
GRANT ALL ON ALL TABLES IN SCHEMA public TO a_whole_lab;
GRANT ALL ON ALL SEQUENCES IN SCHEMA public TO a_whole_lab;
```

## Filling it in on a laptop

Settings → The lab's server. The fields are separate on purpose; nobody should have to write a
libpq connection string by hand.

- **Host** and **Port** as the provider gives them.
- **Database** `labtrack`.
- **User** that person's own role.
- **Encrypted** on for anything that leaves the building. A managed provider requires it. If the
  provider gives a certificate authority file, point **Certificate** at it; without one, labtrack
  will not accept a self-signed certificate, which is the point.
- **How long an experiment stays checked out** can be left alone to begin with. The defaults are
  four hours for imaging, three for a plaque assay, two for qPCR, BCA, slides, coverslips and OCT
  blocks, and half an hour for everything else.

Press **Connect**. It should say *Connected as sb, from <the laptop's name>*. Then **Send
everything up**, which pushes what that laptop already has.

Do that on one laptop and check the entry count before letting the rest of the lab connect.

## Checking it

```sql
SELECT count(*) FROM events;                                   -- what has arrived
SELECT track, holder, computer, until FROM leases ORDER BY until DESC;  -- who has what
SELECT now();                                                  -- the time labtrack trusts
```

Times are stored in UTC throughout. Each laptop shows them in its own time zone and takes the true
time from the server, so a laptop with a wrong clock shows the right times rather than spreading
them.

## A word on backups

labtrack's event log is append-only, so a backup is worth more than it usually is: restoring one
loses only what happened since, and nothing is overwritten in place. A managed provider does this
for you — check it is on, and that you have restored one at least once. On your own machine,
`pg_dump` nightly to somewhere that is not that machine.
