# Example readings

Two files to try the **Analyses** screen on, written the way the instruments write them. The demo
(`labtrack --demo`) loads these same two and records the analyses, so what you see there is what you
get by doing it yourself.

| File | What it is |
| --- | --- |
| `qpcr-quantstudio.csv` | A QuantStudio export: a header block, then `[Results]` and a row per well. Nine cDNAs — three biological replicates of each of three conditions — of GAPDH and ICP27, three technical replicates each, and a no-template control per gene. |
| `bca-plate.csv` | A plate reader's absorbances at 562 nm: eight standards in duplicate (0 to 2000 µg/mL), then three lysates, each read at two dilutions in duplicate. |

The cDNA and lysate codes (`CD-0001`, `PL-0001`…) are the demo's own, so the cells can be attached to
the samples straight away. With your own file the codes will be yours; what a cell is attached to is
chosen from the samples that went into that run, whatever the file calls them.

The qPCR file is built so the answer can be checked by hand: ICP27 against GAPDH gives a fold change of
1 in the mock, about 700 under HSV-1, and about 27 when acyclovir is on it.

| `plaque-counts.csv` | Plaques counted off a 24-well plate of rabbit skin cells: two supernatants, four dilutions each, three wells of every dilution, 250 µL a well. The wells that ran together say `TNTC`. |

The plaque counts were made from titres of 4 × 10⁶ and 2.5 × 10⁵ PFU/mL, so the answer can be checked by hand:
100 plaques at 1:10,000 in 250 µL is 100 ÷ (0.25 mL × 10⁻⁴) = 4 × 10⁶ PFU/mL.
