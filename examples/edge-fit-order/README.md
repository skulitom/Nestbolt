# Check a near-full-width panel and four nested inserts

This synthetic order tests three things together. The panel must fit after a
quarter turn, each insert must fit inside a frame and the exported DXFs must
keep both drill holes in every insert. You can run it without shop drawings.

| Part | Copies | Size in mm | Cutouts |
| --- | ---: | --- | --- |
| Panel | 1 | 2000 × 1479.8 | None |
| Frame | 4 | 1960 × 1460 | One 1880 × 1380 window |
| Insert | 4 | 1510 × 790 | Two 64 mm diameter holes |

Use 1500 × 3000 mm sheets, 10 mm margins, 4 mm between parts, quarter turns
and nesting in holes. Mirroring is allowed. The [request](request.json)
includes a further 0.005 mm at each edge and 0.01 mm between parts to match
the allowances in [LaserNest v0.2.0](https://github.com/nelinnemann/rustlasernest/blob/v0.2.0/src/nestbolt.rs#L122-L142).
That leaves 1479.99 mm of usable width for the rotated 1479.8 mm panel.

## Run Nestbolt

From this directory with the v0.6.4 CLI on your path, use fresh output names.
The request supplies the quantities explicitly.

```sh
nestbolt import drawings/01_Panel_4mm_S235JR_1stk.dxf drawings/02_Frame_4mm_S235JR_4stk.dxf drawings/03_Insert_4mm_S235JR_4stk.dxf --output library.json
nestbolt nest --library library.json --request request.json --out-dir out --seconds 1 --repeatable --time-limit 120 --seed 0
nestbolt validate --job out/job.json --layout out/layout.json
```

Check `out/report.json` for `validation.valid` set to `true`, 9 placed parts,
5 sheets and `parts_in_holes` equal to 4. One sheet should hold just the
panel. Each of the other four DXFs should have three closed polylines
(frame, window and insert) and two circles. Sheet order can vary.

## Compare an integration

Give both builds the same [drawings](drawings) and settings. For example,
LaserNest v0.2.0 reads the 4 mm thickness, S235JR grade and quantities from
the filenames. [Build LaserNest with both Nestbolt versions](LASERNEST.md)
and run each with a different empty output folder.

```sh
LaserNest --source drawings --output trial-A --effort balanced
```

In a Linux test, the bundled Nestbolt v0.6.1 rejected the panel. LaserNest
still exported all nine pieces on five sheets using its envelope layout.
After updating the embedded engine to v0.6.4, LaserNest selected Nestbolt
on five sheets. Check the candidates, errors and chosen engine in
`run_info.json`. The sheet count alone hides the difference.

The default LaserNest export adds a stock outline on layer `0` alongside the
cuts. Exclude it when counting part contours. These drawings are for software
tests only. Review real jobs and layer assignments in CAM before cutting.
