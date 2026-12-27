# A shared backend, and checking an experiment out

labtrack keeps a lab's work in SQLite beside the person using it, and several people already share
through GitHub, pushing and pulling entries and merging with Keep mine or Keep theirs. That works
because entries are append-only and a graph is rebuilt by replaying them: two people who worked
apart can both be right, and the merge settles it afterwards.

A lab that wants one place for its data instead — Postgres on a server everyone reaches — needs
something the GitHub path does not have: a way to stop two people editing the same experiment at
the same time, rather than only reconciling it once they have. This is the design for that. Nothing
here is built yet; it is written down first because it decides how the store is shaped.

## What stays

Local-first stays. A Postgres backend is an option a lab turns on, not a replacement: labtrack has
to keep working on a laptop with no server, because a tissue culture room is not always on the
network, and because losing the server should not stop the bench.

So Postgres is a second backend behind the same model, not a different model. Entries stay
append-only, ids stay UUIDv7, and a graph is still rebuilt by replaying its entries.

## What is checked out

**A tracking graph.** That is the unit entries belong to, the unit the merge already works on, and
the unit a person thinks of as "my experiment".

A lease says who holds a graph, from when, and until when. While it is held:

- the holder writes entries to that graph;
- everybody else sees it, in full, read-only;
- the holder can let it go, and it also lapses on its own.

A lease renews while the holder is working, so it does not lapse under someone mid-experiment. It
lapses after a quiet period, so a laptop closed on Friday does not hold a graph all weekend.

### What happens when it lapses with work in hand

The work is kept and reconciled, not thrown away. Entries written while the lease was alive are
already the holder's; entries written after it lapsed are reconciled on return with the same Keep
mine / Keep theirs the GitHub path uses. This is the honest position: labtrack allows working
offline, so a lease can reduce conflicts but can never guarantee exclusivity, and the merge has to
stay as the backstop. A design that pretended otherwise would lose somebody's afternoon.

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

## Open, and worth settling before building

1. How long a lease lasts untouched, and whether a person can take one that has lapsed while its
   holder is offline and still working.
2. Whether a lab wants both backends at once — a laptop that syncs to Postgres when it can reach it
   — or whether turning the server on means the server is the only copy.
3. Whether the server should also hold the module pins, so everyone runs the same analyses, or
   whether that stays per-computer as it is now.
4. Who may take a lease away from someone else, which is a question about the lab, not the software.
