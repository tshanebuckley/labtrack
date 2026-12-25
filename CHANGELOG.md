# Changelog

## 0.12.0

- **Several graphs in one figure.** *One figure* on the Analyses screen draws every graph of a run into a single
  lettered figure — fold change as A, the ΔΔCt it came from as B, ΔCt as C — saved as one SVG, TIFF or PNG.
- They cannot be panels of one graph, because panels share a value axis and these share nothing: a fold change
  counts in powers of ten from 1, a ΔΔCt linearly from 0 and below. Each is drawn as its own graph and the figure
  places them, at the same scale, so nothing is redrawn or resampled.
- What the parts say alike is said once: a heading repeated over each becomes the figure's, and the notes under
  them go into the caption with the letters they are for — *A, mean ± SD of three biological replicates. B, C, SD
  across the biological replicates.* — which is how a journal writes it and how a figure stops looking pasted
  together.
- Parts sit side by side while each stays at least 55 mm wide, and wrap to another row after that.

## 0.11.0

- **labtrack names no program it hands things to.** `recap.json` and the mapping behind it are gone: labtrack no
  longer knows another application's field names, nor which of them it wants. What goes out is what a slide *is*,
  in labdomain's vocabulary — the same document its QR codes hold.
- **Staining > Stained** keeps its batch export, now *Metadata file*: the labdomain document for the ticked slides,
  written as JSON (which is also YAML), with each item's `code` the one that appears in its images' file names.
- Nothing is lost by the change, only moved. Values that were handed over ready-made — hours and days post
  infection — are now worked out by whatever reads the file, from an exposure's `from` and the item's `fixed`,
  both of which the document has always carried. The demo's slide still comes to 96 hours.
- A lab that kept its own `library/recap.json` no longer needs one; the file is ignored.

## 0.10.1

- **What labtrack carries is read off disk when it is built.** `build.rs` walks `library/modules/` and writes the table
  itself, where before it was typed out by hand: a file added to a module and forgotten shipped a module that was quietly
  incomplete, and incomplete in a way the pin could not catch, because the pin is made from that table. A module folder
  with no `module.yaml` now stops the build instead of shipping.

## 0.10.0

- **Everything a graph is made of is a module now**, not just the analyses. A module is a folder of related files that belong
  together — conditions, vessels, samples, graph templates, and an analysis where it has one — installed under
  `library/modules/<id>/` with one `pin.yaml` and moved up as one piece. The qPCR, BCA and plaque modules each carry their
  run, their graph template and their analysis, and say they are built on `core`.
- **`core` goes in by itself on a first run**, so labtrack tracks organoids and cell cultures out of the box. The other three
  are offered with tickboxes under **Settings > Modules**; an upgrade from 0.9 keeps whatever was installed and puts the rest
  of what labtrack carries in beside it.
- **A graph records what it was started under.** Starting one writes down the commit of every installed module, so a node
  can be traced to the exact definitions it was made with, however far the library has moved since — the same way a result
  already records the analysis that worked it out.
- Every file of a module is hashed, not just the WebAssembly: a module changed under labtrack's feet is noticed. Moving one
  up wipes its folder first, so a file deleted upstream is deleted here. `core` cannot be taken out, nor can a module that
  another one needs.
- The lab's own files keep their plain `conditions/`, `vessels/`, `samples/` and `graphs/` folders beside `modules/`, read
  after the modules, so no upgrade can overwrite them and a lab's file still replaces a module's.
- Conditions carry an `order`, so medium, infection and treatment stay in workflow order now that they arrive as module files.

## 0.9.0

- **Every analysis is pinned to a commit.** `pin.yaml` beside each one names the repository, the commit and the
  folder it came from, and carries git's own hash of the module, so a file changed under labtrack's feet is
  noticed and not run. A branch is never followed: a branch moves, and a number in a paper must not.
