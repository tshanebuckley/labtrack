# Architecture

Two crates. Arrows point from a module to what it uses.

```
app (GPUI)  ──►  core (no interface)
 shell ─┬─ tracking, plates, samples, staining, settings      the screens
        ├─ detail                                             the panel on the right
        └─ sheet ──► form                                     the dialogs, made from the library
                         │
 make ──► store ──► state ──► event          report ──► state, library
   └────► library ──► condition, wells
```

| Core module | What it does |
| --- | --- |
| `library` | What can be tracked: conditions, vessels, samples and track kinds, from YAML and JSON ([library.md](library.md)). |
| `condition` | LabelForge's condition format: its fields, checks, and text (the same as LabelForge's). |
| `event` | What happened: one dated entry at a time. |
| `state` | How things are, worked out from the events. Every rule is here. |
| `make` | The entries for what a person does (start, passage, take, apply, stain). The dialogs only fill in its structs. |
| `store` | The SQLite file; tracking graphs in and out. |
| `tables` | SQL tables made from the entries, by the graph templates. |
| `query` | Questions about them: the filter above a graph, and the Search screen. |
| `sync` | Graphs, modules and templates exchanged with repositories on GitHub, and merging. |
| `share` | Samples as a labdomain document, for the QR codes LabelForge scans. |
| `report` | The inventory table, CSV, entries in words. |

## Decisions

**Entries are added, never changed.** The database holds one table of events, and triggers refuse any
update or delete. How many organoids remain, or what a well is exposed to, is worked out by replaying a
graph's events in order of date (`Track::replay`). So:

- a correction is an entry too (`voided`): the mistake stays readable and no longer counts;
- an entry can be backdated: a condition applied to a dish *before* a passage also reaches the dishes
  made from it, whenever it is typed in;
- before anything is saved, the graph is replayed with the new entry in it, and the entry is refused
  if the story no longer holds (more taken than there were, a well used after it was used up).

**What is taken carries its history along.** A new dish or sample starts with its source's exposures as
they were that day. What happens to the source later does not reach it.

**A tracking graph is the unit.** Everything that came of one start, by any number of passages, thaws
and samples, has the same `track` id. Every id is a UUID and every event names the database it was first
recorded in (`origin`), so a graph can move whole: `Store::bundle` gives some or all of them,
`Store::bring_in` adds only what is new and refuses a changed entry.

**GitHub is exchanged with, not synced.** `labdomain::github` and `data` do what needs the network, `sync` what changes the store: fetch,
take in, work out what is missing there, push. A push that is refused because someone else was faster starts again from the fetch, so
entries are always checked against everyone else's before they go. The app runs this in the background (`app/src/github.rs`).

**Merging is putting two sets of entries together** and replaying them. If the story doesn't hold, nothing is taken in and the graph isn't pushed: a
`Clash` holds the entries that don't fit, found by adding one side's entries one by one to the other's graph. `settle` takes them back with
`Voided` entries, so that every computer replays the same set and gets the same graph. For that, a correction can be voided too (only
by `settle`), and the same thing corrected or completed twice is no contradiction.

**Codes** have the computer's tag since they are given without asking anyone (`computers/` in the data repository says which are taken). Older codes
have none, so two can be the same: Settings lists them, and a search or a scan shows both.

**When something happened.** An entry has its day and the moment (`at`, with the offset from UTC, so that hours are right across a
clock change). Entries are replayed in that order, those of the same minute as they were recorded. Entries of 0.1
have no time and come first on their day.

**Active and completed.** `Completed` and `Reopened` are entries. After the first, only what is stored can be moved, noted or
discarded; an entry dated before it is still accepted. Nothing is moved or deleted: the screens leave completed studies out.

**Plans are entries.** `Planned` holds the very entry it is a plan for, with the ids and codes of what it will make. Replaying keeps it
aside; `Track::ahead` is a copy of the graph with all plans done, for what is drawn dashed and for planning more. The entry that carries a
plan out names it (`Event::plan`). A plan that no longer fits is kept and says why.

**A run is a graph of its own.** It links to samples of other graphs (`NewNode::inputs`) by their ids, with their code and conditions as they
were, so that each graph can still be replayed, exported and read alone.

**The entries are the record; the tables are made from them.** Each step of a template has a table per version (`step_cdna_v1`) with a
column per field, and a view over all versions (`step_cdna`). They are written with every entry, and made anew when a new labtrack (or
template) needs others: no migration ever touches what was recorded. Conditions stay JSON in `exposures.record`, asked with SQLite's
JSON functions. Any SQLite tool can read the file (while labtrack is closed): `SELECT code, rna, rna_unit FROM step_cdna WHERE age > 70`.

**One window at a time.** The file is locked while it is open. It belongs on the computer's own disk.

**Old and new files.** `PRAGMA user_version` is the schema's number. An older file is copied to `backups/` and
upgraded; a newer one is refused. Add a step to `MIGRATIONS` to change the schema.

