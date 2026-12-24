The lab's own definitions for labtrack.

Put .json files in these folders. A file whose "id" is a built-in's takes its place; any other id
adds to them. Then: Settings > Reload the library.

  conditions/  what a culture is exposed to (medium, infection, treatment) and how slides are
               stained. LabelForge's condition files work here as they are.
  vessels/     dishes, flasks and plates (a plate: "form": "plate", "rows", "cols")
  samples/     what can be taken from a culture or another sample
  storage/     the lab's freezers, fridges and tanks (Settings adds these files)
  tracks/      what a tracking graph is of (organoids, cell culture)
  recap.json   which metadata recap gets for a stained slide

The built-in files, to copy and change, are in the library folder of labtrack's source; every
setting is described in its docs/library.md.
