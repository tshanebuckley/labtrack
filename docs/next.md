# Next

What was agreed on 2026-12-24, in this order. (Steps 1 to 3 are 0.4: templates and tables, plans and runs, search. Step 4 is 0.5: GitHub, in labdomain 0.2.)

## 5. LabelForge on that core

- Labels hold the short code (SL-0004) unless set otherwise. Scanning one looks it up in the data repositories.
- **Relabeling:** after staining, scan the slide's original label; the new one is printed with the stains.
- **A series of scans:** scan any number of labels or labtrack codes one after another; they gather in a list and are printed in one go.

## 6. Plugins — done in 0.6

- A calculation is a WebAssembly module in a folder with its YAML, installed from a file or a repository, without a new labtrack. It gets
  data and gives back values, tables and charts, which labtrack draws. It can't reach files or the network.
- qPCR: ΔCt, ΔΔCt and fold change, or copies from a standard curve. BCA: the curve, the dilutions, and the loading volumes.

## 7. Figures and the plaque assay — done in 0.7

- Bar charts standing up, drawn as SVG and saved as SVG, TIFF (300 dpi) or PNG, sized for a journal column.
- A slider under the BCA curve: pick a concentration, and it says how much of each lysate and how much buffer make it.
- Plaque assays: triplicate wells of a dilution series to PFU/mL, 250 µL a well, both configurable.

## 8. Counting by eye and names on a figure — done in 0.8

- An empty plate the shape of the run's, counts typed into the wells, Enter to the next.
- A condition can be shown under another name on a figure; its own words are kept and stay the key.

## 9. Pinned analyses — done in 0.9

- Every analysis pinned to a commit, with git's own hash of the module; an installer that offers them with tickboxes.
- Every result says what worked it out, for ever; a newer one is noticed and installed on a click, never by itself.

## 10. Modules — done in 0.10

- The nodes of a graph are modules too: conditions, vessels, samples and graph templates travel with the analysis that works
  them out, in one folder with one pin, moved up together.
- `core` goes in on a first run, so labtrack works out of the box; the rest are offered.
- A graph records the commit of every module installed when it was started.

## 11. Still to do

- **labtrack and labdomain on GitHub.** Nothing can be checked for newer, and no pin can be verified, until the
  repositories exist: every pin written so far names a commit in a repository that is not there yet. Whether the
  Android library builds is also unknown until the workflow has run once — `ureq` reaches TLS through `aws-lc-rs`,
  whose C and CMake build is the awkward part of cross-compiling, and no machine here can try it.
- A figure with several charts in it (fold change beside ΔΔCt), laid out as one file.
- **Signing — put off, agreed on 2026-12-24.** A pin says which commit a module came from, not who stands behind
  it. When it is worth doing: sign a module folder with an SSH key, keep the trusted publishers in the library,
  and verify locally rather than asking GitHub. A module that is unsigned, or signed by a key that isn't trusted,
  still installs and works — it says so plainly on itself and on anything it works out, so that nobody's existing
  work stops the day signing arrives.
- A release that carries the modules beside the binary rather than inside it, so one can be replaced without a new
  build. Not needed for the list to be right: build.rs reads the folders now.
