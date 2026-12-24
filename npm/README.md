# nestbolt-wasm

This ESM-only package wraps the unchanged WebAssembly engine used by the Nestbolt browser app.
It accepts JavaScript objects, checks arguments before calling the engine, and includes TypeScript declarations.
The package is unpublished. Its manifest sets `"private": true` until the owner chooses a name and publishes it.
Once published under this name, install it with `npm install nestbolt-wasm`.

Each GitHub release from v0.5.0 on carries the packed package as `nestbolt-wasm-<version>.tgz`, with its line in
`SHA256SUMS`, and npm installs it by the release's address with no registry, for example for a release vX.Y.Z:

```sh
npm install https://github.com/skulitom/Nestbolt/releases/download/vX.Y.Z/nestbolt-wasm-X.Y.Z.tgz
```

It is not on npm, and its name there is not decided. v0.4.0 and earlier releases have no package file.

`nestbolt-wasm` is a working name taken from the Rust crate it wraps. On 1 December 2026 the npm registry had
no package named `nestbolt`, `nestbolt-wasm`, `@nestbolt/wasm`, `@skulitom/nestbolt`, `nestbolt-core` or
`nestbolt-validator`; a free name is not a claim on a scope. Until a release says otherwise, nothing promises that
these functions and result shapes stay the same between Nestbolt versions.

## Node

<!-- example:node -->
```js
import { init, importFiles, nest } from 'nestbolt-wasm';
await init();
const text = '<svg width="100mm" height="100mm" viewBox="0 0 100 100"><rect width="60" height="30"/></svg>';
const library = importFiles([{ name: 'tag.svg', text }]);
const request = {
  parts: [{ id: library.parts[0].id, quantity: 2 }],
  sheets: [{ width_mm: 200, height_mm: 150, count: 1 }],
};
const { layout, validation } = nest(library, request, { seconds: 10, seed: 1, repeatable: true });
console.log(`valid=${validation.valid}, placed=${layout.placements.length}`);
```
<!-- /example:node -->

This prints `valid=true, placed=2`. Node reads the adjacent Wasm file on `await init()`.
An explicit source can be a URL, URL string, Request, Response, Promise of a Response, ArrayBuffer,
byte view or WebAssembly.Module. Node also reads file URLs and local paths (a relative path from the
current directory, not from the package). To locate the packaged
asset use `import.meta.resolve('nestbolt-wasm/nestbolt_wasm_bg.wasm')`.
Concurrent and later calls share one initialization promise. A failed initialization can be retried.

## Browser Worker

Save this module as `nest-worker.js`. The module Worker needs a resolvable URL for the package import.
When serving native ESM directly, replace the package name with the URL of its `index.js`
and serve the matching `engine/` directory beside it. The default initializer fetches the adjacent
Wasm file. Serve that file with the `application/wasm` media type.

<!-- example:worker -->
```js
import { init, importFiles, nest } from 'nestbolt-wasm';
self.onmessage = async ({ data }) => {
  await init();
  const library = importFiles(data.files);
  const result = nest(library, data.request, {
    seconds: 10,
    seed: 1, repeatable: true,
  });
  self.postMessage(result);
};
```
<!-- /example:worker -->

In a page with an `<output>` element, request one copy of each imported part.

<!-- example:page -->
```js
const worker = new Worker('./nest-worker.js', { type: 'module' });
worker.onmessage = ({ data }) => {
  const placed = data.layout.placements.length;
  const requested = data.validation.metrics?.requested_parts;
  document.querySelector('output').textContent = `valid=${data.validation.valid}, placed=${placed}/${requested}`;
  worker.terminate();
};
worker.postMessage({
  files: [{ name: 'parts.svg', text: '<svg width="200mm" height="150mm" viewBox="0 0 200 150"><rect width="60" height="30"/><circle cx="150" cy="100" r="25"/></svg>' }],
  request: { sheets: [{ width_mm: 200, height_mm: 150, count: 1 }] },
});
```
<!-- /example:page -->

## API