- **Every result says what worked it out**, down to the commit, and keeps saying it for ever. Install a newer
  analysis and labtrack says so on the old result; working it out again records a second entry beside the first,
  which is left exactly as it was.
- **Nothing is built in any more.** labtrack carries its three analyses as an installer's payload: on first use
  they are offered with tickboxes, any can be left out, and installing one writes it into the library pinned to
  the labtrack commit it was built from. A build whose analyses were not committed says so rather than naming a
  commit the module doesn't match.
- **Analyses from a repository.** **Settings > Analyses** installs one from a module repository on GitHub, at the
  commit you name or at the newest. *Check for newer* asks the module repositories and installs nothing; where
  something is on automatic, labtrack asks by itself every few hours and still waits to be told before it
  installs. Moving up is always a click.
- An analysis can be taken out. What it worked out stays recorded and readable, pin and all; the run is still
  listed, and says which analysis is missing.
- labdomain 0.3.0: a file can be read at one commit, in bytes, and a path's newest commit asked for.

## 0.8.0

- **Counting by eye.** *Count by eye* lays out an empty plate the shape of the one the run was done on — rows
  lettered, columns numbered — and the counts are typed straight into the wells. Enter moves to the next well and
  Shift-Enter back, so a plate is counted without the mouse. What is typed is what is recorded.
- **Names on the figure.** Each condition above the charts is a box: type another name and the figure says that
  instead. The condition's own words are untouched and stay the key to everything, so a renamed axis is a label,
  not a correction; ↺ puts it back. The names are recorded with the analysis, and changing one makes the analysis
  worth recording again.

## 0.7.0

- **Figures for a paper.** A bar chart is now drawn as SVG, and what is on the screen is the very file that is
  saved: *SVG*, *TIFF* or *PNG* under each chart. The SVG is the one to send a journal; the TIFF is drawn at
  300 dpi and says so in the file. Figures go to `figures/` beside the data.
- **The bars stand up.** Conditions run along the x axis and the value up the y axis, with the figure sized to
  what is in it or held to 85, 120 or 180 mm — one journal column or two. Long condition names wrap, or lie at an
  angle where there is no room. The colours are Okabe–Ito, which hold apart in greyscale and for colour-blind
  readers. A graph holding one condition is headed with its name instead of repeating it under the axis.
- **BCA: how much to take.** Under the standard curve there is a slider along the concentration axis, with a box
  to type into, both held to the curve's own range. Choose a concentration and labtrack says, for each lysate,
  how much of it and how much buffer make that concentration in the loading volume.
- **Plaque assays.** A plaque assay plate is a run of its own, with supernatants of any study on it. Wells of the
  same supernatant and dilution are averaged and turned into PFU/mL; where more than one dilution is countable
  their titres are averaged in powers of ten, because a titre is a ratio. Three wells of each dilution and 250 µL
  a well is the usual and both are settings, as is what counts as countable (5 to 150 plaques) and whether they
  are PFU or FFU. *TNTC* in a well is read as what it means. A well that had no virus and has plaques is said so.
- **Supernatant** is a sample like any other: taken off a well or dish, stored, and carrying its conditions with
  it. Graph templates `culture@3` and `organoid@3` add it; older graphs keep the version they started with.
- A condition that one sample was never under now tells it apart from the others ("No treatment"), rather than
  falling back to the study's name.

## 0.6.0

- **Analyses.** A new screen. Pick a run, load the file the instrument wrote (`.xlsx`, `.xls`, `.ods`, `.csv`, `.tsv`, `.txt`), and the whole
  file is shown as it came, every row and column, header block and all.
- **Marking the cells.** Click a cell, or Shift-click to take a run of them, and say what they are. A field that counts on numbers the cells
  1, 2, 3 in the order they lie, which is how one cDNA's technical replicates are told apart. A cDNA is picked from the samples that went
  into the run, so it carries its conditions with it.
