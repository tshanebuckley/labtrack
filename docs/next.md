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

## 8. Still to do

- Typing counts straight into a plate grid, for a plaque assay that was counted by eye rather than kept in a spreadsheet.
- Installing a plugin from a repository, and saying which version of it an analysis was run with when it is read back.
- A figure with several charts in it (fold change beside ΔΔCt), laid out as one file.
