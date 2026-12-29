# labtrack

Tracks organoids and cell cultures in the lab, from the source plate to stained slides, lysates and
frozen vials. A desktop app in Rust, with [GPUI](https://gpui.rs).

> **First version.** Try it next to the paper worksheets before relying on it, and keep copies of its file.

![A tracking graph: a source plate, its passages and fixed organoids](docs/images/tracking.png)

*The pictures show made-up example data (`labtrack --demo`).*

## What it does

| Screen | |
| --- | --- |
| **Tracking** | The tracking worksheet: source plate, passage plates, fixation. What remains is worked out, not typed. Studies are active or completed; completed ones are out of the way and can be searched. |
| **Plates** | 6, 12, 24 and 48-well plates. Each well has its own conditions, coverslip, and samples taken. |
| **Fixed & samples** | The fixed organoid inventory (age, collection date, date fixed, conditions), filled in by itself, with every other sample and where it is: storage unit, temperature, box. CSV export. |
| **Staining** | The staining worksheet, planned and done: slides (any of L, M, R) and coverslips, one sheet for all that are stained alike. A metadata file for their images. |
| **Analyses** | qPCR, BCA and plaque assay plates: the readings as the instrument wrote them, what each cell is, and the charts, figures and tables that come of it. |

| | |
| --- | --- |
| ![Plates](docs/images/plates.png) | ![Staining](docs/images/staining.png) |

- **Every condition has its days and times.** Medium, infection and treatment are applied on a date and withdrawn, or
  replaced (medium), at a time, each with when it began, so that hours or days post infection can be counted from it. A dish or sample takes its source's conditions with it.
- **Frozen samples say where they are.** Storage units (an ID, a name, a temperature) are added in Settings or on the spot;
  blocks, lysates and vials need a unit and a box.
- **Mistakes are corrected, not erased.** *Correct* in the history takes an entry back; it stays readable, with the reason.
- **What can't be is refused:** more organoids taken than there were, a well used twice, a date before the dish was made.
- **What is tracked is in JSON files,** conditions in [LabelForge](https://github.com/tshanebuckley/LabelForge)'s own format:
  add a plate size, a lysate or a condition without changing the program ([docs/library.md](docs/library.md)).
- **Tracking graphs can leave whole:** one or all, as a file another labtrack can bring in. Sending them to a server is planned.

## Analyses

A qPCR plate or a BCA plate is a run of its own, with samples of any study on it. On **Analyses**, pick the run and load the file
the instrument wrote — `.xlsx`, `.xls`, `.ods`, `.csv`, `.tsv` or `.txt`. The whole file is shown as it came, every row and column,
so that it can be checked by eye before it is trusted.

Then say what the cells are. Click a cell, or Shift-click to take a run of them, choose what they hold (a Ct, a standard, a blank,
a no-template control) and fill in the rest. A field that *counts on* numbers the cells 1, 2, 3 in the order they lie: pick the
three wells of one cDNA and one gene, and they become its technical replicates. The cDNA itself is picked from the samples that
went into the run, so it brings its conditions with it — one cDNA is one biological replicate.

**qPCR** gives ΔCt against the reference genes, ΔΔCt against a control condition, and the fold change 2^−ΔΔCt; or, with a standard
curve, copies and the efficiency. The control condition is found by name (Mock, untreated, vehicle…) unless it is set under
*Settings*, and the conditions that differ between the run's cDNAs make the groups.

**BCA** fits the standards (a straight line or a bending one), takes the blank off every reading, reads each lysate back off the
curve and multiplies by its dilution. A lysate read at several dilutions is charted at each, so that they can be seen to agree.
Give a target amount and it says how much of each lysate, and how much buffer, to load.

**Plaque assays** turn plaques into PFU/mL. Each well holds a known volume of a known dilution, so its count says
`PFU/mL = plaques ÷ (volume in mL × dilution)`. Wells of the same supernatant and dilution are averaged; where more
than one dilution is countable their titres are averaged in powers of ten, because a titre is a ratio. Three wells
of each dilution and 250 µL a well is the usual, and both are settings, as is what counts as countable and whether
they are PFU or FFU. Write *TNTC* in a well that ran together and it is read as what it means.

### The figures

Each chart has a bar for each condition with its error bar and a point for every biological replicate. Every
condition is in one graph to begin with; the chips above the charts move one into a graph of its own, put it back
with others, or hide it. A fold change is drawn in powers of ten, or straight.

Each condition's chip is a box: type another name into it and the figure says that instead — `HSV1 17syn+ MOI 0.1
· Acyclovir 50µM` becomes `Acyclovir` on the axis. The condition's own words are untouched and stay the key to
everything the analysis does, so a renamed axis is a label and not a correction; ↺ puts it back. The names are
recorded with the analysis, so the figure comes back the same.

*One figure* draws every graph of the run into a single lettered one instead of a file each — fold change as A,
the ΔΔCt it came from as B, ΔCt as C. They cannot be panels of one graph, because panels share a value axis and
these share nothing: a fold change counts in powers of ten from 1, a ΔΔCt linearly from 0 and below. So each is
drawn as its own graph and the figure places them. What they say alike is said once — a heading over each becomes
the figure's, and the notes under them go into the caption with the letters they are for, *A, mean ± SD of three
biological replicates. B, C, SD across the biological replicates.* Parts sit side by side while each stays at
least 55 mm wide, and wrap to another row after that.

What is on the screen is the figure: the chart is an SVG, and *SVG*, *TIFF* and *PNG* under it write that very
drawing to `figures/` beside the data. Send a journal the SVG, which stays sharp and can be opened in Illustrator;
the TIFF is drawn at 300 dpi and carries that in the file. The figure is sized to what is in it, or held to 85,
120 or 180 mm — one column of a journal, or two. The colours are [Okabe–Ito](https://jfly.uni-koeln.de/color/),
which stay apart in greyscale and for the common colour blindnesses.

### Making a dilution

Under a BCA's standard curve is a slider along the concentration axis, and a box to type into; both are held to
the curve's own range. Choose a concentration and labtrack says, for each lysate, how much of it and how much
buffer make that concentration in the loading volume. A lysate already weaker than what is asked for says so
rather than giving a volume.

*Work it out* only works it out. *Record it* writes an entry holding the file as it was imported, what each cell was said to be,
the settings, and the answer — so the same numbers can be read again years later, whatever the analysis does by then. Running it
again records another entry; the first stays.

A plate that was counted by eye rather than read by an instrument is typed in instead: *Count by eye* lays out an
empty plate the shape of the one the run was done on, rows lettered and columns numbered as they are on the plate.
Type a count, press Enter, and the next well is ready; Shift-Enter goes back. The plate is marked up the same way,
and what was typed is what is recorded.

There are files to try it on in [`examples/`](examples/), which are the ones the demo uses.

### Modules: where everything comes from, and what a graph was made with

What labtrack can track is not built into it. A **module** is a folder of related files that belong together —
conditions, vessels, samples, graph templates, and an analysis if it has one — installed under
`library/modules/<id>/` and moved up as one piece. `module.yaml` names it and lists the modules it needs;
`plugin.yaml` and `analysis.wasm`, where a module works something out, say what the kinds of cell are and do the
arithmetic. labtrack draws the tables and charts an analysis gives back.

The four it carries are in [`library/modules/`](library/modules/): `core` (the organoid and cell-culture
vocabulary everything else is built on), and `qpcr`, `bca` and `plaque`, each carrying its run, its graph
template and its analysis. Their WebAssembly is built with `plugins/build.sh`.

**Every module is pinned to a commit.** Beside each is a `pin.yaml` naming the repository, the commit and the
folder it came from, with git's own hash of every file. labtrack checks those hashes when it loads: a module that
isn't the one the pin was made for is not used. A branch is never followed, because a branch moves and a number
in a paper must not.

On a first run `core` goes in by itself, so labtrack works out of the box; the other three are offered with
tickboxes under **Settings > Modules** and installed pinned to the labtrack commit they were built from. A build
whose modules were not committed says so rather than naming a commit the files don't match. Others come from a
module repository on GitHub: give the repository and the folder in it, and a commit if you want a particular one.
*Check for newer* asks those repositories and installs nothing; where a graph is on automatic labtrack asks by
itself every few hours, and still waits to be told before it installs anything. `core` cannot be taken out, nor
can a module another one needs.

**A graph says what it was made with.** Starting one records the commit of every installed module, so a node can
be traced to the exact definitions it was created under, however far the library has moved since. Likewise every
recorded analysis carries the pin it was run with: install a newer one and labtrack says so on the old result,
and working it out again records a second entry beside the first, which is left exactly as it was. Taking a
module out leaves its results readable — the run stays listed and says which analysis is missing — and a graph
already started on one of its templates still renders, because the store keeps the template it started with.

Your lab's own definitions go in the plain `conditions/`, `vessels/`, `samples/` and `graphs/` folders beside
`modules/`, where no upgrade can overwrite them; `library/README.txt` says how.

## Installing

Each release carries a build for Linux, macOS and Windows at
[the releases page](https://github.com/tshanebuckley/labtrack/releases/latest). They are plain
downloads needing no account, and they unpack to a single binary:

    tar -xzf labtrack-linux-x64.tar.gz && ./labtrack/labtrack

They are not signed, so macOS and Windows will say so the first time.

With Nix, no download is needed and nothing has to be unpacked:

    nix run github:tshanebuckley/labtrack            # whatever is on main
    nix run github:tshanebuckley/labtrack/v0.13.0    # a release, from 0.13.0 onwards

This is the way in on NixOS, where a downloaded binary will not run: it expects an interpreter at
`/lib64` that NixOS does not have, and labtrack opens Wayland, xkbcommon and Vulkan by name while
running, which a foreign binary has no way to find. The flake builds from source and wraps the
result so that it does. Expect the first build to take a while — GPUI is large.

Only releases that contain this flake can be run that way, so 0.13.0 is the earliest. The flake
takes its version from `Cargo.toml`, the same file the build workflow checks against the tag, so a
release and the flake cannot disagree about what they are: `nix run …/v0.13.0` and the 0.13.0
download are one thing built two ways, not two things to keep in step.

## Build and run

Needs [Rust](https://rustup.rs) (the version in `rust-toolchain.toml` is installed by itself). On Windows also the
Visual Studio C++ build tools; on macOS Xcode; on Debian or Ubuntu:

    sudo apt install libxkbcommon-x11-dev libxkbcommon-dev libwayland-dev libfontconfig1-dev libx11-xcb-dev

Then:

    cargo run --release -- --demo     # made-up example data, kept apart from the lab's
    cargo run --release               # the lab's data
    cargo run --release -- --data FOLDER

The first build takes several minutes (GPUI is large). `cargo test --workspace` runs the tests.

## Where the data is

`labtrack.db` (SQLite), in the `labtrack` folder of `%LOCALAPPDATA%` (Windows), `~/Library/Application Support` (macOS)
or `~/.local/share` (Linux); Settings shows it. Next to it: `library/` (the lab's own definitions), `exports/` and `backups/`
(a copy made before a new version changes the file).

Keep it on the computer's own disk: a database on a shared drive can be damaged. To back it up, close labtrack and copy the file, or
use Settings > Export all graphs.

## Planning

Choose **Planned** at the bottom of a dialog, and the day it is for. What it will make is drawn dashed, with the codes it will have; select
it to plan what comes after. When it is done, press **Record it as done** on what it is about (stainings: **Staining > Planned**).

## Searching

- **The list:** the type of graph, active or completed, and Find.
- **A graph:** **Filter**, by its conditions, days and IDs (`RL-1 to RL-6, CV`). The rest fades, and what fits is counted.
- **Search:** everything, by what it is, its conditions' fields (virus, strain, MOI, an antibody's target), days, place, status and words.
  Lines about the same condition are about the same one: that strain *at* that MOI. Searches can be saved, and exported as CSV.

![Search](docs/images/search.png)

## With other computers, through GitHub

1. Make a repository on GitHub, private unless all of it may be public. **Settings > GitHub > Add a repository**: its name, what it is for,
   and a token (**Make a token on GitHub** opens the page, filled in). Do the same on the other computers, each with a token of its own.
2. Above a graph, choose the repository. **Push now** sends what isn't there yet and takes in what others did. **Automatic** does it by itself: a
   few seconds after each entry, and every five minutes for what others did. Without a connection labtrack goes on, and catches up later.
3. Graphs that others pushed appear on their own the next time.

Two people can work on the same graph; their entries are put together. When they contradict each other (both used up well C2), labtrack asks what
stays. What doesn't is taken back, readable in the history, on every computer.

![Entries of two computers that don't go together](docs/images/merge.png)

Modules and templates have repositories of their own: **Get new files**, **Publish the lab's files**. A public one can be used without a token.
Tokens are in the system's keychain, not in labtrack's files. What is pushed is described in
[labdomain](https://github.com/tshanebuckley/labdomain)'s SPEC.md.

## Labels with LabelForge

1. On **Staining** or **Fixed & samples**, tick what needs a label and press **Labels**. Slides and coverslips go together, as do
   tubes and blocks. For one sample, use **Label** in the panel on the right.
2. In LabelForge, tap **Scan** and point the camera at the code. Its Print tab opens with one label for each, laid out by its
   template. When there are several codes, **Next** shows the next one.

![The code for two stained slides](docs/images/labels.png)

The code holds everything about each sample, so nothing goes over a network, and anyone who sees it can read it. For stains to be
on the label, record the staining first. This needs a LabelForge that reads these codes (the change that comes with labtrack 0.3).
The format is [labdomain](https://github.com/tshanebuckley/labdomain)'s, which other programs can use too.

## A metadata file for a folder of images

1. On **Staining > Stained**, tick the slides and press **Metadata file**.
2. Put each slide's code in its images' file names: `day79_SL-0004_01.tif`.
3. Open the file with whatever reads your images; it matches each item's `code` against those names.

The file holds the same labdomain document the QR codes do, written as JSON (which is also YAML). labtrack names no
program in it and maps nothing to anyone's field names: it says what a slide is — its conditions with the time each
began, when it was fixed, its stains, its age — and whatever reads it decides what to call those things and what to
work out from them. Hours or days post infection, for instance, are the gap between an infection's `from` and the
item's `fixed`.

## Known limitations

- Run and clicked through on Linux only. The Windows and macOS builds are set up in GitHub Actions but have not run yet.
- One computer, one window at a time. Initials say who did something; there are no accounts.
- Times are the computer's clock. Entries made with 0.1 have days only.
- No label printing and no phone link yet.

## More

[Architecture and decisions](docs/architecture.md) · [The library](docs/library.md) · [Changelog](CHANGELOG.md) · MIT [license](LICENSE)
