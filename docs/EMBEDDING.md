# Embedding Nestbolt

Three ways to call Nestbolt from your own program: run the command line, link the Rust crates, or load the WebAssembly
build. Nothing here is a package on crates.io or npm; each way starts from the v0.2.0 release or its source.

Everything below was run on v0.2.0 (the tag `1c2a354c`, 28 November 2026) on Windows 11 with an AMD Ryzen 9 7950X3D, on
1 December 2026. [What was not measured](#not-measured) is at the end.

## Run the command line

The CLI reads and writes files and prints JSON, so any language can drive it. From the release archive (`nestbolt` is on
PATH, and `parts.svg` and `nest-request.json` are the repository's [examples](../examples)):

```sh
nestbolt import parts.svg --output lib.json
nestbolt nest --library lib.json --request nest-request.json --out-dir out --seconds 10 --repeatable --seed 1
```

The second command writes `job.json`, `layout.json`, `report.json` and one SVG and DXF for each sheet into `out`, and
fails if the result does not pass the independent check. `report.json` says `"valid": true`, with
32 parts placed on 1 sheet in this run. Errors are printed to
stderr with a non-zero exit code. The request format is in [schemas/](../schemas/README.md).

## Link the Rust crates

Nothing is on crates.io. [CONTRIBUTING.md](../CONTRIBUTING.md#use-the-rust-crates-from-a-small-checkout) has a small
checkout of the release tag (1.4 MiB of Git packs) to put beside your application. This `Cargo.toml` and program are the ones that
were built and run against it:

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
use std::time::Instant;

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
    let start = Instant::now();
    let mut first = None;
    let (result, _cutting) = prepared.optimize(
        Options { seconds: 5.0, seed: 1, timing: Timing::Work, ..Default::default() },
        |p, _layout| {
            first.get_or_insert(p.elapsed_seconds);
        },
    )?;
    // Check the layout again from the original polygons, with the separate validator crate.
    let (job, _) = request.job(&library)?;
    let report = nestbolt_validator::job::validate(&job, &result.layout)?;
    println!("valid: {}, placed: {} of 12, repeatable: {}", report.valid, result.layout.placements.len(), result.repeatable);
    for file in library.export_files(&request, &result.layout, None, None)? {
        println!("{}: {} bytes", file.name, file.text.len());
        std::fs::write(&file.name, file.text)?;
    }
    println!("first checked layout after {first:?} s, finished after {:?}", start.elapsed());
    Ok(())
}
```

It printed:

```text
valid: true, placed: 12 of 12, repeatable: true
sheet-0.svg: 2110 bytes
sheet-0.dxf: 13445 bytes
first checked layout after Some(0.279774515) s, finished after 934.4148ms
```

The same run twice wrote byte-identical files. With `default-features = false`, `nestbolt-core` alone gives drawing import and
export, remnant extraction and job quoting, without building the nesting engines; a program that inspects a DXF with it was built
and run here, and `cargo tree` lists neither jagua-rs nor Sparrow for it.

## WebAssembly from Node

`nestbolt-wasm` is described in its `Cargo.toml` as "WebAssembly entry points for the Nestbolt browser app". The calls
below are the app's: they take and return JSON strings, some with positional arguments, and nothing promises that they stay the same
between releases. With the Rust target `wasm32-unknown-unknown` and `wasm-bindgen-cli` 0.2.129 installed, from the checkout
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

It printed `valid: true, placed 12 of 12 parts, see offcut-nested.svg`. Run twice, it wrote the same file both times. The hosted app's copy of the engine was 3,941,428 bytes (1,312,800 compressed) when
checked on 1 December 2026; its file name changes with every deploy, so there is no stable link to it.

## Before you rely on it

- **The first checked layout.** In three runs of the bundled example on this PC, the first layout Nestbolt had checked came
  after 1.2 to 1.2 seconds with a wall-clock budget (`--seconds 10`) and 0.7 to 0.7
  seconds with a repeatable one (`--seconds 10 --repeatable`). On another computer and another job it will differ; the
  time budget is the limit you set.
- **Repeatable results.** Three runs of `--repeatable --seed 1` wrote the same `layout.json` (SHA-256 `9024b98e…`); `--seed 2` wrote a
  different one. This holds for the same build, inputs, budget and seed: a wall-clock run is not repeatable, and another
  build can place parts differently. See the [search contract](SEARCH_CONTRACT.md).
- **The independent check.** `nestbolt validate`, the MCP tool `validate_layout` and the `nestbolt-validator` crate check a
  layout against the original polygons, sheets and spacing, and share no code with the nesting engine
  ([VALIDATION.md](VALIDATION.md)). A layout that fails gets a list of violations and no score.
- **Licence.** Nestbolt is MIT. `jagua-rs` 2.0.0 is used unmodified under MPL-2.0, and the separator is adapted from Sparrow (MIT);
  the versions and licences are in [THIRD_PARTY_NOTICES](../THIRD_PARTY_NOTICES). This page is not legal advice.
- **Preview feature.** LightBurn projects (`.lbrn2`, `.lbrn`) are still a preview.

## Not measured

None of these were measured for this page: memory use, jobs larger than the bundled example (32 parts on one sheet),
speed on other computers or operating systems, WebAssembly inside a browser or a worker, and any comparison with another
nesting library. [BENCHMARKS.md](../BENCHMARKS.md) has the frozen benchmark runs, which belong to an older build
(`75cbb32`).
