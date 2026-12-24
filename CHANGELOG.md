# Changelog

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
