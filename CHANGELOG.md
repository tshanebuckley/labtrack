# Changelog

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
