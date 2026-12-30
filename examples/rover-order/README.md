# Try a nine-plate rover order in LaserNest

This example uses the [seven JPL body drawings](../../benchmarks/datasets/shop/real/nasa-jpl--open-source-rover)
already in a full Nestbolt checkout. JPL’s [ordering instructions](https://github.com/nasa-jpl/open-source-rover/blob/0bea824015778922d4d7e373fbf56a112efea46d/mechanical/body/laser_cut_parts/README.md#L1-L5)
call for two side plates, two gap slats and one of each other plate.
We chose 3 mm acrylic and two 500 × 700 mm blanks for this software test.

![Quick places seven plates on the first blank. Thorough selects Nestbolt and places eight, leaving about 170 mm more clear length on the second blank.](automatic.svg)

## Prepare the order

Use the [LaserNest v0.2.0 setup](../edge-fit-order/LASERNEST.md) through
the v0.6.4 upgrade and rebuild. Stop before the optional development builds.
Start in the folder containing the `trial` and `Nestbolt` checkouts.
Use Python 3.10 or later and a new output directory.

```sh
python Nestbolt/examples/rover-order/prepare.py rover-plates
```

LaserNest v0.2.0 looks for cuts on layer `0`. Each of these DXFs uses
a single sketch layer for the cuts. The [script](prepare.py) checks the
originals against [pinned hashes](../../benchmarks/datasets/shop/sources.lock.json)
and writes seven copies. It changes only the entity layer tags and
filenames, which carry the thickness, material and quantities. It needs
no network or third-party packages.

## Compare two automatic runs

Run these one at a time with fresh output folders. On Windows PowerShell
use `.\target\release\LaserNest.exe` in place of `./target/release/LaserNest`.

```sh
cd trial
./target/release/LaserNest --source ../rover-plates --output ../rover-quick --stock-width 500 --stock-length 700 --effort quick --no-mirror --stock-border none --edge 10.01 --gap-multiplier 1.01
./target/release/LaserNest --source ../rover-plates --output ../rover-thorough --stock-width 500 --stock-length 700 --effort thorough --no-mirror --stock-border none --edge 10.01 --gap-multiplier 1.01
```

In each `run_info.json` check `validation.all_checks_passed`, then the
single group’s `engine` and `pieces_placed`. Check the two DXFs against
`packing_report.csv`. Our Linux runs had the following results.

| Effort | Engine selected by LaserNest | Pieces per blank | Clear end on blank 2 |
| --- | --- | ---: | ---: |
| Quick | Envelope | 7 + 2 | 425.98 mm |
| Thorough | Nestbolt v0.6.4 | 8 + 1 | 595.97 mm |

Both used two blanks. In the Thorough run the front standoff fit on
the first blank. The top rear plate turned 90° and sat alone on the
second. We measured the full-width strip above the last cut, reserved
10.01 mm and rounded the depth down to 0.01 mm. The search is timed.
Your layout can differ. Check clamping and the separation cut before
counting the strip as usable.

## Check the curves

Both exports kept nine pieces with 170 lines, 65 circles and 59 open
polylines for the original arcs. The largest measured chord deviation
was under 0.020 mm. Each gap slat has two small gaps in the original
outline, up to 0.000133 mm. The gaps remained in the export. Check joins,
layers and tolerances in CAM before cutting.

The rover design is © 2018 California Institute of Technology.
Government Sponsorship Acknowledged. Keep the [Apache 2.0 licence](../../benchmarks/datasets/shop/licences/nasa-jpl--open-source-rover/LICENSE.txt)
and [source credits](../../benchmarks/datasets/shop/LICENSES.md) with
copies and identify the layer and filename changes. This independent
test does not imply a purchase or endorsement.