Engine documents keep their JSON field names and can also be supplied as JSON text. The wrapper
serializes objects as given, including extra request fields. The loaded engine decides which fields it accepts.
Import options, offcut options and pricing accept named objects or JSON text encoding an object.
Use JavaScript objects for search and export options. Decoded and exported drawings are strings.

| Function | Arguments | Return |
| --- | --- | --- |
| `init` | `source?` | `Promise<void>` |
| `importFiles` | `files, options?` | `Library` |
| `nameFiles` | `paths, taken?` | `FileName[]`: a name and an id stem for each drawing, where several share one |
| `inspectFiles` | `files, options?` | `FileReport[]` |
| `importSheet` | `name, text, options?` | `SheetImport` |
| `decodeDrawing` | `name, bytes` | drawing text |
| `decodeList` | `name, bytes, sheet?` | `ListText`: a parts list's text from CSV or a workbook |
| `addList` | `library, name, text, options?` | `{ library, report }` |
| `inspectJob` | `job, units` | `JobInspection` |
| `estimateSheets` | `library, request` | `SheetEstimate` |
| `nest` | `library, request, { seconds, seed?, repeatable?, liveIntervalSeconds?, onProgress? }` | `NestResult` |
| `nestJob` | `job, { seconds, seed?, repeatable?, onProgress? }` | `NestJobResult` |
| `validate` | `library, request, layout` | `ValidationReport` |
| `exportSheet` | `library, request, layout, sheetId, { format?, sheetOutline? }?` | drawing text |
| `partNames` | `library, request` | `PartName[]`: the number and the name of each part |
| `partLabels` | `library, request` | `PartLabels` or null: the strokes that `request.labels` asks for |
| `jobSheet` | `library, request, layout, { unit?, files? }?` | an HTML page to print |
| `partsCsv` | `library, request, layout, { decimalComma? }?` | a table of the parts on each sheet, as CSV text |
| `extractOffcuts` | `library, request, layout, sheetId?, options?` | `OffcutReport` |
| `exportOffcut` | `remnant, { format? }?` | drawing text |
| `quoteLayout` | `library, request, layout, pricing?` | `{ quote, csv, markdown }` |
| `memoryBytes` | none | reserved bytes as a number |

Each input file has a string `name` and `text`, and may have a `scale`, a factor on its size, and `layers`, the layers
to cut. Import options include `tolerance` and `svg_user_unit` in millimetres, `scale` and `layers` for all files, and
`solid_parts`: ids of parts whose inner lines are no holes. The decoder accepts a Uint8Array (including a Node Buffer)
or an ArrayBuffer; it refuses a file that is no drawing with what it is.
`addList` reads a parts list: a row that names a part of the library sets its quantity, and a row with
a size becomes a rectangle or a disc. A request without `parts` nests what the list asks for. Look at
`report.problems` for rows that could not be used, and at `report.boards` when parts of several
materials need sheets of their own.
`inspectJob` takes a jagua-rs BPP job and units of `mm`, `inch` or `unitless`. `nestJob` takes a
validator polygon job with parts and stocks. Its detailed solver counters and the importer's
report details have no stable package contract.

Both searches require a finite positive budget in seconds. The engine refuses more than 300 with an `engine` error.
The default seed is 0, repeatable defaults to false, and the preview interval defaults to 0.
`onProgress({ elapsedSeconds, material, layout? })` reports search-clock seconds and material in
sheet equivalents. A positive `liveIntervalSeconds` lets `nest` include a checked preview when the
engine supplies one, at most once per interval; the first quick layouts do not start that interval, so the
better one after them is included too. A thrown callback disables further callbacks. The search finishes, then the caller
receives the callback error. A callback return value has no effect on the search.