- **qPCR.** ΔCt against the reference genes, ΔΔCt against a control condition, and the fold change 2^−ΔΔCt; or copies and the efficiency from
  a standard curve. Each cDNA is one biological replicate. The control condition is found by name (Mock, untreated…) unless it is set, and the
  conditions that differ between the run's cDNAs make the groups.
- **BCA.** The standards make the curve (straight or bending), the blank comes off every reading, and each lysate's concentration is read back
  off it and multiplied by its dilution. A lysate read at several dilutions is charted at each, so that they can be seen to agree. With a
  target amount it also says how much of each lysate, and how much buffer, to load.
- **Charts.** A bar for each condition with its error bar and a point for every biological replicate, lying on their side so a condition's
  name can be read off the y axis. One graph to begin with; each condition can be moved to a graph of its own, put back with others, or
  hidden. A fold change is drawn in powers of ten, or straight.
- **Analyses are plugins**, WebAssembly modules with a YAML declaration, in `library/plugins/`. A lab's own go beside the two built in, and
  need no new labtrack. The analysis is recorded as an entry holding the file as imported, what each cell was said to be, and what came of it,
  so it can be read again years later exactly as it was.
- Example files to try it on are in `examples/`.

## 0.5.0

- **GitHub.** Graphs, modules (conditions, vessels, samples) and graph templates are shared through repositories, any number of them, private or
  public, each for one of these (**Settings > GitHub**). Only what one side is missing is exchanged.
- Above each graph: where it is shared, **Automatic**, and **Push now**. Nothing goes to GitHub until a graph is shared.
- **Several computers.** Each has a letter in its new codes (`SL-A0012`). Entries of two computers are merged; when they don't go together,
  labtrack shows which, and one person decides for all.
- A file of 0.4 is copied to `backups/` and opened as it is; 0.4 can't open it afterwards.

## 0.4.0

- **Plans.** A passage, condition, sample, staining or run can be planned: choose *Planned* in its dialog. It is drawn dashed, changes no
  counts, and more can be planned on it. *Record it as done* opens it filled in, to change what was done otherwise; the plan stays readable.
- **cDNA** from RNA lysates, and **qPCR runs** with cDNA of any studies. A run is a graph of its own, linked from theirs.
- **Search on three levels:** the graph type in the list; a filter by condition, days and IDs above a graph, with counts; and a Search
  screen for everything, down to the fields of conditions, with CSV and saved searches.
- **Graph templates** in YAML, with versions. A graph keeps the version it was started with until it is updated. Graphs of 0.3 have version 1;
  *Update to template v2* gives them cDNA.
- SQL tables are made from the entries, one per step and template version, in the same file.
- Vessels and samples are YAML too. JSON files are still read. **A sample of the lab's own now has to be listed in a graph template.**
- cDNA and other samples made of a lysate have the age and time post infection of the day the lysate was made.
- A file of 0.3 is copied to `backups/` and opened as it is; 0.3 can't open it afterwards.

## 0.3.0

- **Labels.** Ticked slides or tubes are shown as a QR code that LabelForge scans to print a label for each, with all their details.
- The samples table has tick boxes.

## 0.2.0

- **Times.** Every entry has its time as well as its day. recap gets hours post infection worked out from them.
- **Storage units** with an ID, a name and a temperature. Samples are stored in a unit, a box and a position; OCT blocks, lysates and
  frozen vials need the unit and box when they are made.
- **Active and completed studies.** Find looks at conditions, stains, codes, places and notes, and says what the other list has.
- The staining sheet is L, M, R, as in LabelForge, and any of them can be left out.
- A file of 0.1 is copied to `backups/` and opened as it is; 0.1 can't open it afterwards.

## 0.1.0

First version: organoid tracking (source, passage, fixation), cell cultures in dishes, flasks and 6, 12, 24
and 48-well plates with every well tracked, samples (fixed organoids, OCT blocks, slides, coverslips, protein and
RNA lysates, imaging, frozen vials), staining sheets, metadata for recap, and tracking graphs in and out.
