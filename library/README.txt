The lab's own definitions for labtrack.

Most of what labtrack knows comes from modules, each one a folder under modules/ pinned to a
commit on GitHub. Settings puts those in, takes them out and moves them up; do not edit them by
hand, because moving a module up replaces its folder.

The lab's own definitions go in the folders below instead, where nothing overwrites them. Put
.json files in conditions/, .yaml in the rest. A file whose "id" (and "version") matches a
module's takes its place; any other adds to it. Then: Settings > Reload the library.

  conditions/  what a culture is exposed to (medium, infection, treatment) and how slides are
               stained. LabelForge's condition files work here as they are.
  vessels/     dishes, flasks and plates (a plate: form: plate, rows, cols)
  samples/     what can be taken from a culture or another sample; list it in a graph to use it
  storage/     the lab's freezers, fridges and tanks (Settings adds these files)
  graphs/      graph templates: what is tracked, and the steps it can take (organoids, qPCR).
               Give a changed one the next version number: graphs keep the version they have.
  recap.json   which metadata recap gets for a stained slide

  modules/     put in by labtrack, each with its own pin.yaml. Leave these to Settings.

The files labtrack carries, to copy and change, are in library/modules/ of labtrack's source;
every setting is described in its docs/library.md.
