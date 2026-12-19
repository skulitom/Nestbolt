# Embedding Nestbolt

Three ways to call Nestbolt from your own program: run the command line, link the Rust crates, or load the WebAssembly
build. The [Rust example](#link-the-rust-crates) also works with the small v0.4.0 source archive.

The original measurements used v0.2.0 (the tag `1c2a354c`, 28 November 2026) on Windows 11 with an AMD Ryzen 9 7950X3D, on
1 December 2026. [What was not measured](#not-measured) is at the end.

## Run the command line

The CLI reads and writes files and prints JSON, so any language can drive it. From the release archive (`nestbolt` is on
PATH, and `parts.svg` and `nest-request.json` are the repository's [examples](../examples)):

```sh
nestbolt import parts.svg --output lib.json
nestbolt nest --library lib.json --request nest-request.json --out-dir out --seconds 10 --repeatable --seed 1
```

The second command writes `job.json`, `request.json`, `layout.json`, `report.json` and one SVG and DXF for each sheet into
`out`, and fails if the result does not pass the independent check. In `report.json`, `validation.valid` is `true`, with
32 parts placed on 1 sheet in this run. A run that fails exits with a code
other than 0; `nest` also prints JSON progress lines to stderr when it succeeds, so go by the exit code. Existing files are never overwritten: if one of its files is
already in `out`, the run stops with an error and may leave the files it had already written, so give it a new folder. The request format is in [schemas/](../schemas/README.md).

### On a server or in a container

Your own web service, or a job in your own container, can run the same command line. For Linux, v0.4.0's
[release assets](https://github.com/skulitom/Nestbolt/releases/tag/v0.4.0) include
`nestbolt-v0.4.0-x86_64-unknown-linux-gnu.tar.gz`, the Linux x64 tools (a glibc build), and
`nestbolt-v0.4.0-source.tar.gz`, the 584,394-byte
[source archive](../CONTRIBUTING.md#use-the-rust-crates-from-a-releases-source-archive), from which
`cargo build --release -p nestbolt-cli -p nestbolt-mcp` builds them. The release workflow builds both on GitHub's Ubuntu
runner and checks that the tools start; nothing on this page was measured on Linux or in a container. Give each job its own
new `--out-dir`, since a run stops rather than overwrite a file, and go by the exit code. Repeatable runs (`--repeatable`)
started together on a busy machine may report `"repeatable": false`; `--time-limit` gives the same work more time
([repeatable results](#before-you-rely-on-it)).

## Link the Rust crates

To let Cargo download v0.4.0's code without the benchmark history, replace the two
`nestbolt-*` lines below with the [pinned Git dependencies](../CONTRIBUTING.md#pin-the-rust-crates-in-cargo).
For local path dependencies as shown, extract the 584,394-byte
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
        Options { seconds: 5.0, seed: 1, timing: Timing::Work, ..Default::default() },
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

Run `cargo run --release` from the application directory. A debug build can
hit the five-second search deadline. On a slower machine, set
`time_limit: Some(60.0)` in `Options` to give the same work more time.
The v0.3.0 archive (12 December 2026) and the v0.4.0 archive (17 December 2026, Rust 1.98.1) produced the same output on Windows.

```text
valid: true, placed: 12 of 12, repeatable: true
sheet-0.svg: 2110 bytes
sheet-0.dxf: 13445 bytes
```

The same run twice wrote byte-identical files. With `default-features = false`, `nestbolt-core` alone gives drawing import and
export, remnant extraction and job quoting, without building the nesting engines; a program that inspects a DXF with it was built
and run here, and `cargo tree` lists neither jagua-rs nor Sparrow for it. The program above needs the default features: `project`, `optimize` and the
nesting search sit behind the `search` feature.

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

Each GitHub release after v0.4.0 attaches it, packed, as `nestbolt-wasm-<version>.tgz` (checked by `SHA256SUMS`), so
it installs by the release's address with no registry:
`npm install https://github.com/skulitom/Nestbolt/releases/download/vX.Y.Z/nestbolt-wasm-X.Y.Z.tgz`.
It is not on npm, and its name there is not decided.

## Before you rely on it

- **The first checked layout.** In three runs of the bundled example on this PC, the first progress line on standard error came
  about 1.2 seconds after the process started with a wall-clock budget (`--seconds 10`), and about 0.7 seconds
  with a repeatable one (`--seconds 10 --repeatable`). On another computer and another job it will differ. In a
  repeatable run the `elapsed_seconds` in those lines is the work clock, not real time.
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
- **Licence.** Nestbolt is MIT. `jagua-rs` 2.0.0 is used unmodified under MPL-2.0; Sparrow 0.3.0 (MIT) is linked unmodified
  in the default build, fetched from Git at a pinned commit, and the separator is adapted from it; `clipper2-rust` 1.2.0 is BSL-1.0. The versions and licences are in
  [THIRD_PARTY_NOTICES](../THIRD_PARTY_NOTICES). This page is not legal advice.
- **Preview feature.** LightBurn projects (`.lbrn2`, `.lbrn`) are still a preview.

## Not measured

None of these were measured for this page: memory use, jobs larger than the bundled example (32 parts on one sheet),
speed on other computers or operating systems, WebAssembly inside a browser or a worker, and any comparison with another
nesting library. [BENCHMARKS.md](../BENCHMARKS.md) has the frozen benchmark runs, which belong to an older build
(`75cbb32`).
