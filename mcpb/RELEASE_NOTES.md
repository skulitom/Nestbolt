**Download, unpack, double-click: the app opens in your browser, also without internet.** On Linux and macOS, type
`./nestbolt app` in a terminal in the unpacked folder. The same app is on the web, with nothing to download:
<https://skulitom.github.io/Nestbolt/>. Your drawings stay on your computer either way. The downloads below also have
the command line and the server for AI agents.

This release makes a first nest much shorter to ask for: one command on the command line, four short calls for an
agent, and a layout on screen sooner in the browser. It also fits as many copies of one design on a sheet as the
search can find, and its Linux programs start on ordinary Linux systems again. The v1.1 plan is still in progress;
this release does not claim that all of its acceptance checks are complete.

### What's new

- **One command from drawing to cut files:** `nestbolt nest parts.svg --sheet 600x400` imports the drawing, nests it
  and writes one SVG and one DXF per sheet into a new folder. `--sheet 24x12in` takes inches, `--quantity frame=4`
  names a part as the drawing does, and `--margin`, `--spacing`, `--rotations` and `--fill` cover the usual rest.
  `nestbolt quote` and `offcut` then need only that folder's name, and `export` that and a new `--out-dir`. Library
  and request files work as before. See the [quick
  start](https://github.com/skulitom/Nestbolt/blob/main/README.md#quick-start).
- **Shorter work for agents:** the MCP server's tool list is about 14 KB instead of 64 KB. Checking, quoting,
  exporting and saving offcuts no longer need the library and request again: the `layout_path` from `nest` is enough,
  plus a new `out_dir` where files are written. Margins take one number and rotations take a list. `nest` replies with
  a one-sentence summary and each sheet's part counts, saves a `preview.png`, and returns the picture when asked
  (`"show_layout": true`). A refusal for an unknown part, a missing drawing or a part too large for the sheet names
  the ids, files or sizes. See [an ordinary
  job](https://github.com/skulitom/Nestbolt/blob/main/docs/AGENT_INTERFACE.md#an-ordinary-job).
- **As many as fit:** a `fill_area` job with one design on one rectangular sheet (`count: 1`) now searches for the
  highest count. On six ornament designs it placed 1 to 3 more copies than before in all 18 repeatable runs at a
  60-second budget
  ([measurements](https://github.com/skulitom/Nestbolt/blob/main/benchmarks/results/fill-count-20261219.md)). The
  browser has an **As many as fit** button and says how many copies fit; on the command line it is `--fill` (#96,
  #100, #107).
- **A first layout sooner:** when parts have holes, each part's shape is prepared once, on all cores. In our runs on
  one PC, the 45 letters of the browser app's example got a first layout in about 1.3 s instead of 8 s on the command
  line, and in about 1.3 s instead of 26 s in Chromium, where a quick valid layout is now shown before the holes are
  filled. Other jobs and busier computers will differ.
- **Browser app:** lengths in millimetres or inches (#98); imported parts and their sizes come first, and a part
  larger than every sheet is marked before nesting; **Stop and use this layout** keeps the best layout so far; a note
  says when a search did not run as asked (#89). It can be opened from LightBurn or MillMage as a web tool, with the
  bed size filled in ([setup](https://skulitom.github.io/Nestbolt/lightburn-web-tool/); not yet tried inside
  LightBurn) (#95).
- **For pages and add-ons that ship Nestbolt:** the release attaches the WebAssembly package as
  `nestbolt-wasm-0.5.0.tgz`, installable by its address without a registry (#99). Its `nest` reply now has
  `algorithm`, and `unsupported` when a search did not run as asked. See
  [in a web page or an add-on](https://github.com/skulitom/Nestbolt/blob/main/docs/EMBEDDING.md#in-a-web-page-or-an-add-on-that-ships-it).
- **Install scripts** for Windows, Linux and macOS fetch the right archive, check it against `SHA256SUMS` and put both
  programs in `~/.local/bin`; the commands are in the quick start. The macOS path has not been tried on a Mac.

### Fixes

- **Linux programs start on current systems:** they need glibc 2.28 or newer (Ubuntu 20.04, Debian 10, RHEL 8 and
  later). Those of v0.2.0 to v0.4.0 needed 2.43 and stopped with `GLIBC_2.43 not found` on Ubuntu 24.04, Debian 12
  and others (#106).
- **Browser number boxes** keep decimals typed key by key; `22.5` in a lead angle could become `522` (#102).
- A search that finds no complete layout in time says how many parts it placed, and a stopped or failed search in the
  browser keeps the layout on screen.

### Coming from an earlier release

v0.4.0 added common-line cutting for drawings whose lines already include the kerf, and shell completions; see the
[v0.4.0 notes](https://github.com/skulitom/Nestbolt/releases/tag/v0.4.0). v0.3.0 added nesting around kept placements,
the placement anchor, SVG and DXF artwork kept through to the exported sheet, corrected part and edge spacing and
rational DXF splines; see the [v0.3.0 notes](https://github.com/skulitom/Nestbolt/releases/tag/v0.3.0).

### Check before you upgrade

- **Results of `fill_area` change** for one design on one rectangular sheet (`count: 1`), except with the common-line
  search bonus or on a sheet with defects whose edge clearance is larger than the part clearance: the same seed and
  budget can give a different layout than v0.4.0, usually with more copies. Its report names the algorithm
  `nestbolt-fill-count-v1`, with progress stages `fill-warm` and `fill-count`. Unless it reaches the quantity or the
  sheet's area first, the search uses its whole budget, so a slower computer may need a larger `--time-limit`
  (`time_limit_s`) to stay repeatable. A run with kept parts can change too, when its filling search has one design
  left on one kept sheet. The repeatable work clock is now `nestbolt-work-v6`; every other repeatable job gives the
  same layout as v0.4.0. Runs on the clock with holed parts start searching sooner, so their layouts can differ
  ([details](https://github.com/skulitom/Nestbolt/blob/main/docs/SEARCH_CONTRACT.md#calibration)).
- **Programs that call `nestbolt nest`:** piped output is JSON as before, with one more line at the end of stderr
  (`"stage": "done"`). In a terminal it prints words instead. The run folder also gets `library.json`, and a folder
  that already holds a run, another `library.json` or a file whose name starts with `sheet-` is refused before the
  search. A job whose parts have more area than its sheets now fails with "the parts cannot fit".
- **MCP clients:** a refusal is now a tool result with `isError` instead of a protocol error. Existing calls and reply
  fields still work; the run folder also gets `run.json` and `preview.png`.
- **Rust:** `sheets::Options` has a new public field, `first_look`, so code that builds it as a struct literal needs
  it (or `..Default::default()`). Three `separate` methods that nothing called are gone: `Tracker::weighted_loss`,
  `Tracker::total_weighted_loss` and `Separator::place`. The `search` feature now uses `rayon`, and errors from
  `PreparedRequest::optimize` carry more text and can no longer be downcast to `construct::Unfit`.
- The JSON schemas are unchanged.

### Current limits

Tool paths: when any outer outline, or a hole parts may enter, has curves, parts keep the curve allowance apart,
which usually stops their straight edges from being shared. On a sheet with defects (a sheet with kept or locked
parts counts as one) the search compacts the layout only when the edge clearance is at most the part clearance, so
keep the edge spacing at zero there, though a curved hole can still prevent it; otherwise the layout still shares
edges but is not compacted, and the report's `unsupported` says why. Tool paths cannot be combined with lead-in allowances.

Nesting around kept placements: holes of kept parts stay empty, `keep` with `placement_anchor` is refused, and the
common-line search bonus applies only on further sheets. On a nearly full sheet, nesting again around a few kept
parts can need a further sheet where the earlier layout needed none; the browser then keeps the earlier layout, and
the command-line tool and the MCP server return the new one.

LightBurn project nesting is a preview. Older LightBurn text without embedded outlines needs a save in LightBurn or
conversion to paths, and groups mixing active artwork with Tool or output-disabled shapes need regrouping; see
[LightBurn preparation](https://github.com/skulitom/Nestbolt/blob/main/docs/LBRN2.md#required-preparation-for-older-or-mixed-projects).

Common-line mode can save cutting distance while using more material. With the default policy, which keeps holes
free, both mechanical development jobs went over the planned +1% material limit, the worst by 6.51%. With **Nest
parts inside holes** and **Search for more shared cuts** both on, the 13 development jobs saved a median 13.031% of
cutting distance at 0.2 mm kerf and 13.101% at 1.5 mm, with at most about 0.0125% more material. These figures were
measured before the move to jagua-rs 2.0.0 and have not been rerun since. Compare both on your own job; see
[common-line setup](https://github.com/skulitom/Nestbolt/blob/main/docs/COMMON_LINES.md). Without tool paths, COMMON
paths need CAM preparation to avoid duplicate cuts.

LEADIN paths are review guides; the cutting program generates the actual leads; see
[lead setup](https://github.com/skulitom/Nestbolt/blob/main/docs/LEAD_INS.md).

Import acceptance (H2) remains open in the
[v1.1 verification record](https://github.com/skulitom/Nestbolt/blob/main/docs/STATUS.md): not every held-out shop
file imports exactly yet, so check each import report before cutting.

The README's published comparison figures belong to frozen v1 build `75cbb32`; this release makes no new claim
against competing tools. The [browser app](https://skulitom.github.io/Nestbolt/) is deployed from `main`, so it can be
newer than this release.

### Downloads

Nestbolt nests parts on fixed sheets for laser, CNC, plasma, waterjet and fabric cutting. It has a browser app, a command-line tool and an MCP server over stdio, and needs no account and no internet at runtime. The app inside `nestbolt` is served to your own computer alone ([what it answers](https://github.com/skulitom/Nestbolt/blob/main/docs/PRIVACY.md#what-is-sent-over-the-network-or-shared)); nothing else listens on the network.

The Windows x64 ZIP, Linux x64 tar.gz (glibc 2.28 or newer) and macOS arm64 tar.gz contain `nestbolt` with the app inside, `nestbolt-mcp`, `START-HERE.txt` with the first steps, an example drawing, the README, `llms.txt`, the MIT licence and dependency notices. `nestbolt-windows-x64.mcpb` contains the Windows x64 MCP server for Claude Desktop: Settings > Extensions > Install from file, then choose an existing workspace folder.

`nestbolt-<tag>-source.tar.gz` (under 1 MB) holds what a build from source and `cargo test` need: the Cargo workspace and lockfile, `crates/`, `examples/` and the datasets the core tests include. GitHub's own tag archives also leave out the benchmark evidence.

`nestbolt-wasm-<version>.tgz` is the WebAssembly package with its typed JavaScript API ([npm/README.md](https://github.com/skulitom/Nestbolt/blob/main/npm/README.md)). Install it by its address with `npm install https://github.com/skulitom/Nestbolt/releases/download/<tag>/nestbolt-wasm-<version>.tgz`; it is not on npm, and its name there is not decided.

Check downloads against `SHA256SUMS`. The bundle also has `nestbolt-windows-x64.mcpb.sha256`; on PowerShell compare `(Get-FileHash nestbolt-windows-x64.mcpb -Algorithm SHA256).Hash` with it. With sha256sum, run `sha256sum --check SHA256SUMS` after downloading every listed asset.

Verify build provenance (substitute another asset name to check it):

```sh
gh attestation verify nestbolt-windows-x64.mcpb --repo skulitom/Nestbolt --signer-workflow skulitom/Nestbolt/.github/workflows/release.yml
```

MCP Registry publication is a separate manual step after testing; see [Publishing](https://github.com/skulitom/Nestbolt/blob/main/mcpb/PUBLISHING.md).
