# A shared backend, and checking an experiment out

For putting one up, see [setting-up-the-server.md](setting-up-the-server.md).

labtrack keeps a lab's work in SQLite beside the person using it, and several people already share
through GitHub, pushing and pulling entries and merging with Keep mine or Keep theirs. That works
because entries are append-only and a graph is rebuilt by replaying them: two people who worked
apart can both be right, and the merge settles it afterwards.

A lab that wants one place for its data instead — Postgres on a server everyone reaches — needs
something the GitHub path does not have: a way to stop two people editing the same experiment at
the same time, rather than only reconciling it once they have. This is the design for that, written
down before the building because it decides how the store is shaped.

## Where the data really is

**When labtrack can reach the server, the server is the data.** Entries are written there, and that
is what everyone reads. Local mode is not a second opinion; it is what happens when the network is
down, which in a tissue culture room it will be.

The laptop keeps a SQLite copy written through: every entry written to the server is written to the
local file as well, so the copy is always as current as the last thing that happened. What it keeps
a copy of is **what that laptop has leased** — at least that, and it may hold more.

That gives a rule worth saying out loud, because it will surprise somebody otherwise:

> You can work offline on the experiments you had checked out when the network went. Anything else
> is readable only as far as the laptop happens to have a copy, and cannot be added to.

Checking something out is therefore also how you say "I am taking this to the hood with me".

### Not CRDTs

This is batch work — a person spends an afternoon on a plate, then writes it up — not many hands on
one document in the same second. Conflict-free replicated types would buy simultaneous editing that
nobody here is asking for, at the cost of a data model that is hard to reason about and hard to
explain to the person whose lysate went missing. Leases plus the merge already in labtrack are the
right size for the problem.

The merge stays underneath for the case leases cannot cover: a laptop that went offline holding a
lease, and a server that lapsed it meanwhile.

## What is checked out

**A tracking graph.** That is the unit entries belong to, the unit the merge already works on, and
the unit a person thinks of as "my experiment".

A lease says who holds a graph, from when, and until when. While it is held:

- the holder writes entries to that graph;
- everybody else sees it, in full, read-only;
- the holder can let it go, and it also lapses on its own.

### How long a lease lasts

A lease renews while its holder is working, so the question is only how long it survives being left
alone — long enough that counting a plate by eye does not lose it, short enough that a laptop shut
on Friday does not hold an experiment all weekend.

The time belongs to the step being worked on, because the steps differ: taking a lysate is minutes,
reading a 96-well plate into a qPCR run is an afternoon. So it is configurable per step, with
defaults that suit the bench:

| Step | Untouched for | Why |
| --- | --- | --- |
| (anything not named) | 30 min | Long enough to be interrupted, short enough to free a graph. |
| imaging | 4 h | A microscope session is one long sitting. |
| plaque assay | 3 h | Counting by eye across a 24-well plate, twice. |
| qPCR run, BCA plate | 2 h | Importing a plate, checking it, naming what each well is. |
| slide, coverslip, oct block | 2 h | Sectioning and staining run long and are hard to leave. |

These are starting values, meant to be changed: they live in the configuration, per step, and a lab
that finds them wrong should move them rather than work around them.

### What happens when it lapses with work in hand

The work is kept and reconciled, not thrown away. The merge that labtrack already has settles it
with Keep mine or Keep theirs. This is the honest position: a laptop can be offline and still
writing, so a lease lowers how often two people collide but cannot promise they never will.

### Taking a lease from someone

A **server administrator** can, and nobody else. A lease held by a laptop that is offline and still
being written to is exactly the case where taking it will cost somebody a merge, so it is a decision
for a person who can ring the holder, not a button for whoever wants the experiment next.

## Granularity: why a lease does not lock the samples

This is the part that matters for overlap, and most of it already exists.

A sample lives in the graph it was made in, and another experiment uses it by referring to it: an
entry in *that* experiment's graph carries a link to the sample's graph and node. Running a qPCR on
nine lysates from somebody else's plate writes entries to the qPCR graph, not to the plate's.

So the rule falls out: **a lease covers changing a graph, not using what it made.**

- Reading a graph, listing its samples, referring to one as an input to another experiment: free,
  no lease, whoever holds the source.
- Changing the source itself — discarding a tube, using it up, moving it to another box, recording
  a reading on it: that writes to the source graph, so it needs that graph's lease.

A plate's lysates and slides therefore become available the moment they exist, which is what keeps
overlap small: the person who made the plate holds the plate, and everyone else gets on with what
they took from it. Two people wanting the same tube is a real conflict about a real object, and the
lease is the right place for them to find that out.

What this does not solve, and should not pretend to: two experiments can each take half of a tube
that only has enough for one. That is a counting problem, which labtrack already tracks, not a
locking one.

