The lab's own definitions for labtrack.

Put files in these folders: .json for conditions, .yaml for the rest. A file whose "id" (and
"version") is a built-in's takes its place; any other adds to them. Then: Settings > Reload the library.

  conditions/  what a culture is exposed to (medium, infection, treatment) and how slides are
               stained. LabelForge's condition files work here as they are.
  vessels/     dishes, flasks and plates (a plate: form: plate, rows, cols)
  samples/     what can be taken from a culture or another sample; list it in a graph to use it
  storage/     the lab's freezers, fridges and tanks (Settings adds these files)
  graphs/      graph templates: what is tracked, and the steps it can take (organoids, qPCR).
               Give a changed one the next version number: graphs keep the version they have.
  recap.json   which metadata recap gets for a stained slide

The built-in files, to copy and change, are in the library folder of labtrack's source; every
setting is described in its docs/library.md.
