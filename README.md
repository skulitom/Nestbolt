# Nestbolt

[简体中文](https://github.com/skulitom/Nestbolt/blob/main/README.zh-CN.md) · [日本語](https://github.com/skulitom/Nestbolt/blob/main/README.ja.md)

In the frozen v1 benchmark, **8.5% less material at the median than the best of Deepnest, SVGnest and Sparrow**
at equal 60-second budgets, and 9.6% at 300 seconds, in the final benchmark run
(fresh seeds, ten held-out jobs). Sparrow still wins 8 of the 56 jobs at 60 seconds
([details](#how-it-compares), [every number](https://skulitom.github.io/Nestbolt/results/)).

Free, open-source nesting for people who cut **fixed sheets**: laser cutters, CNC
routers, plasma, waterjet, fabric and leather. Nestbolt arranges parts so they use
the least material. Run it in a browser, offline on a workshop PC, on the command
line or through an MCP server. Drawings stay on your computer.
It opens and writes LightBurn projects (a preview feature), and
`nestbolt lightburn-send` hands an exported file to a local LightBurn's REST listener.

[Open the browser app](https://skulitom.github.io/Nestbolt/) ·
[Windows app](https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app-windows-x64.zip) ·
[Offline HTML](https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app.html) ·
[All downloads](https://github.com/skulitom/Nestbolt/releases/latest) ·
[Connect an AI agent](docs/AGENT_INTERFACE.md) ·
[Use it as a nesting library in your own program](docs/EMBEDDING.md)

Do you cut for customers? [Nestbolt Pro](https://skulitom.gumroad.com/l/nestbolt-pro) ($49, once) adds printed quotes with your
shop's name, a price list for your materials and a shelf for leftovers. Everything in this repository stays free.

[![skulitom/Nestbolt MCP server](https://glama.ai/mcp/servers/skulitom/Nestbolt/badges/score.svg)](https://glama.ai/mcp/servers/skulitom/Nestbolt)

![451 letter outlines nested on one sheet, small letters inside the holes of large ones](docs/images/showcase.png)

451 parts on one 850 × 425 mm sheet in 120 seconds on one CPU core: DejaVu Sans
Bold glyphs in four sizes with their exact Bézier outlines, 90° rotations and
1 mm spacing. 29 letters sit inside the holes of others, and the unused material
stays as one clean offcut along the top. The layout passed the independent
validator. Rebuild it with `python scripts/make_showcase.py --nest 120`.

## Versions

- **[v0.7.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.7.0)** (2026-12-31)
  can fit [two tapered parts](docs/EMBEDDING.md#when-two-tapers-can-share-a-sheet) or
  [a row of long L sections](docs/EMBEDDING.md#when-long-l-sections-can-share-a-row)
  on one sheet where v0.6.4 took more. In the browser app the sheet stays under the pointer
  when a move does not fit, and the app [asks first](docs/IMPORTING.md#layers-and-colours) about
  a closed engraving frame that would be cut out of its plate. DXF files that
  name `GB2312` or `BIG5` as their code page open.
- **[v0.6.4](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.4)** (2026-12-29)
  places a [1479.95 mm panel and a small part](docs/EMBEDDING.md#when-a-part-almost-spans-the-sheet)
  on the same 1500 mm sheet with 10 mm margins. The search checks
  the original outlines at the requested clearances. On a slower computer,
  [allow more time for the same search](docs/ORDERS.md#repeating-a-search-on-a-slow-computer).
  Zooming or panning takes focus out of number fields, and a small slip
  when selecting a part leaves the cut in place.
- **[v0.6.3](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.3)** (2026-12-29)
  lets you [zoom in on any detail](docs/ORDERS.md#zoom-anywhere-on-the-sheet)
  with the wheel or the + and − buttons. Turn on **Pan** to look around without
  moving parts. [Check sheet files](docs/ORDERS.md#check-sheet-files) compares
  a USB copy of a sheets ZIP or DXF folder with the open job offline.
  [Drawing warnings](docs/ORDERS.md#what-goes-to-the-workshop) travel with
  the cutting files and printed list.
  If you still use v0.6.3, [click **+** or **Pan** after editing a number](docs/ORDERS.md#zoom-anywhere-on-the-sheet)
  so the arrow keys don’t change the sheet size and clear the layout.
- **[v0.6.2](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.2)** (2026-12-29)
  adds [Find part and Zoom to part](docs/ORDERS.md#finding-a-copy).
  Review quantities from a spreadsheet in the same folder as the drawings,
  stop at the first complete layout and print sheet maps for sorting.
  Reopening a project checks each nested board again.
  If import reports `degenerate contour skipped`, [check the exported
  cutouts against the drawing](docs/ORDERS.md#a-first-job) before cutting.
  A self-crossing hole can be missing even when the order matches.
- **[v0.6.1](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.1)** (2026-12-28)
  opens a whole DXF folder and keeps rotation controls above the sheet.
  [Import an order](docs/ORDERS.md) from a CSV or paste spreadsheet cells.
  Check ordered, already-cut and remaining copies for each design, then
  print a cutting list for the new sheets. A slow import now stays with its job.
- **[Browser app](https://skulitom.github.io/Nestbolt/):** deployed manually from
  `main`. Your drawings are never uploaded.
- **[v0.6.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.0)** (2026-12-28)
  adds a Windows app and a single HTML file for computers without a network.
  It also handles boards on separate layers, engraving, already-cut sheets, changes
  to a quote and parallel searches. LightBurn project nesting remains a preview.
- **Earlier:** [v0.5.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.5.0) (2026-12-22),
  [v0.4.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.4.0) (2026-12-17), [v0.3.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.3.0)
  (2026-12-11), [v0.2.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0)
  (2026-11-28), the [v0.2.0-alpha.1 preview](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0-alpha.1)
  (2026-10-16; its [published-download checks](benchmarks/results/preview-depth-published-20261016.md)
  pass) and [v0.1.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.1.0) (2026-10-14).

[Status](docs/STATUS.md) lists what is released and what is
still open; the [v1.1 plan is 75% complete](docs/STATUS.md#v11--real-shop-files)
and import acceptance remains open. The benchmark figures on this page belong
to the frozen `75cbb32` build; later builds make no new comparison against
competing tools.

## Guides and comparisons

- **AI agents:** [nesting for AI agents](https://skulitom.github.io/Nestbolt/compare/nesting-for-ai-agents/)
  compares Nestbolt with other ways an agent can nest parts (OpenNest, pyFit,
  Sparrow, Deepnest, SVGnest and more), by interface, file formats and sheet model.
- **LightBurn users without Pro:** [True Nest, Quick Nest and Nestbolt compared](https://skulitom.github.io/Nestbolt/compare/lightburn-nesting-without-pro/),
  with a measured run of the v0.2.0-alpha.1 preview nesting a layered `.lbrn2`
  project onto a full sheet and two offcuts.
- **Inside LightBurn or MillMage:** [use Nestbolt as a Web Tool](https://skulitom.github.io/Nestbolt/lightburn-web-tool/):
  send a design, nest it, and bring the sheet back as SVG (LightBurn 2.3 beta; not
  tried inside LightBurn yet).
- **Remnants** from SVG, DXF or LightBurn (LightBurn support is a preview):
  [nest parts onto a remnant or irregular offcut](https://skulitom.github.io/Nestbolt/nesting-examples/nest-parts-onto-scrap-offcut/),
  measured on 2026-11-13, with what LightBurn 2.2, its 2.3 beta and
  sparrow/studio do with remnants.
- **Laser makers:** [how many ornaments fit on a 12 × 12 inch sheet](https://skulitom.github.io/Nestbolt/nesting-examples/nest-christmas-ornaments-on-one-sheet/),
  measured for six designs, with ready-to-cut sheets; more in
  [the examples](https://skulitom.github.io/Nestbolt/nesting-examples/).
- **Someone else's DXF:** [check a drawing before you cut it](docs/CHECK-A-DXF.md): what the import report says about
  units, layers, open outlines and duplicated lines, and what it doesn't check.
- **Your own program:** [embedding Nestbolt](docs/EMBEDDING.md) with the CLI, the Rust crates or the WebAssembly build,
  with what was measured on v0.2.0 and what wasn't.

## How it compares

Final acceptance run (2026-10-13): 75 frozen sheet jobs (35 academic, 40 maker,
ten of them held out from all tuning), equal time budgets, one CPU core per tool,
five fresh seeds each, every layout checked by an independent validator. The
comparison is against the best of [Deepnest](https://github.com/deepnest-next/deepnest),
[SVGnest](https://github.com/Jack000/SVGnest) and [Sparrow](https://github.com/JeroenGar/sparrow)
on each job, each with the better of its two settings.

| Budget | Valid Nestbolt layouts | Less material than the best competitor (median) | Wins or ties |
| --- | ---: | ---: | ---: |
| 60 s | 375/375 | **8.5%** | 48 of 56 |
| 300 s (long subset) | 60/60 | **9.6%** | 11 of 11 |

At 60 s Nestbolt uses less material than Deepnest on 54 of the 55 jobs where Deepnest
produced a layout and ties on the other (median 9.9%), and less than SVGnest on
all 36 (14.4%). Sparrow, which Nestbolt builds on, wins 8 jobs. Seven are one-sheet jobs that Nestbolt hands to
Sparrow itself after its own first layout, so Sparrow runs with slightly less time
there; it is 0.03-2.4% better on them. The eighth (two sheets) is 0.34% better.
That misses the project's own 60-second bar (wins or ties on 90% of jobs and never
more than 1% worse); the 300-second, strip-parity and speed bars are met
([status](docs/STATUS.md#v1--accepted)).

![A benchmark job as nested: frames with inserts in their windows, gears and brackets, compressed to one end of the sheet](docs/images/mechanical-mix.png)

One benchmark job exactly as nested in a 60-second development run (`m-mechanical-frame-inserts`,
seed 0, sheet turned to landscape): 138 parts, all 39 inserts placed inside frame
windows, everything packed into 56% of a 2440 × 1220 mm sheet so the rest stays one
offcut. The best competitor used 62% of the sheet on this job.

**Is it only that Rust is faster than JavaScript?** Speed is part of it: SVGnest and much of
Deepnest are JavaScript, while Nestbolt and Sparrow are Rust. More time doesn't close the gap,
though: on the 10 long jobs where Deepnest had the best other result, Nestbolt used 4.7-25.7%
less material after 30 s than Deepnest after 300 s. This doesn't separate the algorithms from
the language completely. Also, every tool ran on one core, while Deepnest uses four threads by
default; we haven't compared the tools with several cores each.

In 30 s Nestbolt matches the competitors' 300 s result on 10 of 11 jobs. The first
final run (build `484ce8b`) stopped with an error on one job; the fix is in `75cbb32`
and both runs are published. Every run, including failures, is in
[BENCHMARKS.md](BENCHMARKS.md); the [status history](docs/STATUS_HISTORY.md#v1--accepted) lists the evidence per
gate. The [results page](https://skulitom.github.io/Nestbolt/results/) shows every
per-job number, tool revision, seed and the hardware; `python scripts/reproduce.py
--phase final --final-acceptance` rebuilds the datasets, reruns what is missing and regenerates it.

## What works today

- **Import** SVG and DXF: lines, arcs, ellipses, Béziers, B-splines and NURBS, blocks,
  transforms and units, converted to millimetres. Each closed outline is a part;
  outlines inside it are its holes. Choose cutting layers, identify stock outlines,
  and review repairs and unsupported geometry. See [import options](docs/IMPORTING.md)
  and the [shop-file verification](docs/STATUS.md#v11--real-shop-files).
- **LightBurn projects** (`.lbrn2` and legacy `.lbrn`, a preview feature): nest groups as rigid units
  and export an editable `.lbrn2` per sheet, preserving original artwork, text,
  images and layer settings. Tool and output-disabled shapes stay fixed. Older
  text may need a separate native save to embed its outlines; mixed active/fixed
  groups need regrouping before nesting. Import messages explain cached text,
  bounding rectangles and missing curve controls. See [LightBurn preparation](docs/LBRN2.md#required-preparation-for-older-or-mixed-projects).
  On the CLI, `nestbolt lightburn-send` can also send exported files straight to
  a local LightBurn 2.2+ instance with a paired bearer token. See [REST setup](docs/LBRN2.md#send-an-exported-file-to-lightburn).
- **Nest** on fixed sheets: margins, part and edge spacing, several sheets, several
  stock sizes with limits, defects, remnant outlines, rotations (free, stepped or a
  list such as 0/180 for fabric grain) and mirroring. Small parts can sit inside the holes of larger parts.
  The last sheet is compressed towards one end so the offcut stays usable.
  *As many as fit* (from v0.5.0): one design with a quantity above what fits, `"mode": "fill_area"` and
  one rectangular sheet with `count: 1` fill that sheet with as many copies as the search can check (the browser
  app's **As many as fit** button sets this up); see [Scoring](docs/SCORING.md).
- **Export** one SVG and one DXF per sheet from the original curves, transformed
  rather than re-polygonised. LightBurn projects use preserving `.lbrn2` output.
  SVG parts keep their outline and hole colours, and their score lines, engraved
  fills and text move with each placement in the SVG export; see
  [SVG artwork](docs/IMPORTING.md#svg-scores-engraves-and-text-move-with-their-part).
  [Export fidelity checks](benchmarks/results/h2-training-exports-20261120/README.md) record the tested files and tolerances.
- **Closed-loop remnant & offcut export**: extract reusable rectangular
  (guillotine) or exact (true-shape subtracted) remnants from nested sheets and
  export `SHEET`-layer SVG/DXF files that re-import directly into Nestbolt for
  your next job (CLI `nestbolt offcut`, MCP `export_offcut`, and browser app).
  An [offcut line](docs/OFFCUT_LINE.md), straight or stepped, separates the unused part of each sheet, and
  [skeleton cuts](docs/SKELETON_CUTS.md) divide the scrap between the parts into pieces that can be lifted off.
- **Shop job costing & quoting**: compute exact curve cut lengths (from source
  curves, never flattened polygons), pierce counts, common-line cut savings,
  estimated machine run time, optional trailing-offcut credit and itemized
  material/machine/setup costs and a price for each design in JSON, CSV or Markdown (CLI
  `nestbolt quote`, MCP `quote_layout`, and browser app).
- **Lead-in allowances** reserve room for leads and set contour starts, with
  shortened leads and unresolved contours reported explicitly. Red LEADIN paths
  are review guides; the cutting program creates the actual leads. Imported
  LightBurn projects keep their editable contents and receive separate SVG/DXF
  cutting files. See [lead settings and CAM setup](docs/LEAD_INS.md).
- **Common-line cutting** identifies straight edges that can share a kerf-compensated cut.
  It reserves holes by default. Enable **Nest parts inside holes** and
  **Search for more shared cuts** to let frames carry inserts while the solver aligns
  outer edges. Across 13 development jobs, median cutting distance fell by
  13.031% at 0.2 mm kerf and 13.101% at 1.5 mm. Every job was within the +1%
  material limit at both kerfs. Prepare shared sections in CAM to avoid cutting them twice.
  From v0.4.0, use **Drawn lines are tool paths** or `--common-line --tool-paths`
  for drawings that already include the kerf. The export removes detected shared edges from CUT.
  [Common-line setup and per-job results](docs/COMMON_LINES.md).
- **Check** every result with an independent Clipper2 validator (overlap,
  spacing, containment, rotations, quantities). On large sheets it filters placement
  pairs by bounding box before checking their exact geometry. Invalid layouts are
  never returned.
- **Browser app** (`web/`): the same engine compiled to WebAssembly in Web
  Workers, automatic worker selection, a live view of the best layout, custom
  saved sheet presets, collapsible **Quote & Offcuts** reporting with one-click
  remnant SVG/DXF download, projects saved in the browser or as a ZIP, and five
  one-click examples. Files never leave the computer. An optional **Quick
  initial layout** setting (suggested automatically on 1,000+ part jobs) helps
  start large jobs. The browser checks and native comparisons are in the
  [browser gate evidence](benchmarks/results/h4-depth-complete-20261016.md).
- **MCP server** with `import_parts`, `nest`, `validate_layout`, `export_layout`,
  `estimate_sheets`, `export_offcut` and `quote_layout`, tested with Claude Code.
  Its budgets are repeatable (`nestbolt-work-v6` in v0.5.0, `nestbolt-work-v7` since): same build, inputs, work budget,
  seed and `threads` give the same layout unless the real-time limit (`time_limit_s`) is
  reached, which is reported explicitly. See
  [the agent interface](docs/AGENT_INTERFACE.md).

The engine builds on [jagua-rs](https://github.com/JeroenGar/jagua-rs) and
[sparrow](https://github.com/JeroenGar/sparrow) by Jeroen Gardeyn and collaborators
(arXiv [2509.13329](https://arxiv.org/abs/2509.13329)). Fixed-sheet search lays
the last sheets end to end as one walled strip and shrinks the last sheet with a
port of Sparrow's separator; parts move between sheets and an emptied sheet
disappears. Near-rectangular parts such as box panels also get a bounding-
rectangle packing start. One sheet of hole-free parts without defects is exactly
Sparrow's own strip-packing problem, where it is the state of the art, so there
Nestbolt runs unmodified Sparrow for the rest of the budget.

## Quick start

| To use Nestbolt | What to open |
| --- | --- |
| In your browser | [Open the app](https://skulitom.github.io/Nestbolt/) and try an example or drop your drawings onto the page. |
| On a 64-bit Windows 10 or 11 PC | [Download the Windows app](https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app-windows-x64.zip), extract the ZIP and open `nestbolt-app.exe`. The program is unsigned. If Windows warns you, the ZIP includes the HTML file too. |
| On a computer without internet | Copy [nestbolt-app.html](https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app.html) to it and open the file in Chrome or Edge 109+ or Firefox 115+. |
| In a terminal or an AI client | [Download the command-line tools](https://github.com/skulitom/Nestbolt/releases/latest) for Windows x64, Linux x64 or macOS Apple silicon. |

Use **Choose files** for several drawings or **Open DXF folder** for a whole
job. Check the sizes and quantities or [import an order](docs/ORDERS.md).
Choose a sheet size and press **Nest**. Point at a detail and turn the wheel to zoom,
or press **+** above the sheet.
Use **Pan** to drag the view or **Fit sheet** to see the whole layout.
To edit a part, switch **Pan** off. Select a copy by name with **Find part**
and centre it with **Zoom to part**. Drag it or use **Rotate left** and
**Rotate right**. Check the layout before downloading the sheets.
For a sorting guide, print the **Cutting list** with **Show sheet positions** on.
Use **Check sheet files** to compare a copy on a USB drive with the open job.
Check the exported outlines against your drawings in CAM before cutting.

To move your work between computers or apps, use **Project ZIP** and **Open ZIP**.
Read [where saved projects live](docs/PRIVACY.md#what-it-keeps-between-runs) before replacing the HTML file.

### Command-line tools

The install script picks the archive, checks it against the release's
checksums and puts `nestbolt` and `nestbolt-mcp` in `~/.local/bin`.

On Windows, in PowerShell:

```powershell
irm https://raw.githubusercontent.com/skulitom/Nestbolt/main/scripts/install.ps1 | iex
```

On Linux x64 or macOS with Apple silicon:

```sh
curl -fsSL https://raw.githubusercontent.com/skulitom/Nestbolt/main/scripts/install.sh | sh
```

It changes nothing else; if the folder isn't on your PATH it says how to add it.
Run the same line again to update. To remove Nestbolt, delete the two programs from the folder it names.
Use `nestbolt.exe` in a terminal. For a window with buttons, open `nestbolt-app.exe` in the Windows app ZIP.
On Linux the programs need glibc 2.28 or newer (Ubuntu 20.04, Debian 10, RHEL 8 and later);
v0.2.0 to v0.4.0 needed 2.43. Each
archive also contains the licences. The separate Windows MCPB bundle installs the server in
Claude Desktop; see
[agent setup](docs/AGENT_INTERFACE.md).

To build the development version, install Rust through rustup (the repository
selects Rust 1.98.1):

```sh
cargo build --release -p nestbolt-cli -p nestbolt-mcp
```

Nest a drawing on 600 × 400 mm sheets for 30 seconds, then price the result with your own
sheet price and hourly rate (from v0.5.0). Use a drawing of yours, or save
[parts.svg](https://raw.githubusercontent.com/skulitom/Nestbolt/main/examples/parts.svg) in the folder you work in:
the program archives don't include the [examples](examples).

```sh
nestbolt nest parts.svg --sheet 600x400 --quantity 4 --seconds 30
nestbolt quote parts-nested --cut-speed 1200 --sheet-cost 8 --machine-rate 40 --format markdown
```

If you unpacked an archive yourself, open the terminal in that folder and write `.\nestbolt.exe` in PowerShell
or `./nestbolt` on Linux and macOS. After `cargo build` it is `target/release/nestbolt`.

`parts-nested/` holds one SVG and one DXF per sheet, and everything `quote`, `offcut`
and `export` need. The defaults are a 5 mm margin and 1 mm between
parts. Set them with `--margin` and `--spacing`; `--sheet 24x12in` takes inches,
`--quantity frame=4 --quantity parts-2=12` nests just those parts, by id or by name in the drawing
(v0.6.0 names the parts left out and takes `plate=4` for the only part of
`plate.dxf` and `*.dxf` for every drawing in a folder, in PowerShell and cmd too),
`--rotations 0,180` keeps a grain direction and `--fill` fits as many copies of one part as it can
(`--fill=frame` when the drawing has several).
`nestbolt nest --help` lists the rest.

For everything else, write a request file such as
[nest-request.json](https://raw.githubusercontent.com/skulitom/Nestbolt/main/examples/nest-request.json). In v0.4.0 and earlier this is the only way:

```sh
nestbolt import parts.svg --output library.json
nestbolt nest --library library.json --request nest-request.json --out-dir run --seconds 30
```

Engraved text and marks are left out of the exported DXF files, with a warning, unless you name their layer:
`--engrave-layers ENGRAVE` on `nest` or `import` (from v0.6.0) moves them with their part and
keeps them on that layer. For a drawing without layers, name a colour, `'#0000ff'`, `text` for all text, `open` for open lines or (on main after v0.7.0) `around-holes` for outlines around a part's holes. Text is drawn as single lines, since
some laser programs leave live text out; `--live-text` keeps it as text. See [engraving in DXF files](docs/IMPORTING.md#engraving-in-dxf-files).

For drawings with larger gaps, `import --close-gaps 0.05` explicitly repairs up
to 0.05 mm and reports every repair's position and size. It is off by default;
the silent join limit remains 0.005 mm. The UI and MCP expose the same option.
See [import options and reports](docs/IMPORTING.md).
Lead reservations and contour starts are available in the browser, request JSON
and `nest --lead-in --kerf ...`; see [settings and LightBurn setup](docs/LEAD_INS.md).

A request names library parts with quantities and the sheets in millimetres:

```json
{
  "parts": [{"id": "parts-1", "quantity": 4}, {"id": "parts-2", "quantity": 12, "rotations": {"kind": "free"}}],
  "sheets": [{"width_mm": 600, "height_mm": 400, "margins_mm": {"left": 5, "right": 5, "bottom": 5, "top": 5}}],
  "spacing_mm": 1.0,
  "edge_spacing_mm": 1.0
}
```

`margins_mm` keeps parts off a sheet's edges and `edge_spacing_mm` is added to it, so
here parts stay 6 mm away. To give one distance, use `edge_spacing_mm` alone: margins count from the
rectangle around a leftover, while edge spacing also follows its outline and defects.

`run/` then holds `layout.json`, `report.json`, `sheet-0.svg`/`sheet-0.dxf` and so on, and
(from v0.5.0) `library.json`. Existing files are never overwritten. `nestbolt export` re-exports a
layout; `nestbolt validate` checks a polygon job and layout; `nestbolt offcut`
extracts reusable rectangular or exact remnant SVG/DXF files on the `SHEET`
layer; `nestbolt quote` computes exact curve cut length, pierce count, run time
and shop cost (JSON, CSV or Markdown); and `nestbolt lightburn-send` sends a
file to a local LightBurn 2.2+ REST listener (`127.0.0.1:19520`).

DXF files list parts inside a hole first, then holes, then outer contours (from v0.6.0), so nothing
drops before it is cut if your cutting software follows the file. Many programs sort cuts themselves: check there.

`nestbolt nest` runs several searches at the same time, each on one processor thread with its own
seed, and keeps the best layout: half of the computer's threads, at most four, or as many as
`--threads <n>` says. Earlier releases ran one search. The `seed` in `report.json` belongs to the best search.

Add `--repeatable`
to `nestbolt nest` or `nestbolt sheets` for a deterministic work budget instead of
wall-clock time: the same inputs, budget and seed then give the same layout, with one search
unless you add `--threads`. On a
machine much slower than the reference PC, `--time-limit <seconds>` allows more real
time for the same work (the default is `--seconds`).
The optional `--quick-start` setting tries a conservative initial arrangement
before improving it. It is off by default and may use more material. The browser
calls it **Quick initial layout** under Advanced; request JSON and MCP use
`"quick_start": true`. Original geometry, spacing, stock limits and rotation
permissions still apply. Unsupported stock or angle rules use the ordinary
constructor.

`nestbolt nest --anchor bottom-left` (or `"placement_anchor": "bottom-left"` in
the request) moves each plain sheet's packing as one piece toward that corner
inside the margins and edge spacing. Use `bottom-right` for the other corner.
Reported material never increases. Sheets with defects or outlines stay in
place. `report.json` lists each sheet's move. Releases through v0.2.0 refuse the field.

`nestbolt nest --keep layout.json` (or a `"keep"` layout in the request; the MCP
`nest` tool also takes `keep_layout_path`) leaves those placements where they
are and nests the remaining copies around them, on their sheets first and then
on further sheets. Use it to add parts to a sheet that is already nested, or to
nest again around parts that must not move. A sheet `count` includes the kept
sheets, holes of kept parts stay empty, and `--anchor` is refused. In the
browser, click a part in the result to select it, drag it or use the arrow keys
to move it, press R to turn it and L to lock it. Every move is checked by the
validator, downloads wait for a valid layout, and **Nest** places the other
parts around the locked ones: lock all, change the parts list and press Nest to
add parts to a layout. Releases through v0.2.0 refuse the field.

**A sheet is already cut.** Add `--cut-sheets sheet-0` to `--keep layout.json` (from v0.6.0; the MCP
`nest` tool takes `cut_sheets`). Nothing is added to that sheet and it gets no second cut file; the parts on
the other sheets are nested again. Without it, `--keep` may add parts to a sheet you have already cut. In the browser, tick
**Already cut** under the sheet and the ZIP download leaves it out. Enter revised totals including the copies
already cut or locked, even if you cut the last sheet first. The app checks for whole quantities of at least one
and a maximum of 10,000 copies per board. Use **×** to leave out an unlocked part.
`quote <new run> --since <earlier run>` says what the
change costs at the same prices, and so does the quote in the browser once a sheet is marked as cut.

**Use up a leftover first.** The search uses the least material overall, whatever order the
sheets are listed in, so it may leave a leftover unused; the summary then says `Not used`.
To fill it before the other sheets, give it a `count` and `"use_first": true` (from v0.6.0). Its outline
can come from a drawing imported with the parts: a `SHEET` layer, whose name `import` prints (`sheet_outlines`), or
(from v0.6.0) a drawing of just the leftover, by its part id such as `leftover-1`:

```json
"sheets": [
  {"id": "leftover", "from_import": "scrap-sheet-1", "count": 1, "use_first": true},
  {"id": "full", "width_mm": 1000, "height_mm": 500}
]
```

In the browser, tick **Use first** beside the sheet's count. For a price, `nestbolt quote run --sheet-cost 38 --stock-cost
leftover=0` makes that stock free; without `--stock-cost` (from v0.6.0) it is charged like a full sheet.
The browser's quote has a price box for each sheet size: enter 0 for the leftover. *On main after v0.7.0,* a quote names
the sheets that have no price, since its total leaves them out. It also says when a machine rate or pierce time came
without a cutting speed, since the cut length is then not in the time or the cost.

`nestbolt completions <shell>` prints a completion script for bash, zsh, fish,
elvish or PowerShell, for example
`nestbolt completions fish > ~/.config/fish/completions/nestbolt.fish`. Releases
before v0.4.0 do not have it.

File formats are described by the [JSON Schemas](schemas/README.md).

## Browser app

[Open the hosted app](https://skulitom.github.io/Nestbolt/) and pick an example
(finger-jointed boxes, letters inside letters, a 138-part mechanical kit, a
FreeSewing T-shirt pattern on a fabric roll, interlocking gears), or drop your
own SVG/DXF files. LightBurn import (a preview feature), lead allowances and the
large-drawing features are in the release, the hosted app and a local build.
The best layout so far is drawn while the search runs, and each sheet shows the
box around its parts and the clear offcut left above them.
The **mm**/**in** switch beside Sheets shows and takes lengths in millimetres or inches, and
`?units=in` in the address opens the app in inches; exports and saved projects stay in millimetres, unless
**DXF files in inches** is ticked under the result (from v0.6.0).
Guides: [free nesting for laser cutting](https://skulitom.github.io/Nestbolt/free-nesting-software-laser-cutting/), [Nestbolt vs Deepnest and SVGnest](https://skulitom.github.io/Nestbolt/deepnest-alternative/), [nesting SVG and DXF in the browser](https://skulitom.github.io/Nestbolt/nest-svg-dxf-in-browser/) and [the five examples](https://skulitom.github.io/Nestbolt/nesting-examples/).

![The mechanical-kit example in the browser app: 138 parts on one plywood sheet in 30 seconds, inserts inside the frames, the clear offcut shaded above the dashed box around the parts](docs/images/browser-example.png)

To build it locally you need the `wasm32-unknown-unknown` target, `wasm-bindgen-cli`
0.2.129 and Node.js 24; then open the printed address:

```sh
cd web && npm ci && cd ..
python scripts/build_web.py
npm --prefix web run preview
```

`python scripts/build_web.py --test` also runs the Playwright tests in Chromium
and Firefox.

For a [timed, offline workshop trial](docs/WORKSHOP_TRIAL.md), run
`python scripts/build_web.py --workshop`. Extract
`target/Nestbolt-workshop-trial.zip` and open `START-HERE.html`.
To [review returned reports](docs/WORKSHOP_TRIAL.md#review-returned-reports)
offline, open `target/workshop-review/REVIEW-REPORTS.html` separately.

`python scripts/build_web.py --offline` also writes the whole app into one HTML file of about 7.5 MB,
`target/offline-app/nestbolt-app.html`. Copy it to a computer and open it in the browser there. It imports, nests and saves
files like the hosted app, and its own policy keeps it off the network. It was tried in Chrome and
Edge 159 and Firefox 162, and in Playwright's builds of Chromium 109 and Firefox 115, the last
versions for Windows 7. Before you move or replace the file, download a **Project ZIP** of each saved
project ([why](docs/PRIVACY.md#what-it-keeps-between-runs)).

On Windows, `nestbolt-app.exe` shows that same
file with no browser around it and saves to your Downloads folder. It needs 64-bit Windows 10 or 11
and Microsoft WebView2, which Windows 11 has and most Windows 10 PCs too; without that part it opens
the file in the browser.
Releases from v0.6.0 attach both as `nestbolt-app-windows-x64.zip`. To build it on Windows, run the
command above, then `cargo build --release --manifest-path desktop/Cargo.toml`.

## Use from agents

Register the MCP server with an absolute path, for example in Claude Code:

```sh
claude mcp add --transport stdio --scope local nestbolt -- /path/to/nestbolt-mcp
```

The server reads and writes only inside its working directory (or
`NESTBOLT_WORKSPACE`). [docs/AGENT_INTERFACE.md](docs/AGENT_INTERFACE.md) covers
Claude Code, Codex and Claude Desktop, the request format and the rules.

In Claude Code you can install the plugin instead. It registers the server and adds the `nestbolt` skill, and starts
`nestbolt-mcp` from your PATH, so put it there first from the
[latest stable release](https://github.com/skulitom/Nestbolt/releases/latest):

```text
/plugin marketplace add https://raw.githubusercontent.com/skulitom/Nestbolt/main/.claude-plugin/marketplace.json
/plugin install nestbolt@nestbolt
```

Then restart Claude Code.

For Codex, Cursor, Kimi Code, OpenCode and the other agents the open-source [skills CLI](https://skills.sh) supports,
the same skill installs with `npx skills add skulitom/nestbolt-plugin`. That small repository holds the same skill, so
the CLI doesn't have to clone this one, whose benchmark results take about 5 GB. The skill doesn't start the server:
register `nestbolt-mcp` as well (below for Kimi Code, OpenCode and DeepSeek Harness;
[docs/AGENT_INTERFACE.md](docs/AGENT_INTERFACE.md#connecting) for Codex and other `mcpServers` clients). The skill's own
setup notes assume Claude Code; in other agents, register the server as shown here. The skills CLI needs Node.js 22.20
or newer, and it reports installs to the skills.sh leaderboard unless `DISABLE_TELEMETRY=1` or `DO_NOT_TRACK=1` is set.

**Kimi Code, OpenCode and DeepSeek Harness.** Extract `nestbolt-mcp` from the
[latest stable release](https://github.com/skulitom/Nestbolt/releases/latest) archive for your platform (check it against
`SHA256SUMS`) and give its absolute path (`nestbolt-mcp.exe` on Windows, where forward slashes work, for example
`C:/Tools/nestbolt-mcp.exe`). Set `NESTBOLT_WORKSPACE` to the folder with your cutting files, because clients start
servers in different folders. A `nest` call can run for up to 300 seconds, or up to 600 when its `time_limit_s` is set. Kimi Code and
DeepSeek Harness stop waiting for a tool after 60 seconds by default, so each block below allows 330 seconds (raise it
if you set a longer `time_limit_s`); OpenCode's `timeout` covers tool calls too.

- **Kimi Code CLI:** put this in `~/.kimi-code/mcp.json` (or `.kimi-code/mcp.json` in a trusted project); `/mcp`
  shows it:

  ```json
  {
    "mcpServers": {
      "nestbolt": {
        "command": "/absolute/path/to/nestbolt-mcp",
        "args": [],
        "env": { "NESTBOLT_WORKSPACE": "/absolute/path/to/your/cutting/files" },
        "toolTimeoutMs": 330000
      }
    }
  }
  ```

- **OpenCode:** add it under `mcp` in `opencode.json` (the project's, or `~/.config/opencode/opencode.json`);
  `opencode mcp list` shows it connected:

  ```json
  {
    "$schema": "https://opencode.ai/config.json",
    "mcp": {
      "nestbolt": {
        "type": "local",
        "command": ["/absolute/path/to/nestbolt-mcp"],
        "environment": { "NESTBOLT_WORKSPACE": "/absolute/path/to/your/cutting/files" },
        "timeout": 330000
      }
    }
  }
  ```

- **DeepSeek Harness:** add this to `~/.dsh/cordis.patch.yml`; the tools appear as `mcp__nestbolt__nest` and so on:

  ```yaml
  - insert:
      - id: mcp-nestbolt
        name: '@deepseek-ai/dsh-mcp-client'
        config:
          serverName: nestbolt
          transport: stdio
          command: /absolute/path/to/nestbolt-mcp
          args: []
          env:
            NESTBOLT_WORKSPACE: /absolute/path/to/your/cutting/files
          toolCallTimeoutMs: 330000
  ```

Checked on 5 November 2026 on Windows with the v0.1.0 server: OpenCode 1.19.5 lists it as connected; Kimi Code 2.5.0
finds all five tools; DeepSeek Harness 0.2.1-rc.5 accepts the patch, but the harness itself needs a DeepSeek key to
start, so the server wasn't started from it. Driven directly over stdio from another folder, the server read and wrote
only inside `NESTBOLT_WORKSPACE`.

## Built on Nestbolt

- [LaserNest v0.2.0](https://github.com/nelinnemann/rustlasernest/releases/tag/v0.2.0)
  embeds the [Rust engine and validator](https://github.com/nelinnemann/rustlasernest/blob/v0.2.0/src/nestbolt.rs#L115-L147)
  to compare layouts for steel parts. In the developer's
  [verification run](https://github.com/nelinnemann/rustlasernest/blob/v0.2.0/docs/VERIFICATION.md#L24-L61),
  Nestbolt and LaserNest's specialist algorithm each fit 92 pieces of 8 mm
  steel on two sheets. LaserNest selected its own layout on the tie. The
  same report records an edge-fit rejection on a separate 4 mm job.
- [NestB](https://cads.cz/en/tips.asp?id=15224) on cads.cz: in its own page's words, a "free AutoCAD add-on app for
  2D nesting (based on Nestbolt)". It is a separate project, which we have not reviewed or run.

## Development

Rust applications can [pin the engine and validator in Cargo](CONTRIBUTING.md#pin-the-rust-crates-in-cargo)
without downloading the benchmark history.

```sh
python scripts/check.py
python scripts/sheets_batch.py --cpu 0 --cpu 2 --seconds 60
```

The first runs format, lint, all Rust and Python tests, WebAssembly builds,
notice and dataset checks; add `--web` for the browser build and tests. The second runs the development benchmark (held-out
jobs excluded) and writes an audited report under `benchmarks/results/`.

| Path | Purpose |
| --- | --- |
| `crates/core` | Geometry import/export, sheet search, separator, part-in-part |
| `crates/cli` | Command-line interface |
| `crates/mcp` | Native stdio MCP server |
| `crates/validator` | Independent Clipper2 checker and material scoring |
| `crates/wasm` | WebAssembly boundary for the browser app |
| `web` | Browser app (Preact, Vite) and its Playwright tests |
| `desktop` | The browser app in a Windows program (WebView2), outside the workspace |
| `benchmarks` | Frozen datasets, competitor runners and all results |
| `docs/PLAN.md` | Original v1 plan and acceptance gates |
| `docs/PLAN_V1_1.md` | Current shop-file and cutting-feature plan |
| `docs/STATUS.md` | Current state: gates, releases and open work |
| `docs/STATUS_HISTORY.md` | Dated checkpoints and evidence up to 2026-11-27 |

Every benchmark run, including failures, is logged in [BENCHMARKS.md](BENCHMARKS.md).

## Sibling tools

Nestbolt belongs to a family of free, MIT-licensed tools for agents by the same author. These run locally as MCP servers:

- [Anode](https://github.com/skulitom/Anode): a hidden background Windows desktop where agents automate and test GUI
  apps, take screenshots and run headed browser tests without taking over the user's screen.
- [Pixelbolt](https://github.com/skulitom/Pixelbolt): pixel art and sprite animation from editable JSON recipes,
  exported as sprite sheets, atlases, animated PNGs and GIFs.
- [Cutbolt](https://github.com/skulitom/Cutbolt): a video editing engine with exact timelines, captions and rendering.
- [Inkbolt](https://github.com/skulitom/Inkbolt): vector and raster image editing for diagrams and illustrations,
  with SVG import and SVG and PDF export.

## Progress and licence

Progress counts finished milestones only; see [docs/STATUS.md](docs/STATUS.md).
Nestbolt is [MIT](LICENSE). jagua-rs is an unmodified MPL-2.0 dependency; the
separator in `crates/core/src/separate.rs` is adapted from Sparrow (MIT).
[THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES) records every dependency and licence.
