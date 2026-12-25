# Agent interface

`nestbolt-mcp` is a native stdio MCP server (rmcp 3.5.1) with seven tools over the
same core as the CLI. It needs no network, account or credentials.

| Tool | What it does |
| --- | --- |
| `import_parts` | Reads SVG/DXF files or one LightBurn project, writes a part library (exact curves plus nesting polygons, mm) and returns part ids, areas, bounds, import warnings and separate stock-outline summaries |
| `nest` | Nests library parts on fixed sheets with a repeatable budget (`time_budget_s` ≤ 300, optional `time_limit_s` ≤ 600, `seed`, `threads`); writes `job.json`, `layout.json`, `report.json`, `run.json`, `preview.png`, per-sheet SVG/DXF or preserving LBRN2 files, and `job-sheet.html` and `parts.csv` to tell the pieces apart; replies with a `summary` sentence and each sheet's part counts; sends progress notifications |
| `validate_layout` | Checks a layout file against a request with the independent validator; each violation has a `code`, a `message` and, for one about particular parts, `placements` (indexes into the layout's placements) |
| `export_layout` | Writes per-sheet SVG/DXF or preserving LBRN2 files from a valid layout, with `labels` on the pieces if asked, and the job sheet and table of parts; arcs and splines stay curves |
| `export_offcut` | Extracts reusable rectangular (guillotine) or exact (true-shape) leftover remnants from a valid layout and writes `SHEET`-layer SVG/DXF files ready to re-import as stock outlines in future jobs |
| `quote_layout` | Computes exact curve cut lengths (deducting verified common-line savings), pierce counts, material utilization, trailing offcut area, estimated cut time and optional shop cost breakdown |
| `estimate_sheets` | Net part area over usable sheet area: a necessary lower bound, never a layout; flags parts that fit no sheet |

## An ordinary job

Four short calls, from v0.5.0:

```text
import_parts    {"paths": ["parts.svg"]}
nest            {"library_path": "nestbolt/parts-library-1.json",
                 "request": {"parts": [{"id": "parts-1", "quantity": 4, "rotations": [0, 180]}],
                             "sheets": [{"width_mm": 600, "height_mm": 400, "margins_mm": 5}],
                             "spacing_mm": 2}}
quote_layout    {"layout_path": "nestbolt/runs/<run>/layout.json", "pricing": {"cut_speed_mm_per_min": 1200}}
export_offcut   {"layout_path": "nestbolt/runs/<run>/layout.json", "out_dir": "offcuts/job-1"}
```

- **`layout_path` is enough after `nest`.** Each run folder keeps its library path and request in
  `run.json`, so `validate_layout`, `export_layout`, `export_offcut` and `quote_layout` need neither (the two
  exports still need a new `out_dir`). The library itself is not copied: leave its file where it is.
  Give `library_path` and `request` for a layout from elsewhere. The folder of a `nestbolt nest`
  on the command line needs neither (newer than v0.5.0).
- **Shorthand.** `margins_mm` takes one number for all four sides, or only the sides that are not
  zero. `rotations` takes a list of degrees, `"free"` or `"none"`. The long forms still work. Other
  unknown or misspelt fields are refused.
- **Parts lists.** `import_parts` also reads quantities and plain rectangles from a CSV file or an Excel or
  LibreOffice workbook, or the same rows as `list_text` (newer than v0.5.0). `nest` without `parts` then
  nests what the list asks for. See [parts lists](IMPORTING.md#parts-lists).
- **Drawings from other people** (newer than v0.5.0). Files that share a name are all kept, with ids such as
  `bracket.svg-1` or `ada/part-1`. A message that a part is a thin ring, or has a line all round inside its edge, asks
  for a decision: if the user says that it is one solid piece, import again with its id in
  [`solid_parts`](IMPORTING.md#outlines-drawn-twice-and-lines-inside-the-edge). `scale` corrects a drawing that states
  the wrong unit, for all files of the call. If a message says that a file stops before its proper end, get a whole
  copy before you nest.
- **A picture.** `"show_layout": true` also returns the layout as a PNG, up to six sheets side by
  side. The same picture is always saved as `preview.png`.
- **Which piece is which** (newer than v0.5.0). Each run has a `job-sheet.html` to print, with the
  number of its part on every piece: tell the user. `part_names` in the reply gives the `number` and
  `name` of the parts in `sheets[].parts`; of more than 200 parts it has the first 200, with
  `part_names_truncated`, and `parts.csv` has all. Give a part a better name with `"name"` in the
  request. `export_layout` with `"labels": "number"` or `"name"` writes them on the pieces of a
  finished run, on layer `LABEL`. See [telling the pieces apart](IMPORTING.md#telling-the-pieces-apart).
- **Refusals** are tool results with `isError`, not protocol errors, so that clients show them to the
  model. Those for an unknown part, a missing drawing or a part too large for the sheet name the
  ids, files or sizes. For programs, their structured content is
  `{"error": {"code", "message", "file", "part", "missing"}}` (newer than v0.5.0), with the
  [codes of the command line](EMBEDDING.md#exit-codes-and-failures).
- **Size.** The whole tool list is under 18 KB; in v0.4.0 it was 64 KB, sent with every request.

v0.4.0 and earlier need `library_path` and `request` in every call and the long forms.

## The request

A `nest` request names library parts and the sheets, in millimetres:

```json
{
  "parts": [{"id": "parts-1", "quantity": 4}, {"id": "parts-2", "quantity": 12, "rotations": {"kind": "free"}}],
  "sheets": [{"width_mm": 600, "height_mm": 400, "margins_mm": {"left": 5, "right": 5, "bottom": 5, "top": 5}}],
  "spacing_mm": 1.0,
  "edge_spacing_mm": 1.0
}
```

Rotations default to 0/90/180/270 degrees and mirroring to off. Parts may be
placed inside the holes of larger parts. See `examples/nest-request.json`.
The optional request field `"quick_start": true` tries a conservative rectangle
arrangement before improving it. It is off by default, may use more material,
and retains original-geometry validation and all placement constraints. Stocks
or angles outside that shortcut fall back to the ordinary constructor.

Set `"placement_anchor": "bottom-left"` or `"bottom-right"` to move each plain
rectangular sheet's packing toward that corner after the search. The default
is `"none"`. Margins, edge spacing and gaps are kept. Sheets with defects or
outlines stay in place. The move cannot increase reported material or sheet
count, or worsen a sheet's lead report. The reply and `report.json` list each
sheet's translation in millimetres or the reason it stayed in place. Releases
through v0.2.0 refuse the field.

### When not every part has a place

A `nest` in mode `all` that cannot place every copy writes nothing, and its refusal says which parts are
left and why (newer than v0.5.0). The words are in `message`, the data in `error.missing`:

| `reason` | Meaning | What helps |
| --- | --- | --- |
| `too_large` | These parts fit no sheet at the turns they may make. Certain, and said before any search | A larger sheet, smaller margins or other `rotations` |
| `too_little_area` | The parts cover more than the sheets have; `area` gives both figures. Certain, and said before any search | More sheets (`count`) or fewer parts |
| `not_found` | The search found no place. There may be one | More `time_budget_s`, one more sheet or less spacing |

`missing.parts` lists each part with the copies without a place, the copies requested and its size;
`largest_sheet_mm` is what the largest sheet has inside its margins and edge spacing.

**`"allow_missing": true` in the request takes the best layout without them** and writes its cut files. Parts that fit
no sheet no longer stop the others. That layout is not what was asked for, so `validation.valid` stays `false`, and
the reply, `report.json` and `validate_layout` keep listing what is `missing`, with the layout's own figures
in `missing.metrics`. Every other rule is checked as always. Set it when the user agrees to cut less than the job, and
tell them what is missing. The exports, the offcut and the quote take such a layout because `run.json` has the field.

The modes `fill_area` and `fill_priority` leave parts out on purpose: such a layout is valid, and the reply names
the parts in `left_out`. `fill_area` covers the most area, `fill_priority` takes the highest `priority` number first.

### Going on from an earlier layout

To add parts to an earlier layout, or to nest again around parts that must not
move, call `nest` with `"keep_layout_path"` set to that run's `layout.json` (or its
folder, newer than v0.5.0) and a request whose quantities include the kept copies. Those placements stay where
they are and the remaining copies are placed around them, on the kept sheets
first and then on further sheets.

**If a sheet is already cut, name it in `"cut_sheets"`** beside `keep_layout_path`, for
example `["sheet-0"]` (newer than v0.5.0). Without it, new parts can land on that sheet and the layout is
still valid. Only the named sheets then stay as they are: nothing is added to them, the
copies on the other sheets are nested again, and no cut files are written for them, so
none is cut twice. Quantities still include the copies already cut.

To keep only some placements, put a layout
with just those placements and their sheets in the request's `"keep"` field
instead. Kept placements must be a valid layout for the request apart from
being complete; otherwise the call fails and names the violations. A sheet
`count` includes the kept sheets, holes of kept parts stay empty, the
common-line search bonus applies only on further sheets, and `keep` with
`placement_anchor` is refused. A kept coordinate can differ from its input in
the last binary digit, because it is read from JSON. Releases through v0.2.0
refuse the field.

For drawings that already include the kerf, v0.4.0 and later accept
`"common_line": {"tool_paths": true, "search_bonus": true}`. Omit `kerf_mm`
and `lead_in`. Pass the same request to `nest`, `export_layout` and
`quote_layout`. Each detected shared straight edge appears once on COMMON
and is removed from CUT. The quote counts one pierce per exported cut path.
Check the [limits on shared contacts](COMMON_LINES.md#lines-that-already-include-the-kerf).

Ordinary SVG exports from `nest` and `export_layout` keep each SVG part's outline and
hole colours. Score lines, engraved fills, text and embedded images lying on a
part move with every placement in one group per copy. Open SVG paths lying on a
part import as this artwork rather than failing; other open paths still fail the
import. DXF parts keep their contour colours too, and, with an explicit layer or
colour selection, unselected entities lying on them in colours other than the
cut colours. A request that allows mirroring a part with artwork elements
(scores, engraves, text) is refused; contour colours alone do not prevent it.
Ordinary DXF exports keep one black CUT layer. A library passed to any tool has its
artwork checked on load; an element the SVG reader would not write refuses the
library with an error naming the part. See [SVG
artwork](IMPORTING.md#svg-scores-engraves-and-text-move-with-their-part).

The library, request and `report.json` formats are JSON Schemas in
[schemas/](../schemas/README.md). `report.json` lists exported files relative to
its own directory; the `nest` reply lists them relative to the workspace. Both
repeat in `warnings` what the import said about each drawing (newer than v0.5.0). The
reply gives the first 20, with `"warnings_truncated": true` when there are more.

## Rules

- **Workspace.** Every path must lie inside the server's working directory, or
  `NESTBOLT_WORKSPACE` when set. Paths with `..` or outside it are refused.
- **No overwrites.** Libraries, layouts and exports are always new files; an
  output directory must be new or empty. It appears with all of its files, or not at
  all when the call fails (newer than v0.5.0).
- **Cancelling.** A cancelled `nest` ends its search, usually within a second, and writes
  nothing; so does one whose client goes away. The server answers other calls while a nest
  runs. Up to v0.5.0 a cancelled nest runs to its end and writes its files.
- **Small replies.** Geometry stays in files; the combined part/stock summary is
  capped at 200 entries, with separate total counts and truncation flags.
- **Repeatable.** `nest` measures its budget in deterministic work, so the same
  library, request, budget, seed and `threads` give the same layout on the same build.
  `threads` searches run at the same time, each with its own seed, and the best is kept
  (newer than v0.5.0). The default is half of the computer's threads, at most 4, so set it
  for the same layout on every computer. The reply's `seed` is the best search's. If
  the real-time limit (`time_budget_s`) arrives first, the reply says
  `"repeatable": false` and explains that a larger budget repeats. See the
  [search contract](SEARCH_CONTRACT.md).
- **Checked.** Every returned layout has passed the independent validator.
  Errors say what to change (unknown part ids, missing sheets, paths).

## Connecting

The [install script](../README.md#quick-start) puts a release's `nestbolt-mcp` in `~/.local/bin` and prints the
`claude mcp add` line for it. Or build the server, then register the absolute path of the executable:

```sh
cargo build --release -p nestbolt-mcp --locked
```

```powershell
claude mcp add --transport stdio --scope local nestbolt -- C:/DEV/Nestbolt/target/release/nestbolt-mcp.exe
codex mcp add nestbolt -- C:/DEV/Nestbolt/target/release/nestbolt-mcp.exe
```

On `main`, `nestbolt-mcp --version` and `--help` answer without a client, which is a quick check of an installed copy; v0.5.0 and
earlier ignore both and stop with `connection closed: initialize request`.

On Linux/macOS the binary has no `.exe` suffix. For Claude Desktop or a project
configuration, merge this object into the MCP settings:

```json
{
  "mcpServers": {
    "nestbolt": {
      "command": "C:/DEV/Nestbolt/target/release/nestbolt-mcp.exe",
      "args": [],
      "env": {"NESTBOLT_WORKSPACE": "C:/path/to/your/cutting/files"}
    }
  }
}
```

For Codex:

```toml
[mcp_servers.nestbolt]
command = 'C:\DEV\Nestbolt\target\release\nestbolt-mcp.exe'
env = { NESTBOLT_WORKSPACE = 'C:\path\to\your\cutting\files' }
tool_timeout_sec = 330
```

`nest` can run for up to 300 seconds, or up to 600 when its `time_limit_s` is set; `tool_timeout_sec` lets Codex
wait a little longer than the default (raise it for a longer `time_limit_s`).

**Or install the Claude Code plugin.** It registers the server and a `nestbolt` skill that tells
the agent when and how to nest. It starts `nestbolt-mcp` from your PATH and doesn't install it:
extract `nestbolt-mcp` from the [v0.5.0 release](https://github.com/skulitom/Nestbolt/releases/tag/v0.5.0)
archive for your platform into a folder on your PATH first. Then, inside Claude Code, add the marketplace by its file's URL, so Claude Code
fetches only the `plugin/` folder rather than cloning the repository and its benchmark data:

```text
/plugin marketplace add https://raw.githubusercontent.com/skulitom/Nestbolt/main/.claude-plugin/marketplace.json
/plugin install nestbolt@nestbolt
```

Restart Claude Code. The workspace is the folder Claude Code was started in. Use the plugin or
`claude mcp add`, not both.

**Other clients.** The README's [use from agents](../README.md#use-from-agents) section has
configuration for Kimi Code CLI, OpenCode and DeepSeek Harness (checked on Windows on 2026-11-05; for
DeepSeek Harness, only that it accepts the configuration), and shows how to install the `nestbolt` skill
for other agents with `npx skills add skulitom/nestbolt-plugin`.

## Evidence and remaining acceptance

`crates/mcp/tests/connection.rs` starts the real executable as an MCP child
process, lists the seven tools, imports `examples/parts.svg`, nests twice with
the same seed (identical layouts when repeatable), validates, exports and
estimates, and checks that a path outside the workspace is refused.

G7 passed in the [recorded real Claude Code run](../benchmarks/results/g7-claude-20261012T145002Z-3180a8d5.md): the client listed tools, imported a sample SVG, nested with a 10-second budget and exported a layout accepted by the independent validator. The two earlier attempts remain in the evidence.

[v0.5.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.5.0) was released on 2026-12-22, and its [registry publication](https://github.com/skulitom/Nestbolt/actions/runs/51146855602) succeeded the same day after the download test. [v0.4.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.4.0) was released on 2026-12-17, and its [registry publication](https://github.com/skulitom/Nestbolt/actions/runs/49945030390) succeeded the same day after the download test. [v0.3.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.3.0) was released on 2026-12-11, with native archives, a source archive, notices, checksums and the Windows MCPB, and its [registry publication](https://github.com/skulitom/Nestbolt/actions/runs/48682709703) succeeded the same day. [v0.2.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0) was released on 2026-11-28, and its [registry publication](https://github.com/skulitom/Nestbolt/actions/runs/46159112353) succeeded the same day. [v0.1.0](https://github.com/skulitom/Nestbolt/releases/tag/v0.1.0) (2026-10-14) and the [v0.2.0-alpha.1 preview](https://github.com/skulitom/Nestbolt/releases/tag/v0.2.0-alpha.1) (2026-10-16, with its [release checks](RELEASE_READINESS.md)) remain available. [Status](STATUS.md) distinguishes completed gates from outstanding requirements. Registry publication remains a separate action after each stable release.


## Engraving

Text and marks are left out of DXF exports, with an import warning, unless `import_parts` gets
`"engrave_layers": ["ENGRAVE"]`: layer names, colours such as `"#0000ff"` for an SVG without layers, `"text"` for all text and `"open"` for open lines lying on a part. They are then never cut, move with their part, and are on a layer of their own in
the DXF files. The reply of `nest` lists these layers with their colours under `engraving`, for the user's laser
settings, and counts the parts whose marks are missing from the DXF. See
[what is kept](IMPORTING.md#engraving-in-dxf-files). Pockets and drill holes of a CNC job work the same way.

If only one of a left and right pair is drawn, `"mirrored_copies": ["side-1"]` in `import_parts` adds its mirror image as
the part `side-1-mirrored`, with its pockets, holes and engraving. `allow_mirror` in a request is something else: it lets
the search turn copies over to save material, and is refused for a part with engraving.


## Imported sheet boundaries

An SVG without a real page size is read at 96 units to the inch, while Adobe Illustrator counts 72, and in one written by
hand or by a script a unit is often 1 mm. An import warning then gives the largest part at each of these scales; if nothing
in the job settles it, ask. `"svg_user_unit_mm": 0.352778` sets 72, and 1 sets mm. It applies to every file of the call, but
never to a file with a real size. `hole_sizes_mm` of each part helps to tell: a bolt hole or a cutout has a known size.
`nest` says again, in `summary` and `guessed_sizes`, when a size is a guess.

`import_parts` discovers the `SHEET` layer independently of cut selection.
`sheet_layers` chooses other stock layers. Its reply includes `sheet_outlines`
summaries and a `sheet_outline_count`; actual polygons stay in the library.
Use `{"from_import":"arranged-sheet-1","count":1}` as a request sheet. The same
request is used for nesting, validation, re-export and estimation.

The search uses the least material overall and ignores the order of the sheets. To use up a leftover
first, give its request sheet a `count` and `"use_first": true`: it is filled before the other sheets, which take the rest. A sheet may have
a `name`, such as `"leftover 12"`, that the job sheet prints beside its size (newer than v0.5.0). A roll is
`{"width_mm": 1500, "roll": true}` (newer than v0.5.0): it is as long as needed, or as long as its `height_mm`. The parts are packed from its
end, `summary` and `cut_off` say how much to cut off, and the files and a quote are about that piece. A sheet beside a roll that
is long enough is used only if it holds every part or has `use_first`. In `quote_layout`,
`"pricing": {"sheet_cost": 38, "stock_costs": {"leftover": 0}}` keeps a leftover with the request `id`
`leftover` from being charged as a full sheet. See
[stock selection, normalization and curve clearance](IMPORTING.md#sheet-outlines-in-pre-arranged-nests).


## LightBurn projects

`import_parts` accepts one `.lbrn2`/`.lbrn` file. Its `lightburn` reply reports the
source name, unit count, fixed-shape count, origin flags and up to 200 layers,
including kerf in millimetres. Full XML remains in the library file. Nesting and
validation derive the rigid units again from that source, including disconnected
group components; area estimates include every component.

`nest` exports `.lbrn2` automatically for a LightBurn library. `export_layout`
also accepts `format: "lbrn2"`; omit `format` to use the source default. Its
`sheet_outline` defaults to true for LightBurn and false for SVG/DXF. Set it to
false to omit the added T1 boundary. Requests, quantities, rotations, mirrors,
stock choices, independent validation and no-overwrite rules are shared.
With lead allowances enabled, separate SVG/DXF cutting files contain original
cutting curves with the chosen starts and LEADIN review paths, alongside the
preserved editable project. Engraving, images and their bounding rectangles do
not become cuts. Without that cutting-sidecar workflow, arbitrary conversion
to SVG/DXF is refused because it would discard project data.
See [current import limitations](IMPORTING.md#editable-lightburn-projects),
including uncached text and mixed fixed/movable groups, and
[lead setup](LEAD_INS.md) for the separate cutting files. Legacy `.lbrn` inputs
write modern `.lbrn2` sheet files.
