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

```
labtrack server set-up --url "<the administrator's connection>"
labtrack server add-user sb
labtrack server add-user ld
```

That is the whole of it. `set-up` makes the lab's role, a database the lab owns, and the tables
inside it; each `add-user` makes one person and prints a password to hand them, which is not
stored anywhere and is not shown again. `--ask` instead asks for one at the terminal without
putting it on the screen.

The connection can be a `postgres://` URI, as a managed provider gives it, or the keyword form.
Putting it in `LABTRACK_PG` instead of passing `--url` keeps the password out of the shell's
history.

The download is a plain binary on every platform — nothing is bundled or installed — so an
administrator runs it from wherever they put it: `./labtrack server set-up …`.

It is safe to run more than once, and safe to run against a database that already exists: a
database somebody made by hand — in a provider's console, say — belongs to them, and set-up hands
it to the lab, because otherwise every table built in it would be theirs and the lab would work for
one person only. It reports who the tables really belong to, read back from the database, rather
than who they were meant to belong to.

### What it does, for anyone who would rather read it first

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

-- Then, inside that database and acting as the lab, labtrack builds its tables, so that
-- every one of them belongs to a_whole_lab and none of them to a person.

-- One per person. The name is what their colleagues will see on a held experiment,
-- so use the initials or the name the lab already uses, not 'user1'.
CREATE ROLE sb LOGIN PASSWORD '…' IN ROLE a_whole_lab;
```

Names and passwords are quoted by PostgreSQL's own `format('%I')` and `format('%L')` rather than
by escaping code in labtrack, and a name that would need quoting at all is refused with a sentence
instead. One caveat worth knowing: a server with `log_statement = all` records the `CREATE ROLE`
line, password included, as it would for any client. On a managed provider that log is the
provider's to see.

## Afterwards

```
labtrack server add-user ab                 someone joining
labtrack server remove-user ab              someone who has left
labtrack server remove-user ab --suspend    someone on leave: the role stays, it just can't sign in
labtrack server back-up --to lab.dump       the whole database, with pg_dump
```

`remove-user` keeps every entry they ever wrote — who wrote one is stored as text and the events
table refuses deletions outright — and frees anything they were still holding, which would
otherwise keep the rest of the lab out until it lapsed. It is one transaction, so a refusal part
way through leaves nothing changed. `--suspend` is the one to reach for when somebody may come
back: `ALTER ROLE ab LOGIN` lets them in again.

`back-up` uses PostgreSQL's own `pg_dump` in its custom format, and checks first that the
`pg_dump` on the machine is not older than the server, because an older one refuses a newer server
and that is a poor thing to discover at the end of the day. Read one back with
`pg_restore --dbname <connection> lab.dump`; it carries the tables, the entries and the trigger
that keeps entries from being changed.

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

## About Encrypted, which is stricter here than you may expect

When Encrypted is on, labtrack checks the server's certificate **and** that the name on it is the
name it connected to. `psql` at `sslmode=require` checks neither — it encrypts and asks no
questions — so labtrack will refuse connections that `psql` makes happily. Three consequences,
each of which has been tested against a real server rather than reasoned about:

- **On a managed provider, there is nothing to do.** The certificate is signed by a public
  authority the machine already trusts, so leave Certificate empty. Verified both ways: with the
  authority in the machine's store it connects with no file named, and with it removed the
  handshake is refused.
- **On your own server with a self-signed certificate, you must give labtrack the certificate**,
  even though `psql` connects without it and will tell you the server is fine. Put its path in
  Certificate, or `sslrootcert=` in the connection.
- **Connect by the name on the certificate, not by an address.** A server whose certificate says
  `lab-db.example.ac.uk` is refused at `10.0.0.5`, where `psql` with the same certificate gets in.
  The error is a TLS handshake failure and does not say that the name is the problem, so it is
  worth knowing in advance.

None of this applies with Encrypted off, which is the right setting only when the database is on
the same machine or reached over a socket.

## A word on backups

labtrack's event log is append-only, so a backup is worth more than it usually is: restoring one
loses only what happened since, and nothing is overwritten in place. A managed provider does this
for you — check it is on, and that you have restored one at least once. On your own machine,
`pg_dump` nightly to somewhere that is not that machine.
