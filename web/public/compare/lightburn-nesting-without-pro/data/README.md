# Data for "LightBurn nesting without Pro, including onto offcuts"

Page: https://skulitom.github.io/Nestbolt/compare/lightburn-nesting-without-pro/

Two runs of the same request files. **2026-12-23, v0.5.0:** see the end of this file. **2026-11-02, v0.2.0-alpha.1:**
measured with the Nestbolt **v0.2.0-alpha.1** Windows x64 release (a preview; zip SHA-256
`06852c2d3bdf600a60c4cfc403f1a2a28b5028ec55d3a55eca7d04883b2f8b50`, checked against `SHA256SUMS` and its build
attestation), on a Windows desktop PC: `--seconds 30 --repeatable` (120 s for `all-partly-used-12-request.json`), seed 0,
part spacing 2 mm, rotations 0/90/180/270°. The six nest requests behind the page's table were each run twice with byte-identical
results. LightBurn was not run. Every number of the 2026-11-02 run on the page is in `results.json`.

| File | What it is |
| --- | --- |
| `engraved-ornaments.lbrn2` | The input project: six groups, layers CUT (Line), ENGRAVE (Fill), SCORE (Line); settings are placeholders |
| `full-sheet-request.json` | 3 of each design on a 12 × 12 in sheet, margins 5 mm, edge spacing 1 mm |
| `traced-offcut-request.json` | Up to 4 of each on the traced offcut (`outline_mm`), edge spacing 5 mm, `fill_area` |
| `partly-used-request.json` | Up to 3 of each on the partly used sheet (`outline_mm` with two holes), edge spacing 2 mm, `fill_area` |
| `all-traced-offcut-13-request.json`, `all-partly-used-11-request.json`, `all-partly-used-12-request.json` | The "most found" requests (default mode; on 2026-11-02 the 12 needed `--seconds 120`) |
| `full-sheet-18-sheet.lbrn2`, `traced-offcut-13-sheet.lbrn2`, `partly-used-11-sheet.lbrn2` | The nested sheets drawn on the page, as Nestbolt wrote them |
| `browser-traced-offcut-12-sheet.lbrn2`, `browser-equivalent-request.json` | The sheet the live browser app downloaded (2 of each, 2 mm part and edge spacing), and a request with the same settings for `check.py` |
| `partly-used-sheet.svg` | The partly used sheet (drawn for this test) as a SHEET drawing; checked with `nestbolt import`, not in the browser app |
| `spacing-probe-*-request.json` | Extra runs showing how edge spacing changes the gap between parts: edge 1, 2 and 3 mm on the offcut, and edge 4 mm on the full sheet (numbers in `results.json`, `spacing_probe`; run once) |
| `results.json` | Times, counts, areas, both checks, and the counts that were not found |
| `searches-2026-11-02.txt` | The five searches and what ranked |

The traced offcut is [`../../../examples/traced-offcut.svg`](../../../examples/traced-offcut.svg), from the
[scrap example](../../../nesting-examples/nest-parts-onto-scrap-offcut/).

## Scripts

- `kit.py` writes the project and the three requests. It reads the library that the release writes from the ornament
  drawing: `nestbolt import ../../../examples/ornaments.svg --output ornament-library.json`, then
  `python kit.py ornament-library.json traced-offcut.svg <out-dir>` (needs Shapely).
- `check.py` is the independent check: `python check.py engraved-ornaments.lbrn2 <request.json> <sheet.lbrn2>`.
  It uses no Nestbolt code.
- `maxfit.py` raises the ornament count in default mode until a nest fails; set `NB` to your `nestbolt` path.
- `render.py` draws the page's figures from the `.lbrn2` files; `browser_flow.mjs` drove the live app with Playwright.

## The v0.5.0 run (2026-12-23)

The same project and request files on the **v0.5.0** Windows x64 release (zip SHA-256
`93cb0aed02fb84a593c141030c5f3c248bd1c7fddad561d73e3ec57f7430e50c`, checked against `SHA256SUMS` and its build
attestation), with the same settings: `--repeatable --seed 0 --seconds 30`, or 120 where `runs-v0.5.0.json` says so.
LightBurn was not run.

| File | What it is |
| --- | --- |
| `results-v0.5.0.json` | The output of `check.py` for each layout, the four spacing probes included |
| `runs-v0.5.0.json` | The 25 runs behind the page's v0.5.0 numbers, the counts that were not found included. They ran up to 16 at a time, so their times are left out |
| `partly-used-12-v0.5.0.lbrn2` | The 12 ornaments on the partly used sheet that v0.5.0 found with 30 seconds, as Nestbolt wrote it |

The `new-all-*` requests in `runs-v0.5.0.json` ask for 13 to 16 ornaments and are built the way `maxfit.py` builds them.

Open each sheet in LightBurn and check it before you cut. Test-cut one part first.
