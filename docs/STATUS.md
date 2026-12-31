# Status — 2026-12-31

This page is the current state in one screen. Every dated checkpoint, failed
trial and superseded result up to 2026-11-27 is kept unchanged in the
[status history](STATUS_HISTORY.md); every benchmark run is in
[BENCHMARKS.md](../BENCHMARKS.md).

## At a glance

| | State |
| --- | --- |
| v1 (fixed-sheet nesting) | **Accepted** on 2026-10-13. Final run: 8.5% less material at the median at 60 s; the 60-second win-rate bar was missed |
| v1.1 (real shop files) | **75% of milestone weight.** Five of six gates complete; import acceptance (H2) stays open |
| Stable release | [The newest release](https://github.com/skulitom/Nestbolt/releases/latest), with its date, notes and downloads |
| MCP Registry | [Nestbolt's entry](https://registry.modelcontextprotocol.io/v0.1/servers?search=io.github.skulitom/nestbolt&version=latest), published separately, so it can name an older version |
| Preview release | [v0.2.0-alpha.1](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0-alpha.1), 2026-10-16, superseded by v0.2.0 |
| `main` | [Compare main with v0.7.0](https://github.com/skulitom/Nestbolt/compare/v0.7.0...main). The [hosted browser app](https://skulitom.github.io/Nestbolt/) is deployed manually from `main`. |

Progress counts completed milestone weights only. The published benchmark
figures belong to the frozen build `75cbb32`; nothing on `main` makes a new
comparison against other tools. A new claim needs a new final run with a fresh
held-out set and fresh seeds.

## v1.1 — real shop files

[Plan](PLAN_V1_1.md) · [milestone weights](PLAN_V1_1.md#7-milestones-progress-weights)

| Gate | Weight | State | Evidence |
| --- | ---: | --- | --- |
| H1 — messy-file corpus | 15% | Complete | [Frozen corpus and split](../benchmarks/results/h1-freeze-20261013.md): 534 inputs, 338 labels, 25 files held out |
| H2 — import robustness | 25% | **Open** | [Training results and reader checks](../benchmarks/results/h2-training-exports-20261120/README.md), [gate decision](../benchmarks/results/h2-gate-decision-20261020.md) |
| H3 — LightBurn round-trip | 25% | Complete | [Full requirement review](../benchmarks/results/h3-complete-20261015.md) |
| H4 — curve-heavy parts in the browser | 15% | Complete | [Completion evidence](../benchmarks/results/h4-depth-complete-20261016.md) |
| H5 — common-line cutting | 15% | Complete | [13-job confirmation](../benchmarks/results/h5-rigid-host-rows-20261120.md) |
| H6 — lead-in allowances | 5% | Complete | [Gate evidence and material costs](../benchmarks/results/h6-complete-20261015.md) |

**H2 is open by decision.** The gate needs exact imports on at least 95% of the
25 held-out files, which is 24 files. Two of the 25 are deliberate negatives,
so the frozen labels cap the count at 23 (92%). On 2026-10-20 Artem chose to
keep the gate as written ([reviewed decision 8](PLAN_V1_1.md#10-reviewed-decisions)),
so H2 earns no completion credit. Three held-out LightBurn projects have been
evaluated once; the other 22 files remain reserved.

What the importer does on the files it may be tuned on, as of `bf9eaa62`
(2026-11-20):

- all 313 training files reproduce their reviewed outcomes: 291 imports and 22
  rejections that name the repair;
- every exported contour re-imports within 0.01 mm (largest distance
  0.003302 mm), checked with independent SVG and DXF readers;
- all 183 robustness files import or fail clearly within 0.837 s.

**H5 passed with two options enabled:** *Nest parts inside holes* and *Search
for more shared cuts*. The 13-job development comparison saved a median 13.031%
of cutting distance at 0.2 mm kerf and 13.101% at 1.5 mm. All 234 layouts
validated, and every job stayed within +1% material of ordinary nesting.
Common-line mode still reserves holes by default.

<a id="on-main-since-v064"></a>

## In v0.7.0 since v0.6.4

The [release build](https://github.com/skulitom/Nestbolt/actions/runs/52870610806) used
[`c4be6575`](https://github.com/skulitom/Nestbolt/commit/c4be65755dd5aa43051527ac349a031ccea0c74c). GitHub's digests
of all eight downloads match [SHA256SUMS](https://github.com/skulitom/Nestbolt/releases/download/v0.7.0/SHA256SUMS).

- **Long tapers and L sections.** The search on the clock can turn every second
  [tapered part](EMBEDDING.md#when-two-tapers-can-share-a-sheet) by 180° or
  [stagger L sections](EMBEDDING.md#when-long-l-sections-can-share-a-row), and
  fit short parts between them. It does so on one size of clear rectangular
  stock, and only a complete layout on fewer sheets that passes the independent
  check replaces the usual one. Repeatable searches keep their schedule.
- **Too little stock.** When the stock is certainly too small for the order, the
  message says how many sheets it needs at least instead of blaming a part.
- **Moving parts.** The sheet [stays where it is](https://github.com/skulitom/Nestbolt/pull/149)
  when a move does not fit, a long list of sheets
  [scrolls back up](ORDERS.md#zoom-anywhere-on-the-sheet) with the wheel, and Tab
  [no longer slides the app](https://github.com/skulitom/Nestbolt/pull/152) out of a wide window.
- **Engraving frames.** When no layer of a DXF has a cutting name, the import
  names layers whose closed outlines are [cut out of parts](IMPORTING.md#layers-and-colours)
  on another layer, and the browser app asks about them.
- **Older DXF code pages.** `GB2312`, `BIG5`, `KSC5601` and `DOS932` are read. A
  drawing that names no code page gets a message if its names may be wrong.
- **Drawings that do not open.** [Leave it out](https://github.com/skulitom/Nestbolt/pull/148)
  gives up the places of a drawing whose parts were locked or cut, so that Nest goes on.
- **Windows app.** Its [icon](https://github.com/skulitom/Nestbolt/pull/142) is sharp at every screen scale.

<a id="on-main-since-v063"></a>

## In v0.6.4 since v0.6.3

The [release build](https://github.com/skulitom/Nestbolt/actions/runs/52543813167) used
[`2c0e960e`](https://github.com/skulitom/Nestbolt/commit/2c0e960e55f8ccec6e4a989c22d1f2f8efe8fca0). All eight downloads passed
[checksum](https://github.com/skulitom/Nestbolt/releases/download/v0.6.4/SHA256SUMS)
and GitHub build provenance checks.

[Edge on Windows](https://github.com/skulitom/Nestbolt/actions/runs/52552895784/job/162599665922) opened the
released HTML offline. Both Ctrl+A in the native file dialog and folder
selection imported all 24 synthetic DXFs. Moving and rotating one part
left the other 23 cuts unchanged. **Check sheet files** matched the
edited DXF and skipped a stale backup.

- A [small slip while clicking](https://github.com/skulitom/Nestbolt/pull/143)
  now selects a part without moving it. Drag at least four screen pixels to
  move it. Panning or [zooming](https://github.com/skulitom/Nestbolt/commit/eba44d38da5b6ace153cbe6edd9c6738f73eb234)
  takes keyboard focus out of form fields so the next arrow key cannot
  resize the sheet by accident. A selected part keeps its keyboard controls.
  See the [v0.6.3 workaround](ORDERS.md#zoom-anywhere-on-the-sheet).
- The sheet search now tries a checked rectangle layout if its collision
  guard rejects a near full-width panel. The [two-part example](EMBEDDING.md#when-a-part-almost-spans-the-sheet)
  fits a 1479.95 mm panel on 1500 mm stock with 10 mm margins in both
  wall-clock and repeatable searches. If the panel is too wide, the app
  and the polygon job APIs show the width left after reserving clearance
  at both edges.
- Slower machines can [allow more time for the same search](ORDERS.md#repeating-a-search-on-a-slow-computer)
  with **Wait up to** in the app or `timeLimitSeconds` in the JavaScript package.
  The app warns if a repeatable search stopped early, even on a different
  worker from the one whose layout it kept.

<a id="on-main-since-v062"></a>

## In v0.6.3 since v0.6.2

The [release build](https://github.com/skulitom/Nestbolt/actions/runs/52505818458) used
[`7e0a2af1`](https://github.com/skulitom/Nestbolt/commit/7e0a2af1f28e861a1aba471afac6856aff79c2c3). All eight downloads have
[checksums](https://github.com/skulitom/Nestbolt/releases/download/v0.6.3/SHA256SUMS)
and GitHub build provenance attestations.

[Edge on Windows](https://github.com/skulitom/Nestbolt/actions/runs/52509760510/job/162452283876)
opened the published HTML offline. Both Ctrl+A in the native Open dialog
and folder selection imported 24 DXFs. Moving and rotating one L-shaped
part 90° left the other 23 cuts unchanged. Wheel and button zoom with
no part selected gave a byte-identical DXF. **Check sheet files** matched
the edited DXF in the selected folder and skipped an old copy in a
subfolder. These automated tests used synthetic drawings. A first-time
operator trial and physical cutting remain unverified.

- **[Zoom anywhere on the sheet](ORDERS.md#zoom-anywhere-on-the-sheet).** Point at
  a detail and turn the wheel, or use the + and − buttons. Switch on **Pan**
  to drag across parts without moving them. **Fit sheet** restores the whole
  layout. Thanks to drdjeggers-cmyk for the [workshop example](https://github.com/skulitom/Nestbolt/issues/115#issuecomment-8175805595).
- **One part on a clear sheet.** A single curved part with a lead-in could
  time out on a busy PC. When the allowed angles are all multiples of 90°
  on one size of plain rectangular stock, Nestbolt can now
  [check the fit directly](SEARCH_CONTRACT.md#two-timings).
- **Filling a leftover first.** On a busy computer, preparing a small
  leftover could stop the entire job with most of its time still unused.
  A [timed search](SEARCH_CONTRACT.md#two-timings) can now give the first
  filling pass more time while keeping at least half the remaining budget
  for the other sheets.
- **[Check sheet files](ORDERS.md#check-sheet-files).** Compare a sheets
  ZIP or DXF folder with the open job offline. Nestbolt names missing, changed
  and extra files, including sheets that have since been marked cut. Downloads
  and checks show sheet progress and can be cancelled. Each operation checks
  the whole layout once per board and produces the files one at a time.
- **[Drawing warnings at the machine](ORDERS.md#what-goes-to-the-workshop).**
  The browser marks affected designs on the printed cutting list and in
  CSVs. When an import needs review, the ZIP names the drawings and sheet
  files to compare in `CHECK-BEFORE-CUTTING.txt`.
- **Parts that are not nested.** The command line and the MCP server name
  the drawings whose [crossing outlines](IMPORTING.md#structured-diagnostics-for-library-users)
  the import skipped, in the summary and in `report.json`, and the designs
  of which a fill mode placed no copy.
- **An even bow tie** is no longer read as an empty outline. As a cutout
  it went missing from its plate.
- **A `#` in a drawing's or a layer's name** no longer hides the size
  warning of the command line and the MCP server.
- **Shortcuts.** R, M, L and Ctrl+Z also work in keyboard layouts without
  Latin letters, such as Russian, and Option+R on a Mac.

<a id="on-main-since-v061"></a>

## In v0.6.2 since v0.6.1

[Release build](https://github.com/skulitom/Nestbolt/actions/runs/52419961181)
from [`d8a6732a`](https://github.com/skulitom/Nestbolt/commit/d8a6732aeecbfc61ed4ad892b8d5078003a3bdc8).
All eight downloads have [checksums](https://github.com/skulitom/Nestbolt/releases/download/v0.6.2/SHA256SUMS)
and GitHub build provenance attestations.

[Edge on Windows](https://github.com/skulitom/Nestbolt/actions/runs/52424609043/job/162169783532)
opened the published HTML offline. The native Open dialog with Ctrl+A
and the folder picker each selected 24 DXFs. The folder test also checked
order quantities and skipped a backup copy in a subfolder. Both exported
DXFs retained all 24 cuts after moving and turning one bracket 90°. The
other 23 stayed in place. This was an automated test with synthetic
drawings. A first-time operator trial and physical cutting remain unverified.

- **[Folder import](ORDERS.md#from-a-usb-drive).** When the job folder
  contains a single CSV or TSV and there is no pending order, select
  **Review quantities from** to check it alongside the drawings. The
  quantities change only when you choose **Apply order**.

- **[Large orders](ORDERS.md#when-a-large-order-runs-out-of-time).** Jobs
  that may fit one sheet and jobs using **Quick initial layout** can now
  show a checked layout before the engine prepares the detailed search.
  Choose **Stop and use this layout** to check the quantities right away.
  For parts with holes, the browser can show a simpler arrangement while
  it looks for ways to fit smaller parts inside. The progress bar updates
  without refreshing the whole parts table. When a [timed order on plain
  stock](ORDERS.md#when-a-large-order-runs-out-of-time) runs long, the
  browser can finish on a complete layout after checking it independently.
- **Offline startup.** The single HTML file decodes the embedded engine
  with the browser’s built-in decoder where available. Older browsers fill
  a single buffer. Both paths check the full engine before opening a job.
  The app passes the checked bytes directly to each worker, so importing,
  nesting and saving no longer require decoding the engine again.
- **Taking work offline.** The next site build links straight to the
  [latest stable HTML](https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app.html).
  Take a **Project ZIP** too. Use **Open ZIP** in the downloaded app
  to continue an existing job.
- **Reopening projects.** Both browser saves and Project ZIPs get a fresh
  geometry and quantity check on each nested board. An invalid layout stays
  editable and is left out of the cutting files. A damaged board list that
  could hide drawings on the next save leaves the open job unchanged.
- **[Skipped outlines](ORDERS.md#a-first-job).** A warning stays beside
  the layout when import skips a degenerate contour. A self-crossing
  cutout can be missing even when quantities match.
- **[Sorting on the shop floor](ORDERS.md#what-goes-to-the-workshop).**
  The cutting list can show and print each design's positions on its sheet.
  Select a small map to see the same copies among the surrounding parts.
- **[Find part](ORDERS.md#finding-a-copy).** Jump to a placed
  copy by filename, part, sheet or copy number. Step through the same
  design across sheets, including locked and already cut copies. **Zoom
  to part** enlarges a small copy for editing. **Fit sheet** restores
  the whole sheet.
- **Editing.** An interrupted check keeps the edit for **Retry check** or
  **Undo**. Cutting files and new cut marks wait for a successful check.
  Escape cancels a drag and disables edit shortcuts until a
  copy is selected again. In v0.6.1, [click empty sheet space](ORDERS.md#turning-a-part-on-the-sheet)
  to finish editing.
- **DXF names.** A `#` in a filename or layer no longer hides the board
  choices. Reopening `rail.dxf` leaves `rail.dxf#2.dxf` and its quantities
  in place.
- **ZIP dates.** Project and cutting ZIPs use a fixed, valid date so
  that Windows can extract them and repeated saves stay reproducible.
- **[Workshop trial](WORKSHOP_TRIAL.md).** A separate offline kit lets
  a first-time user try a sample order. The reviewer can compare reports
  and print the first attempt alongside the outcome.

## In v0.6.1 since v0.6.0

[Release build](https://github.com/skulitom/Nestbolt/actions/runs/52324793771)
from [`d670b69f`](https://github.com/skulitom/Nestbolt/commit/d670b69fc381bb6e5d44fa5d053635a00577cbaa).
All eight downloads have [checksums](https://github.com/skulitom/Nestbolt/releases/download/v0.6.1/SHA256SUMS)
and GitHub build provenance attestations.

[Edge on Windows](https://github.com/skulitom/Nestbolt/actions/runs/52337201960/job/161871014479)
opened the released HTML offline. Ctrl+A selected all 24 DXFs in the native
Open dialog. The native folder picker also selected all 24, skipped an
older copy in a backup folder and matched the CSV order. Both tests moved
one bracket and rotated it 90°. The exported DXFs kept the other 23 cuts
in place.

- **Project safety.** A batch shows its progress and stays in the original
  job while the files load. Nestbolt checks ZIP entries and required fields
  before replacing the current job. For split jobs, keep the original ZIP
  and [check the boards after reopening](ORDERS.md#what-goes-to-the-workshop).
  A damaged board list can still leave drawings out of the next save in v0.6.1.
- **Drawn sheets.** Requesting mirrored copies of parts keeps the original
  sheet outline and no longer creates a mirrored sheet.
- **[Timed workshop trial](WORKSHOP_TRIAL.md).** Test the first order and
  a revision from a USB drive. The offline checker compares the exported
  contours with the sample designs and checks the sorting counts. The
  [report viewer](WORKSHOP_TRIAL.md#review-returned-reports) groups first
  attempts by build and keeps practice and automation separate. A first
  unassisted operator run is still needed to evaluate the five-minute goal.
- **Workshop controls.** [Open a DXF folder](ORDERS.md#from-a-usb-drive)
  with all its drawings selected. Subfolders are skipped. A single CSV or TSV
  appears by name above the drawings for optional review. The picker distinguishes
  a pending order from a same-named file in the folder. Select a nested copy to
  see its angle and turn it above the sheet. The drawing stays in place as you
  select it.
- **Workshop orders.** Drop a CSV with the drawings or paste from a spreadsheet.
  Check filenames, part IDs and quantities before applying. A saved job remembers
  the order across boards and compares each design with the copies already cut.
  A mismatch stops nesting and cutting downloads. A partial order requires an
  explicit choice before downloading the sheets. [Print a cutting list](ORDERS.md)
  or use the counts and per-sheet CSVs in the cutting ZIP.

## In v0.6.0 since v0.5.0

[Release build](https://github.com/skulitom/Nestbolt/actions/runs/52205132181)
from [`608cd6fa`](https://github.com/skulitom/Nestbolt/commit/608cd6fad67dcbf23ad8034e9317618720c44577).
All eight downloads have [checksums](https://github.com/skulitom/Nestbolt/releases/download/v0.6.0/SHA256SUMS)
and GitHub build provenance attestations.

- **Offline app.** Take [one HTML file](https://github.com/skulitom/Nestbolt/releases/download/v0.6.0/nestbolt-app.html)
  to a computer without a network, or open the [Windows app](https://github.com/skulitom/Nestbolt/releases/download/v0.6.0/nestbolt-app-windows-x64.zip).
  Use **Project ZIP** to move jobs between them. See [privacy and storage](PRIVACY.md).
- **Shop jobs.** Keep engraving and pockets with each part, create mirrored pairs,
  split a drawing by board and preserve already-cut sheets when the order changes.
  The ZIP includes all nested boards. Check the [import guide](IMPORTING.md) for details.
- **DXF.** Choose inches or curves drawn with only circular arcs and lines. Parts inside
  holes precede the holes and outer contours in the file.
- **Quotes and stock.** Price each size, allow for multiple passes and engraving time,
  quote an order change, turn a drawn remnant and use leftovers first.
- **Search.** The CLI and MCP server can run several searches in parallel.
  [Work clock version 7](SEARCH_CONTRACT.md#calibration) changes the search for
  orders over 12 sheets and jobs with limited stock.
- **First use.** The Windows tools include `START-HERE.txt` and accept `*.dxf`.
  Use the filename for a one-part drawing when specifying quantities. The result names
  unrequested designs. `nestbolt-mcp --version` and `--help` now work without a client.

## In v0.5.0 since v0.4.0

All of this is in v0.5.0.

- **MCP server:** the tool list is 14 KB instead of 64 KB; a finished layout's path replaces the library
  and request in the tools that follow `nest`; margins and rotations have short forms; `nest` replies with a summary,
  per-sheet part counts and an optional picture; refusals name what would work. See
  [an ordinary job](AGENT_INTERFACE.md#an-ordinary-job).
- **Command line:** `nestbolt nest parts.svg --sheet 600x400` imports, nests and exports in one step, and
  `quote` and `offcut` need only the run folder (`export` also a new `--out-dir`). See the [quick start](../README.md#quick-start).
- **First layout:** jobs with many different parts and holes prepare each part's shape once instead of once
  per host, on all cores. On the command line, the 45 letters of the browser app's example get a first
  layout in 1.3 s instead of 7.8 s, and a 3 s budget works where it used to return nothing.
- **Browser:** when parts have holes, a quick valid layout appears before the holes are
  filled: 1.3 s instead of 26 s for the letters example in Chromium on the reference PC.
- **Installing:** `scripts/install.sh` and `scripts/install.ps1` fetch, check and place a
  release's programs.
- **Browser app:** imported parts and their sizes come first, with layer choices closed unless a file
  needs them; a part larger than every sheet is marked before nesting; errors stay in view beside
  **Nest**; **Stop and use this layout** keeps the best layout so far instead of discarding it; drawings
  can be dropped anywhere on the page. Lengths can be shown and typed in inches
  ([#98](https://github.com/skulitom/Nestbolt/pull/98)), and the app can be opened from LightBurn or MillMage
  as a web tool ([#95](https://github.com/skulitom/Nestbolt/pull/95); not tried inside LightBurn).
- **As many as fit:** a `fill_area` job with one design on one rectangular sheet searches for the highest
  count, so its repeatable layouts differ from v0.4.0's (work clock version 6;
  [#100](https://github.com/skulitom/Nestbolt/pull/100), [#107](https://github.com/skulitom/Nestbolt/pull/107)).
- **Linux:** the released tools need glibc 2.28 instead of 2.43
  ([#106](https://github.com/skulitom/Nestbolt/pull/106)).
- **WebAssembly package:** each release attaches `nestbolt-wasm-<version>.tgz`
  ([#99](https://github.com/skulitom/Nestbolt/pull/99)); its replies name the `algorithm` and say why a search
  did not run as asked ([#89](https://github.com/skulitom/Nestbolt/pull/89)).

## In v0.4.0 since v0.3.0

All of this is in v0.4.0.

- **Drawn tool paths:** for drawings whose lines already include the kerf,
  `--common-line --tool-paths` (`"common_line": {"tool_paths": true}`, the
  browser's **Drawn lines are tool paths**) lets parts touch, exports each
  detected shared edge once on COMMON and keeps the rest of each outline on CUT
  ([#76](https://github.com/skulitom/Nestbolt/issues/76),
  [#77](https://github.com/skulitom/Nestbolt/pull/77)); see
  [common-line cutting](COMMON_LINES.md#lines-that-already-include-the-kerf).
- **Common-line kerf mode:** a curved hole adds the curve allowance between
  parts only when parts may go inside it, or on a sheet with defects when the
  search needs it ([#77](https://github.com/skulitom/Nestbolt/pull/77)); kept
  sheets get the same clearance as other sheets with defects
  ([#83](https://github.com/skulitom/Nestbolt/pull/83)).
- **Shell completions:** `nestbolt completions <shell>` prints a completion
  script for bash, zsh, fish, elvish or PowerShell
  ([#80](https://github.com/skulitom/Nestbolt/pull/80)).
- **DXF import reports:** an entity in paper space is reported as
  `paper_space` even when it is also hidden or not a cut outline
  ([#82](https://github.com/skulitom/Nestbolt/issues/82),
  [#85](https://github.com/skulitom/Nestbolt/pull/85)).
- **Docs:** pinning the Rust crates in Cargo without the benchmark history
  ([#87](https://github.com/skulitom/Nestbolt/pull/87)) and a
  [privacy page](PRIVACY.md).

## In v0.3.0 since v0.2.0

All of this is in v0.3.0.

- **Editable layouts:** a request's `keep` layout (CLI `--keep`, MCP
  `keep_layout_path`) leaves those placements where they are and nests the
  remaining copies around them, to add parts to a nested sheet or to nest again
  around parts that must not move. In the browser a placed part can be selected,
  dragged, moved with the arrow keys, turned and locked; the validator checks
  each move and downloads wait for a valid layout.
- **Placement anchor:** an opt-in `placement_anchor` (`bottom-left` or
  `bottom-right`, CLI `--anchor`) moves each plain rectangular sheet's parts
  into a corner after the search
  ([#59](https://github.com/skulitom/Nestbolt/pull/59)).
- **Spacing:** parts keep the edge spacing, not the part spacing, from usable
  sheet edges ([#71](https://github.com/skulitom/Nestbolt/pull/71)), and only
  the part spacing between each other when the edge spacing is larger
  ([#73](https://github.com/skulitom/Nestbolt/pull/73)).
- **Artwork:** SVG parts keep their contour colours, score lines, engraves,
  text and embedded images through to the exported sheet
  ([#72](https://github.com/skulitom/Nestbolt/pull/72)); DXF parts keep their
  colours and, with an explicit selection, marks; parts with artwork are
  never mirrored ([#74](https://github.com/skulitom/Nestbolt/pull/74)).
- **DXF import:** rational SPLINEs (NURBS circles and arcs) are read instead of
  skipped ([#70](https://github.com/skulitom/Nestbolt/pull/70)).
- **Import speed:** each loop's parent is found through a tree of loop bounds
  rather than by testing every other loop, so 10,000 holed parts no longer
  take seconds ([#75](https://github.com/skulitom/Nestbolt/pull/75)).
- **Validator:** each violation names its placements as data
  ([#69](https://github.com/skulitom/Nestbolt/pull/69)).
- **Packaging:** releases attach a small source archive and tag archives leave
  the benchmarks out ([#68](https://github.com/skulitom/Nestbolt/pull/68)); a
  typed npm API over the WebAssembly engine, not yet published on npm
  ([#64](https://github.com/skulitom/Nestbolt/pull/64)).

## In v0.2.0 since the preview

All of this is in v0.2.0.

- **Engine:** moved to jagua-rs 2.0.0 and Sparrow `73c02f65`
  ([#52](https://github.com/skulitom/Nestbolt/pull/52)). At 60 seconds over
  three development seeds, the ported build used less material than the
  previous `main` on 43 of 65 jobs and more on 16; the median change was
  -0.20%. All 390 layouts validated. jagua-rs 2.0.0 removes short edges from
  its own collision outlines, which left no margin at corners when spacing
  was near zero; the separation now covers it, and rejected constructor
  trials fell from up to eight per run to none in 8,640. The repeatable work
  clock is `nestbolt-work-v5`. Browser performance and the common-line
  comparison have not been rerun on this engine.
  [Runs, margins and calibration](../benchmarks/results/jagua-2-port-20261127.md)
- **Common-line cutting** completed its gate
  ([#27](https://github.com/skulitom/Nestbolt/pull/27)).
- **DXF import:** binary DXF and every `$INSUNITS` length unit from 1 to 21
  ([#41](https://github.com/skulitom/Nestbolt/pull/41)), −Z extrusion, MINSERT
  and paper-space handling ([#22](https://github.com/skulitom/Nestbolt/pull/22)),
  listed layers that are off or frozen
  ([#39](https://github.com/skulitom/Nestbolt/pull/39),
  [#48](https://github.com/skulitom/Nestbolt/pull/48)), truncated binary files
  reported as such ([#47](https://github.com/skulitom/Nestbolt/pull/47)).
- **SVG import:** cutouts drawn with explicit units or compact point lists
  ([#29](https://github.com/skulitom/Nestbolt/pull/29),
  [#30](https://github.com/skulitom/Nestbolt/pull/30)).
- **Import diagnostics as data:** structured warnings
  ([#26](https://github.com/skulitom/Nestbolt/pull/26)) and the report returned
  with an import that finds no part
  ([#44](https://github.com/skulitom/Nestbolt/pull/44)).
- **Larger jobs:** up to 10,000 parts
  ([#42](https://github.com/skulitom/Nestbolt/pull/42)), an indexed clearance
  validator and repeatable budgets that hold on large jobs
  ([#50](https://github.com/skulitom/Nestbolt/pull/50)).
- **Free rotation:** parts that fit only between quarter turns are placed, and
  parts that fit no sheet are named
  ([#40](https://github.com/skulitom/Nestbolt/pull/40)); an interrupted search
  keeps its typed error ([#46](https://github.com/skulitom/Nestbolt/pull/46)).
- **Shop workflow:** offcut and remnant export that re-imports as stock, job
  quotes from exact curve lengths, and a client for LightBurn's local REST API
  ([#50](https://github.com/skulitom/Nestbolt/pull/50)).
- **Library use:** drawing import and export build without the nesting engines
  ([#25](https://github.com/skulitom/Nestbolt/pull/25)); a small pinned checkout
  is [documented](../CONTRIBUTING.md#use-the-rust-crates-from-a-small-checkout)
  ([#28](https://github.com/skulitom/Nestbolt/pull/28)).

## Open work

- **H2** stays open as described above.
- **Re-measure on the new engine:** browser performance (H4) and the
  common-line comparison (H5) were measured on jagua-rs 1.1.0 and have not been
  rerun on 2.0.0.
- **Crate distribution**
  ([#13](https://github.com/skulitom/Nestbolt/issues/13)): the crates are not on
  crates.io. `nestbolt-core` depends on Sparrow from Git, which crates.io does
  not accept; `nestbolt-validator` has no such dependency.
- **Releases:** see the [newest release](https://github.com/skulitom/Nestbolt/releases/latest). The MCP Registry can list an older one. Releases and registry publication
  happen on Artem's instruction; since 2026-12-15 that includes a weekly
  release when `main` is green and has user-facing changes.

## v1 — accepted

Closed on Artem's acceptance on 2026-10-13
([plan decision 5](PLAN.md#9-decisions-artem-2026-10-11-and-later)). The
[final acceptance run](https://skulitom.github.io/Nestbolt/results/) used build
`75cbb32`, seeds 1000–1004 and ten held-out maker jobs.

| Gate | Result |
| --- | --- |
| G1 — every layout valid | Met: 375/375 at 60 s, 60/60 at 300 s, 60/60 at 30 s, 65/65 strips |
| G2 — less material than the best competitor, 60 s | **Not met as written.** Median 8.52%, but 48 of 56 wins or ties (85.7% against the 90% required) and two jobs more than 1% worse. Every loss is against Sparrow, seven of the eight on one-sheet jobs |
| G2 — 300 s | Met: median 9.61%, 11 of 11, worst +0.84% |
| G3 — strip parity with Sparrow | Met: median −0.002%, worst +0.72% |
| G4 — speed | Met: 10 of 11 |
| G5 — browser quality and scale | Met |
| G6 — export fidelity and opening | Met |
| G7 — real MCP client | Met |
| G8 — one-command reproduction | Met |

The milestone table, per-gate evidence and the first final build that crashed
on one job are in the [status history](STATUS_HISTORY.md#v1--accepted).
