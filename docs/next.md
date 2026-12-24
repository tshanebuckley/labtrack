# Next

What was agreed on 2026-12-24, in this order. (Steps 1 to 3 are 0.4: templates and tables, plans and runs, search. Step 4 is 0.5: GitHub, in labdomain 0.2.)

## 5. LabelForge on that core

- Labels hold the short code (SL-0004) unless set otherwise. Scanning one looks it up in the data repositories.
- **Relabeling:** after staining, scan the slide's original label; the new one is printed with the stains.
- **A series of scans:** scan any number of labels or labtrack codes one after another; they gather in a list and are printed in one go.

## 6. Plugins

- A calculation is a WebAssembly module in a folder with its YAML, installed from a file or a repository, without a new labtrack. It gets
  data and gives back values, tables and charts, which labtrack draws. It can't reach files or the network.
- The first: qPCR analysis (requirements to come).
