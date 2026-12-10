This release brings the work on `main` since v0.2.0 to the native tools and the MCP server: nesting around
placements that must stay where they are, a placement anchor, SVG and DXF artwork kept through to the exported sheet,
corrected part and edge spacing, and rational DXF splines. Several of these were reported or written by Pedro Rangel
(@PedroRangel7) and Alexandre Bury (@gyscos). The v1.1 plan is still in progress; this release does not claim that
all of its acceptance checks are complete.

### What's new

- **Add to a layout, or nest again around parts that must not move:** `nestbolt nest --keep layout.json` (MCP
  `keep_layout_path`, or a `"keep"` layout in the request) leaves those placements where they are and nests the
  remaining copies around them, on their sheets first and then on further sheets. Quantities include the kept copies,
  and a sheet `count` includes the kept sheets. Kept placements must be a valid layout for the request apart from
  being complete; otherwise the call fails and names the violations. See
  [the agent interface](https://github.com/skulitom/Nestbolt/blob/main/docs/AGENT_INTERFACE.md).
- **Placement anchor:** `nestbolt nest --anchor bottom-left` or `bottom-right` (`"placement_anchor"` in a request)
  moves each plain rectangular sheet's parts as one piece into that corner after the search, inside the margins and
  edge spacing. Reported material never increases, sheets with defects or outlines stay in place, and `report.json`
  lists each sheet's move (#59).
- **Artwork stays with its part:** SVG parts keep the colours of their cut contours and the score lines, engraves,
  text and embedded images that lie on them, and SVG exports write them back in place (#67, #72). DXF parts keep
  their contour colours and, with an explicit layer or colour selection, the unselected marks lying on them (#74).
  Parts with artwork are never mirrored. See
  [importing](https://github.com/skulitom/Nestbolt/blob/main/docs/IMPORTING.md).
- **DXF import:** rational SPLINEs (NURBS circles and arcs) are read instead of skipped (#54, #70).
- **Faster import of many holed parts:** each loop's parent is found through a tree of loop bounds, so import time
  no longer grows with the square of the number of loops (#75).
- **Validator:** each violation names its placements as data (`placements`, indexes into the layout), not only in
  its message (#61, #69).
- **In the browser:** a placed part can be selected, dragged, moved with the arrow keys, turned, mirrored and locked.
  The validator checks every move and downloads wait for a valid layout. **Nest** places the other parts around the
  locked ones, so locking all and changing the parts list adds parts to a nested sheet.
- **Source archive:** each release now attaches `nestbolt-<tag>-source.tar.gz`, and GitHub's tag archives leave the
  benchmark evidence out (#68).
- **For library users:** a typed npm API over the WebAssembly engine is in the repository under `npm/`; it is not
  published on npm yet, and the crates are not on crates.io.

### Fixes

- **Spacing:** parts keep the edge spacing, not the part spacing, from usable sheet edges, so a part that fits the
  usable sheet with the edge spacing is no longer refused when the part spacing is larger (#62, #71). When the edge
  spacing is the larger, parts keep only the part spacing from each other (#73). Defects and remnant outlines still
  keep the larger of the two.
- **Sheets with no room:** a sheet size whose margins and spacing leave no room takes no parts instead of failing
  the job.

Thank you to Pedro Rangel for reporting #54, #61 and #62, and to Alexandre Bury for reporting #67 and for #73, #74
and #75.

### Coming from an earlier release

v0.2.0 added offcut export, job quotes, sending sheets to LightBurn, jobs of up to 10,000 parts and the move to
jagua-rs 2.0.0; see the [v0.2.0 notes](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0). The
[v0.2.0-alpha.1 notes](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0-alpha.1) cover editable LightBurn
projects (a preview), layer and colour choice on import, lead-in allowances, optional common-line cutting and the
Quick initial layout.

### Check before you upgrade

- A job whose part spacing and edge spacing differ can give a different layout than v0.2.0 with the same seed and
  budget, because of the spacing fixes above. The repeatable work clock is unchanged (`nestbolt-work-v5`).
- The same SVG or DXF can import differently than in v0.2.0: open paths and fill-only shapes lying on a part become
  its artwork, rational splines are read, and a part with artwork is not mirrored even where mirroring is allowed.
  Check saved jobs.
- A library written by this release can carry `artwork`; v0.2.0 and earlier refuse such a library as an unknown
  field. Libraries written by earlier releases still load.
- SVG exports write each placement of a part with artwork as one group in the part's colours, not on the CUT layer.
  Parts without artwork, DXF exports, and common-line or lead-in exports are written as before.
- v0.2.0 and earlier refuse a request with `keep` or `placement_anchor` as an unknown field.
- Rust: `Request` has new public fields `placement_anchor` and `keep`; `job::Violation` has a new `placements` field
  and is now `#[non_exhaustive]`, with `Violation::new` and `Violation::at` constructors.
- Schemas: `request`, `library`, `sheet-import`, `nest-report` and `benchmark-validation` gained fields.

### Current limits

Nesting around kept placements: holes of kept parts stay empty, `keep` with `placement_anchor` is refused, and the
common-line search bonus applies only on further sheets. On a nearly full sheet, nesting again around a few kept
parts can need a further sheet where the earlier layout needed none; the browser then keeps the earlier layout, and
the command-line tool and the MCP server return the new one. A kept coordinate can differ from its input in the last
binary digit, because it is read from JSON.

LightBurn project nesting is a preview. Older LightBurn text without embedded outlines needs a save in LightBurn or
conversion to paths, and groups mixing active artwork with Tool or output-disabled shapes need regrouping; see
[LightBurn preparation](https://github.com/skulitom/Nestbolt/blob/main/docs/LBRN2.md#required-preparation-for-older-or-mixed-projects).

Common-line mode can save cutting distance while using more material. With the default policy, which keeps holes
free, both mechanical development jobs went over the planned +1% material limit, the worst by 6.51%. With **Nest
parts inside holes** and **Search for more shared cuts** both on, the 13 development jobs saved a median 13.031% of
cutting distance at 0.2 mm kerf and 13.101% at 1.5 mm, with at most about 0.0125% more material. These figures were
measured before the move to jagua-rs 2.0.0 and have not been rerun since. Compare both on your own job; see
[common-line setup](https://github.com/skulitom/Nestbolt/blob/main/docs/COMMON_LINES.md). COMMON paths need CAM
preparation to avoid duplicate cuts.

LEADIN paths are review guides; the cutting program generates the actual leads; see
[lead setup](https://github.com/skulitom/Nestbolt/blob/main/docs/LEAD_INS.md).

Import acceptance (H2) remains open in the
[v1.1 verification record](https://github.com/skulitom/Nestbolt/blob/main/docs/STATUS.md): not every held-out shop
file imports exactly yet, so check each import report before cutting.

The README's published comparison figures belong to frozen v1 build `75cbb32`; this release makes no new claim
against competing tools. The [browser app](https://skulitom.github.io/Nestbolt/) is built from `main`, so it can be
newer than this release.

### Downloads

Nestbolt nests parts on fixed sheets for laser, CNC, plasma, waterjet and fabric cutting. It has a command-line tool and an MCP server over stdio, and needs no network listener or account at runtime.

The Windows x64 ZIP, Linux x64 tar.gz and macOS arm64 tar.gz contain `nestbolt`, `nestbolt-mcp`, the README, `llms.txt`, the MIT licence and dependency notices. `nestbolt-windows-x64.mcpb` contains the Windows x64 MCP server for Claude Desktop: Settings > Extensions > Install from file, then choose an existing workspace folder.

`nestbolt-<tag>-source.tar.gz` (under 1 MB) holds what a build from source and `cargo test` need: the Cargo workspace and lockfile, `crates/`, `examples/` and the datasets the core tests include. GitHub's own tag archives also leave out the benchmark evidence from this release on.

Check downloads against `SHA256SUMS`. The bundle also has `nestbolt-windows-x64.mcpb.sha256`; on PowerShell compare `(Get-FileHash nestbolt-windows-x64.mcpb -Algorithm SHA256).Hash` with it. With sha256sum, run `sha256sum --check SHA256SUMS` after downloading every listed asset.

Verify build provenance (substitute another asset name to check it):

```sh
gh attestation verify nestbolt-windows-x64.mcpb --repo skulitom/Nestbolt --signer-workflow skulitom/Nestbolt/.github/workflows/release.yml
```

MCP Registry publication is a separate manual step after testing; see [Publishing](https://github.com/skulitom/Nestbolt/blob/main/mcpb/PUBLISHING.md).
