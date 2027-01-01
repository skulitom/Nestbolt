# Nestbolt as a nesting library for your own program

Nestbolt is a free, open-source (MIT) nesting library that your own program can call. It places irregular 2D parts on
fixed sheets and offcuts: your program gives it SVG or DXF drawings, quantities and sheet sizes, and gets back a layout
that an independent check has passed, with the place of every placed part, and each sheet as SVG or DXF. There are three
ways to call it: run the [command line](#run-the-command-line) from any language, link the
[Rust crates](#link-the-rust-crates), or load the WebAssembly build ([from Node](#webassembly-from-node), or
[in a page or an add-on](#in-a-web-page-or-an-add-on-that-ships-it)). The
[newest release](https://github.com/skulitom/Nestbolt/releases/latest) has all three, including the Rust source.
Use the release downloads. These packages are unavailable on crates.io and npm.
The Rust and WebAssembly functions can change between versions, so pin one.

The original measurements used v0.2.0 (the tag `1c2a354c`, 28 November 2026) on Windows 11 with an AMD Ryzen 9 7950X3D, on
1 December 2026. [What was not measured](#not-measured) is at the end.

## Run the command line

The CLI reads and writes files and prints JSON, so any language can drive it. From the release archive (`nestbolt` is on
PATH, and `parts.svg` and `nest-request.json` are the repository's [examples](../examples)):

```sh
nestbolt import parts.svg --output lib.json
nestbolt nest --library lib.json --request nest-request.json --out-dir out --seconds 10 --repeatable --seed 1
```

The second command writes `job.json`, `request.json`, `layout.json`, `report.json` (from v0.5.0 also
`library.json`) and one SVG and DXF for each sheet into `out`, and fails if the result does not pass the independent check. In `report.json`, `validation.valid` is `true`, with
32 parts placed on 1 sheet in this run. A run that fails exits with a code
other than 0; `nest` also prints JSON progress lines to stderr when it succeeds, so go by the exit code. Existing files are never overwritten: if one of its files is
already in `out`, the run stops with an error (before v0.5.0 it could leave files it had already written), so give it a new folder. The request format is in [schemas/](../schemas/README.md).

From v0.5.0, one command does both steps:

```sh
nestbolt nest parts.svg --sheet 600x400 --margin 5 --spacing 1 --quantity 4 --out-dir out --seconds 10 --repeatable
```

- A folder that already holds a run is refused before the search starts.
- The last stderr line is `{"stage": "done", "out_dir": …, "summary": …}`: the folder, and the result in a sentence. A
  drawing's import warnings come in a line with `"stage": "import"`.
- `nestbolt quote out`, `nestbolt offcut out` and `nestbolt export out --out-dir again` need only the folder.
- In a terminal, `nest` prints words instead of JSON. Piped output is JSON as before.

**Parts inside holes.** When every part is to be placed (`"mode": "all"`, the default), small parts may go inside the
holes of larger ones. A small part goes in only if it may turn with the larger one, so under a larger part with free
rotation only small parts with free rotation do. The search puts no part in a hole in the fill modes, none in the holes
of parts given to `--keep`, and none in a common-line job unless `--common-line-part-in-hole`
(`"allow_part_in_hole": true` in the request) is given. `parts_in_holes` in `report.json` counts them. With `--keep` that
number can be too low, except in a common-line job, where it counts every part in a hole, kept ones included.

### On a server or in a container

Your own web service, or a job in your own container, can run the same command line. For Linux, the
[newest release's assets](https://github.com/skulitom/Nestbolt/releases/latest) include
`nestbolt-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` (`vX.Y.Z` is the release's version), the Linux x64 tools (a glibc build), and
`nestbolt-vX.Y.Z-source.tar.gz`, the
[source archive](../CONTRIBUTING.md#use-the-rust-crates-from-a-releases-source-archive), from which
`cargo build --release -p nestbolt-cli -p nestbolt-mcp` builds them. The release workflow checks that both tools start on GitHub's Ubuntu
runner; nothing on this page was measured on Linux or in a container.

**glibc** (from v0.5.0): the Linux tools need glibc 2.28 or newer, so they start on Debian 10, Ubuntu 20.04,
RHEL 8 and later. The release workflow links them in a manylinux_2_28 container (AlmaLinux 8) and fails if either needs
a newer glibc; like most Rust programs they also load `libgcc_s.so.1`, which distroless or static base images lack. The
Linux tools of v0.2.0 to v0.4.0 need glibc 2.43 (`readelf -V nestbolt`) and stop with ``version `GLIBC_2.43' not found``
on any older glibc, such as Debian 12, Ubuntu 24.04 or RHEL 9; there, use v0.5.0 or later, or build from the source
archive. Alpine and other musl systems need a build from source.

**Checking the download:** `SHA256SUMS` in each release lists the SHA-256 of every archive. From v0.6.0, each archive also has its own `<archive>.sha256`, so a setup script can fetch the two and run
`sha256sum --check nestbolt-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz.sha256` in that folder.

Give each job its own new `--out-dir`, since a run stops rather than overwrite a file, and go by the exit code. Repeatable runs (`--repeatable`)
started together on a busy machine may report `"repeatable": false`; `--time-limit` gives the same work more time
([repeatable results](#before-you-rely-on-it)).

#### A program that calls `nestbolt nest` many times

For a planner or a batch job that runs `nestbolt nest` for job after job, three options of `nest` set how long each
search takes ([search contract](SEARCH_CONTRACT.md#two-timings)):

- `--seconds` is the budget, 60 by default. Without `--repeatable` it is real time on the wall clock: the result
  depends on the machine's speed and on what else runs, and is never reported as repeatable.
- `--repeatable` gives the search a fixed work budget instead: half of `--seconds` (`WORK_SHARE`, 0.5), counted in
  seconds of the reference PC. The whole of `--seconds` stays a hard real-time limit. If that limit comes first, the
  search stops, returns its best checked layout, and `report.json` says `"repeatable": false`.
- `--time-limit`, only with `--repeatable`, raises that real-time limit without changing the work, so a machine slower
  than the reference PC can still finish it. It cannot be lower than `--seconds`.

On a small server:

- **To make each call shorter, lower `--seconds`.** (From v0.6.0, a run without `--repeatable` may still take
  about five seconds, if its first layout does.) In a repeatable run it sets the work, and the limit too unless
  `--time-limit` is given; `--time-limit` changes no work. The promise of the same layout covers the same job,
  engine version, seed and budget, so a new budget is a new search: compare layouts made with the same `--seconds`.
- **If repeatable calls report `"repeatable": false`, raise `--time-limit`, not `--seconds`.** The work stays the same,
  so a run that now finishes it gets the same layout as a run that finished it before, on the same build and
  platform.
- **What stays identical when only `--time-limit` changes:** the layout, the scores and the exports, as long as both
  runs report `"repeatable": true`. Changing `--seconds` or `--seed`, switching between wall-clock and repeatable runs,
  or turning `--quick-start` on or off is a different search and can give a different layout, so store them with the
  job. Floating-point libraries may differ between operating systems, so equal layouts across platforms are not
  promised.

If you pinned v0.2.0 and move to a version from v0.3.0 through v0.7.0:

- `--seconds` (default 60), `--seed`, `--repeatable` and `--time-limit` mean the same across these versions. The repeatable work
  clock is `nestbolt-work-v5` up to v0.4.0, `nestbolt-work-v6` in v0.5.0 and `nestbolt-work-v7` since. New in v0.3.0: `--keep` and `--anchor`;
  in v0.4.0: `--tool-paths`; in v0.5.0: drawings, `--sheet` and the other options of the one-step `nest`.
- From v0.3.0:
  - a job whose part spacing and edge spacing differ can give a different layout with the same seed and budget,
    because of the spacing fixes;
  - a sheet size whose margins and spacing leave no room takes no parts instead of failing the job;
  - the same SVG or DXF can import differently (artwork on a part, rational splines, no mirroring of parts with
    artwork);
  - SVG exports write a part with artwork as one group in its colours, not on the CUT layer;
  - a library written by v0.3.0 or later can carry `artwork`, which v0.2.0 refuses as an unknown field; libraries
    written by earlier releases still load. v0.2.0 also refuses a request with `keep` or `placement_anchor`.
- From v0.4.0:
  - a common-line job in kerf mode whose outer outlines are all straight and whose parts have curved holes, with
    parts kept out of the holes (no `--common-line-part-in-hole`), can give a different layout than v0.3.0; other
    jobs nest as in v0.3.0;
  - a DXF import report can name `paper_space` where v0.3.0 named `hidden` or `not_cut_geometry`, and its per-reason
    counts move with it; the parts are the same;
  - v0.3.0 and earlier refuse a request with `common_line.tool_paths`.
- From v0.5.0:
  - the run folder also gets `library.json`, stderr ends with a `"stage": "done"` line, and a folder that already holds
    a run, another `library.json` or a file named `sheet-…` is refused before the search;
  - a run on the clock whose parts have holes starts searching sooner, so its layout can differ;
  - `fill_area` results can change, as the paragraph after this list says.
- From v0.6.0, wall-clock `nest` can use several threads. Pass `--threads 1` for a single search.
  The repeatable work clock is version 7. Orders over 12 sheets and jobs with limited stock can produce
  different layouts. Older releases reject new options such as `cut_sheets`, `dxf_arcs` and `dxf_inches`.
  See the [v0.6.0 upgrade notes](https://github.com/skulitom/Nestbolt/releases/tag/v0.6.0).
- From v0.6.1, `mirrored_copies` affects parts only. A drawn sheet keeps
  its original outline even when importing mirrored parts from the same drawing.
- The JSON schemas gained fields in v0.3.0, and the request schema gained `common_line.tool_paths` in v0.4.0. A
  program that reads the reports should read the [v0.3.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.3.0),
  [v0.4.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.4.0) and
  [v0.5.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.5.0) notes' "Check before you upgrade" and "Fixes"
  before it upgrades.

v0.5.0 has work clock version 6. Under the conditions in
[scoring](SCORING.md#fill-and-strip-jobs), a `fill_area` job with one design on a rectangular stock of exactly one
sheet (`count: 1`) searches for as many copies as fit, so its repeatable layouts differ from v0.4.0's; unless it reaches
the quantity or the area bound first, that search uses its whole work budget: on six ornament designs, a repeatable
run of 60 seconds took 15 to 50 seconds of real time on the reference PC, so a slower computer may need a larger
`--time-limit` to stay repeatable. Every other job replays as in version 5
([calibration](SEARCH_CONTRACT.md#calibration)).

## Link the Rust crates

To let Cargo download v0.3.0's, v0.4.0's or v0.7.0's code without the benchmark history, replace the two
`nestbolt-*` lines below with the [pinned Git dependencies](../CONTRIBUTING.md#pin-the-rust-crates-in-cargo).
For local path dependencies as shown, extract the 768,038-byte v0.7.0
[source archive](../CONTRIBUTING.md#use-the-rust-crates-from-a-releases-source-archive)
into `nestbolt-src` beside your application, or use a
[sparse checkout](../CONTRIBUTING.md#use-the-rust-crates-from-a-small-checkout).

```toml
[package]
name = "embed-check"
version = "0.1.0"
edition = "2024"

[dependencies]
anyhow = "1.0"
serde_json = "1.0"
nestbolt-core = { path = "../nestbolt-src/crates/core" }
nestbolt-validator = { path = "../nestbolt-src/crates/validator" }
```

```rust
use nestbolt_core::clock::Timing;
use nestbolt_core::project::{Library, Request};
use nestbolt_core::sheets::Options;

fn main() -> anyhow::Result<()> {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="200mm" viewBox="0 0 300 200">
        <rect x="0" y="0" width="60" height="30"/><circle cx="150" cy="100" r="25"/></svg>"#;
    let library = Library::import(&[("parts.svg".into(), svg.into())], &Default::default())?;
    let parts: Vec<_> = library.parts.iter().map(|p| serde_json::json!({"id": p.id, "quantity": 6})).collect();
    let request: Request = serde_json::from_value(serde_json::json!({
        "parts": parts,
        "sheets": [{"width_mm": 300, "height_mm": 200}],
        "spacing_mm": 2, "edge_spacing_mm": 3
    }))?;
    let prepared = request.prepare(&library)?;
    let (result, _cutting) = prepared.optimize(
        Options {
            seconds: 5.0, seed: 1, timing: Timing::Work,
            time_limit: Some(60.0), ..Default::default()
        },
        |_progress, _layout| {},
    )?;
    // Check the layout again from the original polygons, with the separate validator crate.
    let (job, _) = request.job(&library)?;
    let report = nestbolt_validator::job::validate(&job, &result.layout)?;
    println!("valid: {}, placed: {} of 12, repeatable: {}", report.valid, result.layout.placements.len(), result.repeatable);
    for file in library.export_files(&request, &result.layout, None, None)? {
        println!("{}: {} bytes", file.name, file.text.len());
        std::fs::write(&file.name, file.text)?;
    }
    Ok(())
}
```

Run `cargo run --release` from the application directory. With `Timing::Work`,
`seconds` sets the search budget. The separate `time_limit` lets that much
work take up to 60 seconds on a slower computer. Without it the example can
hit a five-second deadline and report `repeatable: false` even when all 12
parts fit and the layout is valid.

Using [v0.7.0's snapshot](../CONTRIBUTING.md#pin-the-rust-crates-in-cargo) on Linux
with Rust 1.98.1 (31 December 2026), the example printed the following output.
Three runs produced identical SVG and DXF files.

```text
valid: true, placed: 12 of 12, repeatable: true
sheet-0.svg: 2110 bytes
sheet-0.dxf: 12245 bytes
```

Earlier Windows checks with v0.3.0 (12 December 2026), v0.4.0 (17 December
2026) and v0.5.0 (22 December 2026, Rust 1.98.1) also placed all 12 and
reported a valid, repeatable layout. Their SVGs were 2,110 bytes and their
DXFs were 13,445 bytes.

With `default-features = false`, `nestbolt-core` alone gives drawing import and
export, remnant extraction and job quoting, without building the nesting engines; a program that inspects a DXF with it was built
and run here, and `cargo tree` lists neither jagua-rs nor Sparrow for it. The program above needs the default features: `project`, `optimize` and the
nesting search sit behind the `search` feature.

### When a part almost spans the sheet

The [two-part example](../examples/edge-fit-job.json) has a 1479.95 mm panel
on 1500 mm stock with 10 mm margins. Centring it leaves 0.025 mm inside
each margin. The job requires 0.005 mm there and 4.01 mm between parts.
The collision outlines include an extra rounding guard. From v0.6.4,
when that guard rejects the panel, `sheets::optimize` tries a layout
using the original bounding rectangles. It accepts a complete layout
only after checking the original polygons and requested spacing.

From the repository or extracted source archive, run

```sh
nestbolt sheets --job examples/edge-fit-job.json --output layout.json --seconds 1
nestbolt validate --job examples/edge-fit-job.json --layout layout.json
```

Expect two parts on one sheet and a valid layout. To repeat the search,
add `--repeatable --time-limit 30` to the first command. This gives a
slower machine up to 30 seconds to complete the same one-second work
budget. Check that the result says `"repeatable": true`.

The panel width limit is 1479.990 mm after allowing for both edges.
The search accepts that exact width and rejects 1479.991 mm. Keep the
actual margins and clearances in the job.

The rectangle layout needs one clear rectangular stock size, `mode: "all"`
and a permitted multiple of 90° for each part. Call `sheets::optimize`
directly. A separate `PreparedJob::ensure_parts_fit` pre-check tests only
the conservative collision outlines and can reject a valid job early.

**With v0.6.1 through v0.6.3**, add `--quick-start` to the first command
or set `quick_start: true` in `sheets::Options`. This places the example
on one sheet but can still reject the exact 1479.990 mm fit. It can
change the layout, so save the option with the job for
[replay](SEARCH_CONTRACT.md#two-timings).

When a part is too wide, keep the original part id in the message you
show the operator. Rust callers of `sheets::optimize` can read it from
`error.downcast_ref::<nestbolt_core::construct::Unfit>()`. From v0.6.4,
`format!("{error:#}")` also shows the part size before rotation,
the largest available sheet inside its margins and the space left after
edge clearance. `nestbolt sheets` and JavaScript's `nestJob` include the
same detail. Measurements use the job's units. They give an upper bound
on available space for a remnant or a sheet with defects.

### When two tapers can share a sheet

**From v0.7.0.** A tapered part can leave a strip of usable
space beside its narrow end. If a second copy may turn 180°, the two
can share that space without mirroring either part. The wall-clock
search tries this automatically after finding a complete layout.
It needs one clear rectangular stock size, `mode: "all"` and quarter-turn
orientations that fit. The long parts must span more than half the usable
length and be too long to fit across the sheet. For smaller pieces the
packer checks the gaps on every sheet to preserve reusable end strips.

![The same seven pieces on five sheets in v0.6.4 and three in v0.7.0. Each pair of opposing tapers fits beside a rail.](images/opposing-tapers.svg)

Both layouts above passed the v0.6.4 validator. The second layout
uses the allowed half-turn on two copies and keeps every part face up.

From a checkout of v0.7.0 or later, build the CLI and try the
[seven-piece order](../examples/taper-job.json).

```sh
cargo build --locked --release -p nestbolt-cli --bin nestbolt
target/release/nestbolt sheets --job examples/taper-job.json --output tapers.json --seconds 3 --seed 0
target/release/nestbolt validate --job examples/taper-job.json --layout tapers.json
```

Look for three sheets. The wide panel takes one. Each remaining sheet
holds two tapers and a rail. The first preview may still show five
sheets. Wait for the final layout and check all seven placements.
The `--repeatable` schedule skips this extra attempt.

Set `"count": 2` on the stock to see how a shortage is diagnosed.
The seven parts need 134,507.7 mm². The two sheets offer only
110,200 mm² inside the margins, even before spacing. The panel fits
on its own. The order needs at least three sheets.

### When long L sections can share a row

**From v0.7.0.** The [angle order](../examples/angle-job.json)
has 12 left angles, 6 right angles and 12 mounting tabs. The long legs
fit side by side when each short arm sits a little higher or lower than
the next. Turning a part 180° keeps the same face up. The example
defines the left and right shapes separately.

![The same thirty pieces on two sheets with v0.6.4 and one with v0.7.0. The short arms step past each other and the tabs fill the spaces on both sides.](images/staggered-angles.svg)

From a checkout of v0.7.0 or later, run

```sh
cargo build --locked --release -p nestbolt-cli --bin nestbolt
target/release/nestbolt sheets --job examples/angle-job.json --output angles.json --seconds 3 --seed 0
target/release/nestbolt validate --job examples/angle-job.json --layout angles.json
```

Look for 30 placements on one 200 × 300 mm sheet, at least 1 mm between
parts and 5.2 mm to each sheet edge. Both layouts above passed the
v0.6.4 validator. The extra attempt uses the same wall-clock budget
as [opposing tapers](#when-two-tapers-can-share-a-sheet). Check the
final result, since a preview can show more sheets. With `"count": 1`
on the stock, the same example checks whether the order fits the one
available sheet.

If several sheets are needed, short arms can face inward in pairs on
the last one. This keeps the ends level. The packer tries the channels
between the legs for smaller parts before using the full-width strip
at the end.

## WebAssembly from Node

`nestbolt-wasm` is described in its `Cargo.toml` as "WebAssembly entry points for the Nestbolt browser app". The calls
below are the app's: most take and return JSON strings, some with positional arguments (`export_sheet` returns SVG or DXF text), and nothing
promises that they stay the same between releases. With the Rust target `wasm32-unknown-unknown` and `wasm-bindgen-cli` 0.2.129 installed, from the checkout
above:

```sh
cargo build --release --locked -p nestbolt-wasm --target wasm32-unknown-unknown
wasm-bindgen --target web --out-dir pkg target/wasm32-unknown-unknown/release/nestbolt_wasm.wasm
```

The `.wasm` file is 4,450,375 bytes before `wasm-bindgen` and 3,941,196 after it. This script nests twelve parts into an
L-shaped offcut; save it beside `pkg/` and run it with Node 24:

```js
// Nest SVG parts into an irregular offcut with Nestbolt's own WebAssembly build (tested on Node 24; no other packages).
// pkg/ is what `wasm-bindgen --target web` writes from `cargo build -p nestbolt-wasm --target wasm32-unknown-unknown`.
import { readFileSync, writeFileSync } from 'node:fs';
import { initSync, import_files_with_options, import_sheet, nest, export_sheet } from './pkg/nestbolt_wasm.js';
initSync({ module: readFileSync(new URL('./pkg/nestbolt_wasm_bg.wasm', import.meta.url)) });
const svg = body => `<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="200mm" viewBox="0 0 300 200">${body}</svg>`;
const parts = svg('<rect id="tag" x="0" y="0" width="60" height="30"/><circle id="coaster" cx="150" cy="100" r="25"/>');
const offcut = svg('<path d="M0 0 H300 V80 H140 V200 H0 Z"/>'); // an L-shaped remnant, 300 x 200 mm overall
const library = JSON.parse(import_files_with_options(JSON.stringify([{ name: 'parts.svg', text: parts }]), '{}'));
const [outline] = JSON.parse(import_sheet('offcut.svg', offcut, '{}')).outlines;
const request = { parts: library.parts.map(p => ({ id: p.id, quantity: 6, rotations: { kind: 'step', degrees: 90 } })),
  sheets: [{ id: 'offcut', width_mm: outline.width_mm, height_mm: outline.height_mm, count: 1,
    outline_mm: outline.outline_mm, outline_tolerance_mm: outline.tolerance_mm }],
  spacing_mm: 2, edge_spacing_mm: 3, mode: 'fill_area' };
const [lib, req] = [JSON.stringify(library), JSON.stringify(request)];
const result = JSON.parse(nest(lib, req, 5, 1, true, 0, () => {})); // a repeatable 5-second work budget, seed 1
const layout = JSON.stringify(result.layout);
writeFileSync('offcut-nested.svg', export_sheet(lib, req, layout, result.layout.sheets[0].id, 'svg', true));
console.log(`valid: ${result.validation.valid}, placed ${result.layout.placements.length} of 12 parts, see offcut-nested.svg`);
```

It printed `valid: true, placed 12 of 12 parts, see offcut-nested.svg`. Run twice, it wrote the same file both times. The last argument of `export_sheet` draws the stock as its bounding rectangle
(300 × 200 mm here), not as the L; the parts themselves stay out of the missing corner. The hosted app's copy of the engine was 3,941,428 bytes (1,312,800 compressed) when
checked on 1 December 2026; its file name is a content hash, so it changes whenever the engine does and there is no stable link to it.

## The npm package

The repository includes an unpublished ESM package in `npm/`. It wraps the browser engine with a typed object API
and checks arguments before calling WebAssembly. See the [package examples and API](../npm/README.md).

Each GitHub release from v0.5.0 on attaches it, packed, as `nestbolt-wasm-<version>.tgz` (checked by `SHA256SUMS`), so
it installs by the release's address with no registry:
`npm install https://github.com/skulitom/Nestbolt/releases/download/vX.Y.Z/nestbolt-wasm-X.Y.Z.tgz`.
It is not on npm, and its name there is not decided.

### In a web page or an add-on that ships it

A web page can carry this package and nest on the user's own computer, and so can an add-on whose palette is a web
page. Serve the page over HTTP or HTTPS, with the `.wasm` file as `application/wasm`: when the page is opened from disk
(`file://`), Chromium refuses both the module Worker and the engine file. A page that has to work from disk can carry both
inside itself, as the browser app's [one-file form](../web/offline/main.tsx) does: classic Workers made from blobs, each with the engine in
its own code. No add-on's embedded browser was tried here.
v0.4.0 and earlier releases have no package file.

**What the file holds:** `index.js` (the [functions](../npm/README.md#api)) and `index.d.ts` (their TypeScript types);
the engine, `engine/nestbolt_wasm.js` and `engine/nestbolt_wasm_bg.wasm`, two files of one build to keep together;
`LICENSE`, `THIRD_PARTY_NOTICES` and `Sparrow_LICENSE`, to keep with the copy you ship; and the package's README and
`package.json`. It has no user interface, nothing that draws on screen (`exportSheet` returns a sheet as SVG text) and
no Worker file. Those are the browser app's, in [`web/`](../web); the package's README has a small
[Worker example](../npm/README.md#browser-worker).

**Workers.** One `nest` call is one search on one thread, and it blocks that thread until it ends, so call it in a
module Worker. The package has no worker setting: your page decides how many Workers it starts. The browser app starts
several with the same library, request and seconds and the seeds `seed`, `seed + 1` and so on, waits for all of them,
and keeps the best valid layout, as [`scoring.ts`](../web/src/scoring.ts) compares them: the fewest sheets, then the
least `material_area` (`fill_area`: the most area first; `fill_priority`: the most copies of the highest priority
first, then of the next). So more Workers do not shorten the wait or speed up one search. They try more seeds in the
same time, for a better chance of a good layout. Each loads its own copy of the engine, with its own memory, and gets less done when many run at once. The
app's own numbers, in [`app.tsx`](../web/src/app.tsx) and [`worker-policy.ts`](../web/src/worker-policy.ts): at most
one fewer than the logical processors the browser reports, never more than 8, and 4 to start with where that allows;
to limit memory, at most 2 above 1,000 copies, and 1 when the copies' outlines add up to 500,000 points or more.

**Time.** `seconds` is the budget of each `nest` call: required, above 0 and at most 300. More seconds let the search
go on improving its layout, which can save material but is not promised; an easy job can end early.

- By default it is real time. The app starts at 30. Loading the engine and importing drawings are not part of it.
- With `repeatable: true` it sets a fixed amount of work, half of `seconds` on the reference PC
  ([search contract](SEARCH_CONTRACT.md#two-timings)). By default the real-time limit is `seconds`.
  If the limit comes first, a returned layout has `repeatable: false`. From v0.6.4, both
  `nest` and `nestJob` accept `{ seconds: 1, seed: 1, repeatable: true, timeLimitSeconds: 30 }` to
  allow up to 30 real seconds for the same work. Keep `seconds` and `seed` fixed when retrying.
  The optional limit ranges from `seconds` to 3600. With the raw WebAssembly bindings, it is the
  last argument after `first_look` in `nest` and after `progress` in `nest_job`.
  Versions through v0.6.3 have no separate limit in JavaScript. Check `repeatable` on every run.
  On one job (42 small copies on two sheets, `main` on 22 December 2026, Chromium 156,
  that PC), 1 second was never enough, 2 not always and 6 were: the work took about 4.4 seconds, against 2.9 with the
  native command line.
- If no complete layout is found in time, `nest` throws an `engine` error. From v0.6.0, a search in real time
  may take up to five seconds to build its first layout, even when `seconds` is less; up to v0.5.0, one or two seconds
  could fail on a busy computer even for a few plain parts. The error's text may ask for more time even when the
  real cause is too few sheets (`count`). In the fill modes, copies that do not fit are left out without an error.
- To stop a search early, terminate its Worker. Its result is lost. Only layouts that your Worker has already posted to
  the page from `onProgress` remain (`liveIntervalSeconds` above 0). Up to v0.5.0 a search in a fill mode may report
  none; from v0.6.0, it reports its first layout, unless it places nothing.

**Following releases.** Install one version by its release address, as above, rather than copy files from the hosted
app, which is deployed from `main` between releases too; to host the app itself, [build it](../README.md#browser-app)
from a release's tag. A release's package file has the release's version; a build from `main` still has the last
release's. Until a release says otherwise, nothing promises that the functions and results stay the same between
versions, and a new version can give a different layout for the same seed and seconds. So before you move, read the
[release's notes](https://github.com/skulitom/Nestbolt/releases) (from v0.3.0 on they have a "Check before you
upgrade" part) and nest a few of your own jobs again. GitHub also lists the releases as a feed:
`https://github.com/skulitom/Nestbolt/releases.atom`.

## Before you rely on it

- **The first checked layout.** In three runs of the bundled example on this PC, the first progress line on standard error came
  about 1.2 seconds after the process started with a wall-clock budget (`--seconds 10`), and about 0.7 seconds
  with a repeatable one (`--seconds 10 --repeatable`). On another computer and another job it will differ. Up to v0.5.0
  that line usually comes after a tenth of the search time; from v0.6.0, the first layout is reported when it is
  found, usually as `"stage": "first"` (with `--keep` and every part to be placed, only if it holds them all), and the
  finished layouts of repeatable runs are the same as before. In a
  repeatable run the `elapsed_seconds` in those lines is the work clock, not real time. With `--lead-in`, a line
  with `"stage": "leads"` after the others says that the search is over and that the leads of its layout are still being
  checked, which the time limit does not cover: about a second for a plate with a hundred holes, and more with many copies.
- **Repeatable results.** Three runs of `--repeatable --seed 1` wrote the same `layout.json` (SHA-256 `9024b98e…`); `--seed 2` wrote a
  different one. It holds only when `report.json` says `"repeatable": true`: the work has to finish before the real-time limit
  (`--time-limit`, by default `--seconds`). On a busy or slower computer it may not: when six copies of the command above were started
  together and held to one core, 5 of them (in other runs all six) reported `"repeatable": false`, and most of those wrote a
  different layout. With `--time-limit 60` all six finished the same work, said `true` and wrote the same layout as the runs above.
  A wall-clock run is never repeatable, and another build can place parts differently. See the
  [search contract](SEARCH_CONTRACT.md).
- **The independent check.** `nestbolt validate`, the MCP tool `validate_layout` and the `nestbolt-validator` crate all run the same
  checker against the polygons of your parts, sheets and spacing ([VALIDATION.md](VALIDATION.md)). That crate depends on
  anyhow, clipper2-rust, serde, serde_json and schemars, and on nothing from jagua-rs or Sparrow. `nestbolt validate --library` and
  `validate_layout` build the job from your library with `nestbolt-core` first, so they do not re-check the import. A layout that fails gets a list of violations and no score.
- **Comparing versions on a shop order.** Run both builds on the same machine with
  the same drawings, quantities, stock, spacing, rotations, mirror rules, seed
  and search budget. Write to separate empty folders. If your app tries several
  engines, record the Nestbolt result for each material and thickness before
  choosing a layout. A successful export can hide a rejected candidate. Record
  how many copies passed validation, how many sheets Nestbolt used, elapsed
  time and which layout won. Check the exported contours against the original
  drawings, including clearances on the curves your CAM software will read.
  Rounded polygons and exported cuts can differ near a spacing limit.
  Try the [three-DXF example](../examples/edge-fit-order) first. It checks a
  near-full-width panel, four inserts inside frames and eight drill circles.
  The [rover order](../examples/rover-order) uses seven public DXFs to
  compare two LaserNest exports with the same sheet count. Check how the
  arcs were exported and how much of the second blank stays clear.
- **Licence.** Nestbolt is MIT. `jagua-rs` 2.0.0 is used unmodified under MPL-2.0; Sparrow 0.3.0 (MIT) is linked unmodified
  in the default build, fetched from Git at a pinned commit, and the separator is adapted from it; `clipper2-rust` 1.2.0 is BSL-1.0. The versions and licences are in
  [THIRD_PARTY_NOTICES](../THIRD_PARTY_NOTICES). This page is not legal advice.
- **Preview feature.** LightBurn projects (`.lbrn2`, `.lbrn`) are still a preview.

## Not measured

None of these were measured for this page: memory use, jobs much larger than the bundled example (32 parts on one
sheet), speed on other computers or operating systems, an add-on's embedded browser, how WebAssembly compares with the
native tools beyond the one job above (for an October 2026 build, material use in equal 60-second budgets was
[compared on 65 jobs](../benchmarks/results/h4-depth-complete-20261016.md)), and any comparison with another nesting
library. [BENCHMARKS.md](../BENCHMARKS.md) has the frozen benchmark runs, which belong to an older build (`75cbb32`).
