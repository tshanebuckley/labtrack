# Conditions, as medium and what goes into it

The design of record for how a culture's conditions are kept. Settled in discussion; not built yet.

## What this replaces, and what it does not

Conditions are already events, and already close to the right shape. `Applied` carries the targets
it covers, so one entry already covers a whole plate; `replaces` already means "this medium ends the
one before it"; `stain` already separates what a culture was exposed to from what was done to it
afterwards; and `Withdrawn` already points at the application it ends.

What is missing is that all of it is strings and loose records. There are no amounts, so nothing can
be worked out: not a concentration, not an MOI, not whether two wells had the same thing done to
them. So this is an evolution of `Applied` rather than a new subsystem, which matters for a reason
that has nothing to do with tidiness: **the log is append-only and every event a lab has already
recorded must go on replaying forever.** Whatever is built has to leave those events meaning exactly
what they meant when they were written.

## What was decided

**Reagents are library entries, not typed text.** An addition names a reagent that the library
knows, and the library entry carries what the maths needs — a molar mass where there is one, a
default stock concentration, the units it is normally handled in. Typed text gives five spellings of
DMSO and no way to convert g/L to mol/L, and then nothing downstream can be computed at all. This
was the decision that everything else rests on.

**Units are fixed.** A closed set of quantity kinds, each with one canonical unit, parsed and
formatted only at the edges. Free text in a units field would undo the whole feature quietly.

**Volumes are exact by default, with two escapes.** Nominal amounts are allowed where that is the
honest thing to record, and an addition can be marked as not counting towards the total volume —
0.5 µL into 50 mL changes nothing anybody will measure, and pretending otherwise adds arithmetic
without adding truth. Exact by default means the arithmetic is right when it matters; the escapes
mean it does not demand a precision nobody has.

**Wells of the same condition are grouped, not inferred.** The lab says which wells belong
together; labtrack does not decide that two wells match by comparing derived compositions within
some tolerance. Grouping is what people already do on a plate, and inference would be a source of
quiet wrongness for no gain.

**labdomain holds the schema, not the records.** The data model — what a reagent is, what an
addition is, what the units are, the shape of a medium over time — belongs in labdomain's SPEC and
its three bindings, with test vectors keeping them honest. The recorded facts stay in labtrack's
event log where they already are. labdomain is the contract; labtrack is the lab's own history.

## The model

A container — flask, plate, well — has a medium. The medium is the base condition for everything,
and anything else is a module on top of it.

Its state at any moment is derived by replaying the log: a base medium with a volume, then additions
and removals in order. An addition is a quantity of a reagent, either liquid at a stock
concentration or solid by mass. A removal takes volume away: a medium change is a removal and an
addition, which is why `replaces` already exists.

Nothing derived is ever stored. An effective concentration written into a row goes stale the moment
an earlier event is voided or corrected, and then the stored number and the log disagree — which is
precisely the failure an event log exists to prevent. Concentrations, MOIs and compositions are
computed on replay, every time.

Modules sit on medium and declare what they record and what they derive from it. Infection records a
titre and a volume, reads the organoid count, and derives MOI. This is the pattern the analyses
already use — BCA, plaque assay, qPCR are modules — so it is a pattern to follow rather than invent.

### Counts come first

MOI needs a count at a time. Today `Counted { target, count }` hangs a number on an existing target
with no timepoint of its own, so there is nothing for an infection to divide by. Counts becoming
nodes with their own timepoints is a prerequisite for the infection module, not a separate wish.

## Still to settle

### Settled since

**Whole numbers of a small base unit, and the decimals are a setting.** Volumes are kept as whole
nanolitres and masses as whole nanograms: 50 mL is 50,000,000 nL and a gram is 10^9 ng, both
comfortable in a 64-bit integer, and a nanolitre is six decimal places on a microlitre — past any
pipette in the building. How many decimals are *shown and asked for* is configuration, so a lab
sets what is meaningful to it without that choice reaching the arithmetic.

Kept out of floats on purpose. They accumulate error across a long medium history, and — the part
that would actually bite — Rust, Python and .NET do not format floats identically, so the test
vectors meant to keep the three bindings honest would start failing on a last decimal place for no
scientific reason.

**A medium change assumes all of it went.** That is what people do, and asking for a number nobody
measured would mean the entry is either wrong or not made at all. A removal amount can be given
where it was actually measured, so a partial change is recordable without the usual case demanding
arithmetic.

### Still open

**Which kinds, and their canonical units.** Volume (nL), mass (ng), amount (pmol), count, and a
concentration that carries its kind — molar, mass-per-volume, fold, percent — converting only where
a molar mass is known. Titres are their own kind, since PFU/mL and TCID50/mL are not the same
measurement and should not silently convert.

**Whether the derivation lives in labdomain too.** The schema is settled as labdomain's. The
arithmetic is a separate question: iris may well want to know what a well was exposed to in order to
label images, and if Python computes it independently it will eventually disagree with Rust. The
cheap answer is to specify the arithmetic in SPEC.md with worked examples in the test vectors, and
implement it in Rust now and in Python when iris needs it — so a second implementation can be
checked rather than trusted.

**A new event, or more fields on `Applied`.** Optional fields with `serde(default)` is the habit
this codebase already has and the least disruptive, but it leaves one event meaning two things. A
new variant is cleaner to read and leaves `Applied` as the historical record it is. Either way old
events must keep replaying unchanged.

