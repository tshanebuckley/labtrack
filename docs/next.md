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

## 7. Still to do

- **Plaque assays** on 24-well plates of rabbit skin cells: a dilution series to PFU/mL, as its own graph and its own plugin.
- Installing a plugin from a repository, and saying which version of it an analysis was run with when it is read back.
- A figure to take away: the charts as an image or a PDF for a paper.
