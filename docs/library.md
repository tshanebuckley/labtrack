# The library

What labtrack can track and record is in JSON files, not in the code. The built-in ones are in
[`library/`](../library); the lab's own go in the `library` folder next to its data (Settings > Open the
library folder), in the same subfolders. A file whose `id` is a built-in's takes its place; any other
adds to them. Settings > Reload the library reads them again and names any file it can't use.

Entries keep their own copy of names and text, so changing the library never changes what was recorded.

## conditions/

[LabelForge](https://github.com/tshanebuckley/LabelForge)'s condition files, as they are. labtrack reads
`id`, `name`, `input`, `options`, `allowCustom`, `required`, `prefix`, `detailPrefix`, `fields` (types `text`, `dropdown`,
`number`, `date`, `items`), `format`, `detailFormat` and `joiner`, and adds two settings that LabelForge ignores:

| Setting | |
| --- | --- |
| `replaces` | `true`: applying it ends the one before it (the medium). |
| a field's `default` | what the field starts with |

A condition can be applied to a culture unless it is part of another (agent), asked for at the start
(`about` in `tracks/`) or a stain (`stain` in `samples/`).

Differences from LabelForge's own files: `virus_infection` and `treatment` have no date fields (labtrack
records the days itself), and `antibody_stain` has a `secondary`.

## vessels/

```json
{ "id": "plate_96", "name": "96-well plate", "prefix": "P", "form": "plate", "rows": 8, "cols": 12 }
```

`form`: `dish`, `flask` or `plate`. `prefix`: capital letters, the start of its codes (P-0001). `for`: track kinds it is for
(none: all). `order`: its place in lists.

## samples/

```json
{ "id": "dna_lysate", "name": "DNA lysate", "prefix": "DL", "form": "tube", "from": ["vessel"],
  "takes": "count", "pool": true, "fields": [ { "key": "kit", "label": "Kit" } ] }
```

| Setting | |
| --- | --- |
| `from` | what it is taken from: `vessel`, or the ids of other samples |
| `takes` | `none`: the source goes on (imaging). `all`: it is used up. `count`: a number of organoids where they are counted, else all |
| `copies` | several can be made at once (slides, vials) |
| `pool` | several wells may go into one |
| `fixes` | taking it is the fixation: gives the date fixed and the age |
| `coverslip` | only from wells with a coverslip |
| `seeds` | can go back into culture (a frozen vial) |
| `frozen` | `true`: which storage unit and box it goes into has to be said |
| `stored` | `false`: not a thing kept somewhere (an image) |
| `stain` | the condition that says how it is stained |
| `regions` | parts stained apart (`Left`, `Middle`, `Right`) |
| `form` | its picture: `tube`, `block`, `slide`, `coverslip`, `image` |
| `fields` | as in a condition |

The staining sheet is a table when the `stain` condition has the shape of LabelForge's panel: `sections`, each with
a region and a list of stains. The stained slides are shown by the keys `sections`, `position`,
`stains`, `target`, `dilution`, `host`, `secondary` and `color`.

## storage/

The lab's freezers, fridges and tanks; none is built in. Settings > Add a storage unit writes these files, and so does
"Add a storage unit…" where something is stored.

```json
{ "id": "FRZ-2", "name": "Tall freezer, room 214", "temperature": -80.0 }
```

`temperature` is in °C. What was stored before a unit changed keeps the name and temperature it had then.

## tracks/

What a tracking graph is of. `counted`: things are counted (organoids). `age`: it has an age in days. `passages`: it has passage
numbers. `about`: conditions asked for at the start. `vessel`: the one offered first.

## recap.json

The metadata recap gets for a stained slide: recap's `field`, and where it is `from`: `slide`, `age_days`,
`fixed_on`, `stained_on`, `stains`, a condition's id (its text) or `condition.field`. `unit`: only when the value was
typed in that unit. `dpi` and `hours`: days and hours from that condition to fixation, worked out
from the entries. A field listed twice takes the first that is known. What isn't known is left out.