Sheet export defaults to SVG. DXF and preserving LightBurn (`lbrn2`) export are also available.
The stock outline defaults to off for SVG and DXF and on for `lbrn2`, as in the engine, the CLI and the app;
`sheetOutline: true` or `false` overrides it. The outline is the stock bounding rectangle. An omitted or null `sheetId`
selects all sheets for offcut extraction. Remnant export accepts SVG (default) and DXF.
`jobSheet` and `partsCsv` say [which piece is which](https://github.com/skulitom/Nestbolt/blob/main/docs/IMPORTING.md#telling-the-pieces-apart)
after cutting. With `labels: { text: 'number' }` in the request, SVG and DXF exports also have the number on each piece,
on layer `LABEL`. `partLabels` gives the same strokes for a preview: draw `mirrored_path` for a copy whose placement is mirrored.
See the declarations for named options and result fields. [TypeScript API](./index.d.ts)

## Results and errors

After initialization every engine call is synchronous and blocks the calling thread. Run searches
in a Worker to keep a browser page responsive. Imports of the same module share one instance.
A new Worker gets its own instance. To cancel a running search, terminate its Worker and start a
new one for the next search.

`nest` returns the layout, validation, seed, requested seconds, actual `elapsed_seconds`,
`repeatable`, `parts_in_holes`, `common_line` and `lead_in`, the `algorithm` that produced the layout, and
`unsupported` when a search did not run as asked: the fixed-sheet search did not apply and the general search ran
instead, or the count search (`nestbolt-fill-count-v1`) kept its last checked count. Replay with the same input, seed and
budget applies only on the same build and platform when the result says `repeatable: true`.
The work must finish before the real-time deadline. Inspect `validation.valid` and the placement count.
`validate` returns `valid: false` and violations for an out-of-bounds layout.

When a request in mode `all` has no place for every part, `nest` throws an `engine` error. Its `result` is the best
layout found, and `result.missing` has the parts without a place, the reason and the largest sheet's size (newer than
v0.5.0). With `allow_missing: true` in the request, `nest` returns that result, and `exportSheet`, `extractOffcuts` and
`quoteLayout` accept its layout; `validation.valid` stays `false`. It still throws when not one part has a place.

`NestboltError` extends Error. Its `code` identifies the failure and its `field` identifies
the argument when applicable. The original exception is available as `cause` when there is one.

- `not_initialized` means an operation ran before `init()` resolved. Its field is null.
- `init` means reading, fetching or instantiating the engine failed. Its field is null.
- `invalid_argument` names the rejected field, for example `seed`, `source` or `files[1].text`.
- `engine` preserves the engine's original diagnostic text. Its field is null.
- `callback` identifies `onProgress` and carries the thrown value as its cause.
- `trap` carries a WebAssembly.RuntimeError as its cause. Its field is null. Start a new Worker after a trap.

The argument checks cover JSON document marshalling (TL1), unsigned 32-bit numeric seeds (B1, B6),
callable progress handlers (B2), drawing bytes (B3), named pricing and import options (B4), and
boolean flags (B8). The declarations include elapsed time (G1) and allow defaulted request fields
to be omitted (G2).

The engine has several observable limits. A `fill_area` search can finish without reporting any
progress (E1). A negative quantity can produce a byte-position diagnostic, and a stale part ID can
refer to the MCP tool `import_parts` (B5, B7). Use IDs from `library.parts`. The sheet estimate
uses rectangular area after margins. It ignores the stock outline and can return a lower bound
of one for zero available stock (A4/B8). Check fit and availability with an actual nest.

`memoryBytes()` reads reserved linear memory capacity. It gives no peak-memory or leak guarantee.
Node 24 is the only tested Node major. Bundlers, Deno and Bun have no package test coverage.

## Build and licence

From the repository root, run `python scripts/build_web.py --skip-bundle`. This copies the JS glue
and Wasm produced together with wasm-bindgen 0.2.129, `--target web`. Keep those two files paired.
To copy an existing build, run `python scripts/npm_package.py --from web/src/pkg`.
In `npm/`, run `npm test` and then `npm pack`. Raw engine exports, generated declarations and the
legacy positional importer are internal.

`LICENSE` contains Nestbolt's MIT licence. `THIRD_PARTY_NOTICES` includes jagua-rs under MPL-2.0
with its source location, Sparrow under MIT and clipper2-rust under BSL-1.0. `Sparrow_LICENSE`
contains the full Sparrow MIT text. [jagua-rs source](https://github.com/JeroenGar/jagua-rs)