**Other programs read labdomain, not labtrack.** What passes between programs is a document in
[labdomain](https://github.com/tshanebuckley/labdomain)'s vocabulary (`lab:1`), a repository of its own with libraries for Rust,
.NET and Python. It holds what a sample is, not how a label looks: that is LabelForge's. All of it is in the QR code, so there is no
pairing, server or shared file. `vendor/labdomain` is a copy of its Rust crate, so that labtrack builds by itself, and
`vendor/labdomain/FROM` names the commit it came from. A copy drifts: this one sat several versions
behind without anything noticing, and had none of the condition vocabulary at all. CI now clones
that commit and refuses a copy that does not match it, so refreshing means updating the files and
`FROM` together. A git dependency on a tag would end the copying, which is the better answer; it
waits on the flake, which would then need an `outputHashes` entry rewritten at every bump.

**Conditions are labdomain's.** `Condition`, `Field`, `FieldKind` and `Choice` come from
`labdomain::forms`, not from labtrack, so a condition file opens the same way in LabelForge. The
names on disk never changed: both programs had arrived at the same spelling (`allowCustom`,
`maxLength`, `detailPrefix`), and the contract took theirs rather than inventing its own, so every
`conditions/*.json` in `library/modules/` is a document of the contract untouched. What stays in
`crates/core/src/condition.rs` is what labdomain has no business knowing: rendering a record as text
and refusing one that is wrong, both of which need a `Library` to follow an `items` field into the
condition its records belong to. They are traits (`Asks`, `Asked`) because the types are another
crate's.

**A module is the unit of what labtrack knows.** Everything a graph is made of — conditions, vessels, samples, graph templates —
and the analysis that works its plate out live together in one folder under `library/modules/<id>/`, pinned to one commit
(`module::Pin`: repository, commit, path and git's own hash of every file) and moved up as one piece. `core` holds the
vocabulary; `qpcr`, `bca` and `plaque` each hold their run, their template and their analysis, and declare `needs: [core]`.
`Library::load` reads the installed modules first and the lab's own loose folders after, so a lab's file can replace a
module's and no upgrade can overwrite it. What labtrack carries is read off disk by `crates/core/build.rs`, which writes
`carried.rs` from the folders under `library/modules/`: a file added to a module is carried without a list to remember,
and a module folder without a `module.yaml` stops the build rather than shipping. `Action::TrackStarted` records the commit of every module installed at the time, so
a node traces to the definitions it was made under.

**An analysis is a plugin, and its answer is an entry.** An analysis is a WebAssembly module with a YAML declaration
(`plugin.yaml` and `analysis.wasm` in a module's folder), run by `wasmi` with a fuel limit and an empty linker: no files, no network, no clock. It is given the
plate as imported, what each cell was marked as, the settings, and the samples that went into the run with their conditions
(`plugin::Job`); it gives back figures, tables and charts (`plugin::Outcome`), which labtrack draws. Nothing in it can decide
what is drawn — that keeps a lab's own analysis from needing a new labtrack, and keeps a stray plugin from reaching the data.

`Action::Analysed` holds all three: the file as it came, the marks, and the answer. The answer is kept rather than worked out
again on opening, because the plugin will change and the numbers in a paper must not. Running it again records another entry;
the first stays, and a wrong one is corrected like any other.

**One cDNA is one biological replicate.** A run links to the samples on it (`Node::inputs`); `analysis::inputs` resolves each
link to its own graph and gathers the conditions it was under, so the analysis never asks a person to retype a condition. The
groups are the conditions that *differ* between the run's samples, unless they are named in the settings.

**Several graphs in one figure.** `figure::compose` places finished graphs, lettered, under one caption. Each is
drawn by `figure::body` into user units at a fixed scale (`MM` of them to the millimetre), so placing one is a
translation and nothing is redrawn or resampled; `figure::draw` is the same body with an SVG around it. A heading
every part shares is hoisted, and each part's `error_name` goes into the caption against the letters it is for.

**One drawing, for the screen and for the paper.** `figure::draw` turns a chart into SVG, and the Analyses screen
shows that SVG rather than a picture of its own, so nothing can look right on screen and come out wrong in a
figure. Saving as TIFF or PNG rasterises the same bytes with `resvg` at the dots per inch asked for, and the TIFF
carries its resolution so a journal can read it. Text is left as text in the SVG, which is what makes it editable
in Illustrator and sharp at any size; it needs fonts at the time it is rasterised, which is why the SVG, not the
TIFF, is the file to send.

**A label is not a correction.** A condition can be shown on a figure under another name (`Analysis::labels`,
keyed by the condition's own words). Nothing else uses the label: the panels, the groups, the tables and the
plugin all go on seeing what the condition says, and the record keeps both. So a figure can read `Acyclovir`
while the entry still says `HSV1 17syn+ MOI 0.1 · Acyclovir 50µM`, and nothing is lost by making a figure
readable.

**A plate counted by eye is a sheet with no file.** `Sheet::typed` is true when nothing was read from a file,
and only then can its cells be typed into — a file that *was* read stays as it came, which is what makes the
record worth having. Such a sheet is laid out as the plate is, lettered down and numbered across, so `well_at`
can say which well a cell stands for.

## Common changes

- **Something new to record about a condition, a sample, a plate size:** a JSON file, no code
  ([library.md](library.md)).
- **A new kind of entry:** a variant of `event::Action`, what it does in `Track::apply`, its words in
  `report::says`, and a dialog in `app/src/sheet.rs`. Give new fields `#[serde(default)]`, so that older entries can be read.
- **A new column in the inventory:** `report::Row` and `report::csv`, then `COLUMNS` in `app/src/samples.rs`.
- **A new kind of sample taken from a vessel:** a YAML file in its module's `samples/` (or the lab's own `library/samples/`), then a new version of each
  graph template that can take it (`culture@3` and `organoid@3` added `supernatant@1`). Old graphs keep the
  version they started with until they are moved on.
- **A new analysis:** `plugin.yaml` and `analysis.wasm` in a module's folder — a new one in `library/modules/`, or a crate in
  `plugins/` for one that ships. The declaration says the kinds of cell (`roles`) and what to ask about each (`fields`);
  `plugins/build.sh` builds the module. Nothing in the app changes.
- **A new module:** a folder under `library/modules/<id>/` with `module.yaml` (id, name, description, version, `needs`) and any
  of `conditions/`, `vessels/`, `samples/`, `graphs/`, `plugin.yaml`. One carried by labtrack also goes in `library/modules/`
  in the source; `module::carried` offers it under Settings.