## The tables

Roughly, and to be settled when it is built:

    tracks     (id uuid pk, kind text, template int, name text, started date, by text, ...)
    events     (id uuid pk, track uuid, seq bigint, at timestamptz, by text,
                action jsonb, voided_by uuid null, unique (track, seq))
    leases     (track uuid pk, holder text, computer text,
                taken timestamptz, until timestamptz)
    computers  (id text pk, name text, last_seen timestamptz)
    modules    (track uuid, module text, commit text)   -- the pins recorded at graph start

`events` is the whole of it; everything else is either what a graph is or who is holding it. A write
is an insert into `events` that the server refuses unless the caller holds a live lease on that
track, which makes the lease a real check rather than something the app politely observes.

The per-step tables the query page uses (`tables.rs` builds them from each step's fields, now in
both phases) are derived, and on a server they are rebuilt from `events` rather than carried about.

## What changes in the code

SQLite is already well contained: `store.rs` and `tables.rs` hold nearly all of it, `query.rs` and
`sync.rs` touch it barely, and `Store` has seventeen public methods. The work is to make those
seventeen a trait, leave today's SQLite as one implementation, and add Postgres as another. The
awkward part is not the trait but the SQL: `tables.rs` writes dialect-specific statements, and the
query page builds filters on top of them.

The lease is new in either backend. It has no meaning on a laptop with one user, so it lives beside
the store rather than in the event log: a lease is not something that happened to an experiment, it
is who is holding it now, and it should not be replayed for ever after.

## The module pins

An instance carries its own module pins — which analyses, at which commits — so a graph started on
the laptop and a graph started on the server agree about what a qPCR calculation is. The pins are
part of the instance rather than of the computer, which is what makes two people's results
comparable without anyone checking.

## What is built

`crates/server` is the backend itself, against a real PostgreSQL:

- the tables above, built by migrations that several labtracks starting at once can run safely,
  since the lab opens its laptops within a minute of each other every morning;
- taking, renewing, giving back and taking over a lease, with the renewal keeping the checkout it
  already had rather than starting a new one;
- writing entries, which only goes in while the graph is checked out to that person on that
  computer, and reading them back to replay;
- the pins a graph was started with.

The refusal is the database's, not labtrack's. A trigger on `events` checks the lease before an
entry goes in, so a labtrack that forgot to ask, a script, or somebody at a psql prompt all meet
the same answer. There is a test that goes around the Rust entirely and writes straight at the
table to prove it.

### Who a person is, is the role they signed in as

The holder of a lease is the PostgreSQL role, read from the connection with `current_user`, and
never a name the client supplies. This is the whole reason there is no server in front of the
database: a middle tier would be there to establish who is asking, and PostgreSQL has already done
that at sign-in. A client that announced itself as a colleague would only be announcing it to
itself.

So a lab gives each person a role. The computer is still the client's own word, which is safe
because it only tells a person's own two machines apart; claiming a different one costs them their
own lease and nobody else's.

### Reaching it

The URL is the ordinary libpq one, and TLS is asked for the ordinary way: `sslmode=require`, and
`sslrootcert=` naming the provider's certificate, which is how a hosted PostgreSQL hands one out.
A hosted database signs its certificate with its own CA rather than a public one, so without that
file the connection is refused — by us, before anything is sent. `sslmode=disable` exists for a
socket on the same machine, which is the only place it is reasonable.

`Server::encrypted` says whether the connection that was made is in fact encrypted, because the
difference is not visible anywhere else, and a lab should not have to take the client's word for
it.

`labtrack_core::lease` holds the lease itself and the quiet times, which the app needs whichever
backend is underneath.

### Connections

A `Server` is one connection. There is no pool of them, and for a lab there needn't be: six people
are six connections, which the smallest PostgreSQL carries without noticing. Pooling is something a
web service with hundreds of brief requests needs.

**A laptop that slept comes back.** The connection is gone, and the next thing the person does
opens another and goes through with it. Trying again is safe because of what is being tried: an
entry carries its own id and is written with "do nothing if it is already there", and taking,
giving back and reading a lease say the same thing the second time as the first. The lease itself
survives, because it is a row on the server rather than something the connection was holding.

**The work is on a thread of its own.** `Worker` owns the connection and takes jobs; a caller hands
one over and gets a receiver back at once. labtrack draws its window on one thread, and a query on
that thread would stop the window for as long as the lab's wifi felt like taking.

**It works through a pooler.** A write says which computer it is inside its own transaction, so a
pooler that hands out a connection per transaction — which is what the hosted pooled endpoints are
— cannot take that knowledge away. Nothing at all is kept on the connection between statements.

