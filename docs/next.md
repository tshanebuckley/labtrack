# Next

What was agreed on 2026-12-24, in this order. (Steps 1 to 3 are 0.4: templates and tables, plans and runs, search.)

## 4. GitHub, in labdomain

- One Rust core in labdomain, called by its .NET and Python libraries. LabelForge's own GitHub code moves there. Tokens stay in each app.
- **Any number of repositories, public or private.** Each has one role, never mixed: *modules* (conditions, vessels, samples), *templates*
  (label and graph templates) or *data* (graphs).
- **An exchange of what is missing, not a sync of files.** Entries are never changed and have ids of their own, so both sides are compared
  by id: what GitHub has and this computer hasn't is pulled, what this computer has and GitHub hasn't is pushed, nothing else is touched.
  An entry with the same id and other contents is refused and named.
- Data goes as text, never as the SQLite file: a folder per graph, with its entries as JSON lines in one file per computer (so two
  computers never change the same file) and the template version it uses. An index of codes, for LabelForge.
- To settle: codes are counted per computer, so two can give the same one.

## 5. LabelForge on that core

- Labels hold the short code (SL-0004) unless set otherwise. Scanning one looks it up in the data repositories.
- **Relabeling:** after staining, scan the slide's original label; the new one is printed with the stains.
- **A series of scans:** scan any number of labels or labtrack codes one after another; they gather in a list and are printed in one go.

## 6. Plugins

- A calculation is a WebAssembly module in a folder with its YAML, installed from a file or a repository, without a new labtrack. It gets
  data and gives back values, tables and charts, which labtrack draws. It can't reach files or the network.
- The first: qPCR analysis (requirements to come).
