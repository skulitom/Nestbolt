This release brings the work on `main` since v0.3.0 to the native tools and the MCP server: common-line cutting for
drawings whose lines already include the kerf, shell completion scripts, and two fixes. Most of it was asked for or
written by Alexandre Bury (@gyscos) and Pedro Rangel (@PedroRangel7). The v1.1 plan is still in progress; this release
does not claim that all of its acceptance checks are complete.

### What's new

- **Drawn lines as tool paths:** for machines that cut each line where it is drawn, such as many hobby lasers with no
  CAM step, `nestbolt nest --common-line --tool-paths` (`"common_line": {"tool_paths": true}` in a request or an MCP
  `nest` call, **Drawn lines are tool paths** in the browser) treats the drawing's lines as the tool paths, with the
  kerf built in. Parts may touch, a shared straight edge is exported once on COMMON, and CUT keeps only the rest of
  each outline, so the export can be cut as it is. Quotes count a pierce per exported path. The browser's project ZIP
  saves the choice. See
  [lines that already include the kerf](https://github.com/skulitom/Nestbolt/blob/main/docs/COMMON_LINES.md#lines-that-already-include-the-kerf)
  (#76, #77).
- **Shell completions:** `nestbolt completions <shell>` prints a completion script for bash, zsh, fish, elvish or
  PowerShell, generated from the command line's own definitions, for example
  `nestbolt completions fish > ~/.config/fish/completions/nestbolt.fish`. Packagers can run it at build time (#80).
- **Common-line cutting in kerf mode:** when every outer outline is straight, a curved hole no longer adds the curve
  allowance between parts unless parts may go inside it, so holed parts can meet at exactly one kerf and share their
  straight outer edges (#77). On a sheet with defects the allowance stays where the search needs it to compact the
  layout.
- **For library users:** CONTRIBUTING.md shows how to pin `nestbolt-core` and `nestbolt-validator` in Cargo to a
  small Git snapshot of a release's source, without downloading the benchmark history (#13, #87). The crates are still not on
  crates.io, and the npm package is not published.

### Fixes

- **Nesting around kept parts in common-line kerf mode:** with the clearances above, a kept sheet whose parts have
  curved holes was refused down to its starting layout on `main` (never in a release) when the edge clearance was
  larger than the kerf (`--keep`, the MCP `nest` tool's `keep`, the browser's Lock). Kept-sheet searches now take the
  clearance a sheet with defects gets, and the kept layout and the result are still checked at the request's own
  clearance (#83).
- **DXF import reports:** an entity in paper space is reported as `paper_space` even when it is also hidden or is
  text, a dimension or another entity that is not a cut outline, so a title block's notes can be told from text on a
  cut layer. Only the reason, its warning and the per-reason counts change; no part or nest does (#82, #85).

Thank you to Alexandre Bury for #76, #77 and #80, and to Pedro Rangel for reporting #82 with its cause.

### Coming from an earlier release

v0.3.0 added nesting around kept placements, the placement anchor, SVG and DXF artwork kept through to the exported
sheet, corrected part and edge spacing and rational DXF splines; see the
[v0.3.0 notes](https://github.com/skulitom/Nestbolt/releases/tag/v0.3.0). v0.2.0 added offcut export, job quotes,
sending sheets to LightBurn, jobs of up to 10,000 parts and the move to jagua-rs 2.0.0; see the
[v0.2.0 notes](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0).

### Check before you upgrade

- A common-line job in kerf mode whose outer outlines are all straight and whose parts have curved holes, with parts
  kept out of the holes, can give a different layout than v0.3.0 with the same seed and budget, because those parts
  may now meet at one kerf. Other
  jobs nest as in v0.3.0. The repeatable work clock is unchanged (`nestbolt-work-v5`).
- A DXF import report can name `paper_space` where v0.3.0 named `hidden` or `not_cut_geometry`, and its per-reason
  counts move with it. The imported parts are the same.
- v0.3.0 and earlier refuse a request with `common_line.tool_paths` as an unknown field, and need `kerf_mm`.
- Rust: `common_line::Options` has a new public field, `tool_paths`, so code that builds it as a struct literal needs
  it (or `..Default::default()`); `common_line::Report` has a new public field, `cuts`, and `export::CutPaths` is new.
- Schemas: `request` gained `common_line.tool_paths` and no longer lists `kerf_mm` as required (a request without it
  is still refused unless tool paths are on); `nest-report`'s descriptions of its common-line figures changed.

### Current limits

Tool paths: when any outer outline, or a hole parts may enter, has curves, parts keep the curve allowance apart,
which usually stops their straight edges from being shared. On a sheet with defects (a sheet with kept or locked
parts counts as one) the search compacts the layout only when the edge clearance is at most the part clearance, so
keep the edge spacing at zero there, though a curved hole can still prevent it; otherwise the layout still shares
edges but is not compacted, and the report's `unsupported` says why. Tool paths cannot be combined with lead-in allowances. The
browser does not show a search's `unsupported` reason yet; `report.json` and the MCP reply do.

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

Nestbolt nests parts on fixed sheets for laser, CNC, plasma, waterjet and fabric cutting. It has a command-line tool and an MCP server over stdio, and needs no network listener or account at runtime.

The Windows x64 ZIP, Linux x64 tar.gz and macOS arm64 tar.gz contain `nestbolt`, `nestbolt-mcp`, the README, `llms.txt`, the MIT licence and dependency notices. `nestbolt-windows-x64.mcpb` contains the Windows x64 MCP server for Claude Desktop: Settings > Extensions > Install from file, then choose an existing workspace folder.

`nestbolt-<tag>-source.tar.gz` (under 1 MB) holds what a build from source and `cargo test` need: the Cargo workspace and lockfile, `crates/`, `examples/` and the datasets the core tests include. GitHub's own tag archives also leave out the benchmark evidence from this release on.

`nestbolt-wasm-<version>.tgz` (from the release after v0.4.0) is the WebAssembly package with its typed JavaScript API ([npm/README.md](https://github.com/skulitom/Nestbolt/blob/main/npm/README.md)). Install it by its address with `npm install https://github.com/skulitom/Nestbolt/releases/download/<tag>/nestbolt-wasm-<version>.tgz`; it is not on npm, and its name there is not decided.

Check downloads against `SHA256SUMS`. The bundle also has `nestbolt-windows-x64.mcpb.sha256`; on PowerShell compare `(Get-FileHash nestbolt-windows-x64.mcpb -Algorithm SHA256).Hash` with it. With sha256sum, run `sha256sum --check SHA256SUMS` after downloading every listed asset.

Verify build provenance (substitute another asset name to check it):

```sh
gh attestation verify nestbolt-windows-x64.mcpb --repo skulitom/Nestbolt --signer-workflow skulitom/Nestbolt/.github/workflows/release.yml
```

MCP Registry publication is a separate manual step after testing; see [Publishing](https://github.com/skulitom/Nestbolt/blob/main/mcpb/PUBLISHING.md).