One thing a pooler does need: PgBouncer must be allowed to track prepared statements
(`max_prepared_statements`), because the client prepares them and a pooler that cannot follow them
hands back `prepared statement "s0" does not exist`. It is on by default on the hosted endpoints,
and PgBouncer has supported it since 1.21.

### Writing: the log comes first

An entry is written down as owed before it is sent, and only taken off that list once the server
has it. So a save cut in half — a lid closed, wifi dropped between one and the other — leaves the
entry on the disk and leaves plain what still has to go. The next push finishes it, and the server
taking an entry it already has is not a failure, so a save that got through and was never
acknowledged settles itself.

The three answers a server can give are kept apart, because they are not alike:

| | what happens here |
| --- | --- |
| **taken** | written into the graph, and nothing is owed |
| **out of reach** | written into the graph, and still owed: the person carries on |
| **refused** | written nowhere at all |

That last one is the point of telling them apart. A refusal means the server understood and said
no — the experiment is checked out to somebody else — and a record of something a person was not
allowed to do is worse than no record, because no merge afterwards can mend it. Where it is not
clear which has happened, the answer is out of reach rather than refused: keeping an entry nobody
wanted costs a retry, while discarding one that was only delayed costs somebody their afternoon.

**Starting a graph checks it out.** A graph cannot be checked out before it exists, since starting
it is what gives it its name, so whoever starts an experiment is given it. That is a separate step
from writing the first entry, and it is the only time it happens.

### The clock is the server's

Times are kept in UTC and read in the zone the computer is set to, so a lysate taken at eight in
the evening in New York is on that evening's date and not the next morning's in London. The zone
is the machine's business; the moment is not.

**What time it is comes from the server.** On connecting, labtrack asks it and keeps how far this
machine is out, and every entry afterwards is stamped by that. A laptop whose clock is a day
behind would otherwise file a day's work on the wrong day with nothing in the record to say so.
With no server there is nothing better than the machine's own clock, and then it is used.

### In the app

Settings has the lab's server a field at a time — machine, port, database, who you sign in as,
whether it is encrypted and its certificate — because one long line of `host=… user=…` is how
PostgreSQL wants it, not how anybody wants to type it. labtrack picks it up
again when it opens, and a server it cannot reach is not a reason to refuse to start — that is what
working alone is for. **Send everything up** is for a lab that worked on its own first: its graphs
are real work the server has never heard of, so they go up oldest first, each checked out to
whoever sent it.

### Holding, and holding on

Checking a graph out and pushing back when it would lapse are one thing, which is why they are one
method. Starting a graph holds it; writing to it holds it again, further out; and the graph on
screen is held every few minutes while it is open, because somebody counting a plate by eye writes
nothing for an hour and their lease would otherwise lapse under them. How far out depends on the
step: imaging gets its four hours, a lysate its half hour.

That last one is said quietly. A server out of reach is not worth interrupting somebody about
while they are counting.

### Seeing who has it

A graph says above it who holds it: *Yours until 22:27* quietly, or *ld has this until 23:58* in
red. A person sees it before they are refused rather than after. The server is asked at most every
half minute, since this is read while the window draws, and only while a graph is open.

The times are set in Settings, a step at a time, named as the lab names them.

### The lab's defaults

A lab shares one set of answers for the fields labtrack cannot sensibly fill in and the lab can —
which microscope, which plate reader, the kit they buy. They live on the server, in `defaults`,
keyed by the field they answer as `<condition>.<field>`, signed by whoever set them, taken from
`current_user` like everything else here.

A laptop learns them when it connects and keeps them, so the fields go on being filled in when the
server cannot be reached: a microscope does not move because a cable did. What a person sets for
themselves is kept on their own machine and wins over the lab's, and clearing it falls back to the
lab's rather than to nothing. Last of all comes whatever the module file suggests, which is where
labtrack's own defaults live.

Nothing in the settings screen writes them yet; they are set through the server.

### Not built yet

- The app holds a `Server`, not the `Worker` that exists for the purpose. With writing server-first
  — which is what was asked for — a `Worker` would not make a write any quicker, since the point of
  server-first is to wait for it; what it would buy is the asking after a holder and the renewing
  getting off the drawing thread. Both are throttled to the point where they are hard to notice,
  which is why this has not been done rather than any difficulty in doing it.
- Writing waits for the server, which is what was asked for. It is a round trip per entry, so it
  will be felt on a slow connection. The write-ahead log is what makes that safe rather than quick:
  nothing is lost, but nothing is hidden either.

## Still to settle while building

1. What the server does with a lease whose holder has been unreachable for days: lapse it quietly,
   or keep it and let an administrator decide.
2. Whether a laptop may hold a copy of graphs it has not leased, for reading on a train, and how
   much it should keep by default.
