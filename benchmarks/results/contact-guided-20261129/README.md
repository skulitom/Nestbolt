# Contact-guided one-sheet compaction

The prototype saved **0.140%** material at the median across five development jobs under a 60-second cap. It used less material on 11 of the 15 matched job/seed pairs and more on four. Ordinary simultaneous sliding improved all 15 native starting layouts. **Changing the contacts selected by the pressure estimates added zero material savings in 640 trials.**

| Job | Current solver, median area | Prototype, median area | Material saved |
| --- | ---: | ---: | ---: |
| Marques | 8,064.88 | 8,073.15 | −0.103% |
| Jakobs1 | 448.80 | 450.29 | −0.330% |
| Mao | 4,464,423.06 | 4,458,153.00 | +0.140% |
| Jakobs2 | 1,682.56 | 1,680.00 | +0.152% |
| Dagli | 3,496.13 | 3,487.37 | +0.250% |

Each column of areas is the median over three seeds. Positive savings mean a larger reusable offcut. Across the 15 individual seed pairs, savings ran from −0.457% to +0.785%, with a median of +0.094%. All 30 final layouts fit on one sheet, contained every requested copy and passed independent validation. The longest timed run took 59.255 seconds. [All 15 pairs](pairs.csv) · [Layouts, progress, validations and timing records](receipts.zip)

**Where the saving came from.** On the same shortened native starting layouts, the initial slide reduced material by a median 0.174%, ranging from 0.025% to 0.629%. All 15 guided searches then exhausted their alternatives without beating the slide. The full finishing stage, including validation and writing the chosen layout, took a median 0.77 seconds and at most 1.08 seconds after native search returned. These small, unitless development cases support further testing of the inexpensive sliding pass. They give no measured benefit for the contact changes tested here.

**What the pressure estimates found.** In an offline diagnostic, we removed every separation constraint between one eligible pair of parts at a time and solved again. This lets that pair overlap and gives an optimistic bound on the saving available from changing only its separating faces. In 13 of 15 layouts at least one such relaxation lowered the height. In the other two, even the best relaxation left the height unchanged to numerical precision. The estimates often identified a consequential contact, but none of the tested legal changes captured that potential. [Per-layout bounds](contact-bounds.csv) · [Diagnostic](diagnose.py)

## Experiment

The five cases are every academic development job that used one sheet on all three seeds in the [November 27 engine comparison](../jagua-2-port-20261127/comparison-60s.json). Each pair used the same input, release binary, seed and logical CPU on a Ryzen 9 7950X3D. The five jobs ran concurrently on CPUs 0, 2, 4, 6 and 8. The order of the two arms alternated by job and seed. All three development seeds, 0–2, were included.

Both arms had a 60-second wall-clock cap. A short preflight showed that the native CLI could return after its requested search time, so both arms reserved 0.75 seconds for cooperative shutdown, standalone validation and writing the final layout. The baseline requested 59.25 seconds of native search. The prototype requested 54.25 seconds and allowed up to five more for compaction, including Python package imports, source geometry preparation, optimization and validation. Either arm could finish early. Native stdout, progress, layouts and scores were produced with the same CLI. The archive retains progress, native and selected layouts, validation reports, per-arm records and the build manifest. An extra replay checked every selected layout after timing.

The primary measure follows the repo's development comparison. For each job take the median material area from its three seeds in each arm, then calculate the percentage saved relative to the baseline. The headline is the median of the five job percentages. The paired results also show what happened on each common seed. A paired difference within one part per million of its baseline counts as a tie. The academic jobs use dimensionless coordinates, so areas can only be compared within a job.

## What the prototype moves

1. Starting from the native layout, split concave polygons into convex pieces. For each nearby pair of pieces choose a separating axis. Keeping these axes fixed makes minimum used sheet height a linear program in the positions of all parts. This first solve is the ordinary sliding comparison.
2. Read the marginal value of each pair constraint from that height solve and sum it at each part. A large value means that relaxing the corresponding separation would let this local model lower the top edge. Select the two highest scoring copies with positive pressure.
3. For a load-bearing contact incident to either selected copy, try an alternative separating face. Recompute the choices for other convex pieces of that same physical pair in the proposed direction. Solve again, allowing all parts to translate together. Repeat from an independently validated improvement until alternatives or time run out.

Every proposal preserves copy identities, sheet assignments and orientations. Each translation coordinate is bounded to 12% of the sheet's shorter side around its original position. A different face can let one part slide around a neighbour while respecting clearance. Only a lower height accepted by Nestbolt's standalone Clipper2 validator can replace the incumbent. This pilot covers one rectangular sheet with zero spacing and all parts requested.

## Reproduce

From the repository root on Windows, use a fresh Python 3.13 environment. The CPU list can be changed with `--cpus`; use five separate physical cores.

```powershell
cargo build --release --locked -p nestbolt-cli
py -3.13 -m venv output/contact-guided-venv
$python = 'output/contact-guided-venv/Scripts/python.exe'
$experiment = 'benchmarks/results/contact-guided-20261129'
& $python -m pip install numpy==2.5.5 scipy==1.18.1 shapely==2.2.0 psutil==7.2.2
& $python "$experiment/test_compact.py"
& $python "$experiment/compare.py" output/contact-guided-new-run
```

To independently replay the 30 selected layouts and the 30 native layouts from this run and regenerate the paired scores, run the audit. The same archive supports a separate replay of the contact diagnostic.

```powershell
& $python "$experiment/audit.py" --csv output/contact-guided-replayed.csv
& $python "$experiment/diagnose.py" "$experiment/receipts.zip" output/contact-guided-bounds.csv
```

The regression fixture stacks two 8 × 10 parts, with a third part off to the side. Sliding at fixed contacts leaves a height of 20. The contact estimates select the two stacked copies, and changing their separating face gives a validated height of 10. A separate fixture assertion checks that rejected proposals preserve the original layout.
