---
name: nestbolt
description: "Nest parts on sheets for laser cutting, CNC routing, plasma, waterjet, fabric or leather: fit SVG or DXF part outlines onto fixed stock sheets with spacing and margins so the job uses the least material, check the layout and save per-sheet SVG/DXF cut files. Use when someone asks to nest parts, fit parts on a sheet or plate, cut down material waste, or work out how many sheets a job needs. Free, local, no account, nothing uploaded."
license: MIT
compatibility: "Needs the nestbolt-mcp executable on PATH, from the Nestbolt v0.5.0 release (Windows x64, Linux x64, macOS Apple silicon)."
---

# Nestbolt sheet nesting

Nestbolt arranges parts on fixed sheets so they use the least material, for laser cutters, CNC
routers, plasma, waterjet, fabric and leather. It runs on this computer: no account, no network,
nothing uploaded. Every layout it returns has passed an independent geometry check, and exports
keep the original arcs and curves.

## When to use it, and when not

| Request | Use |
| --- | --- |
| Fit these SVG or DXF parts on 600 x 400 mm sheets with 2 mm spacing | `import_parts`, then `nest` |
| How many sheets will this order need, roughly, before I buy material? | `estimate_sheets` (a lower bound), then `nest` for a real layout |
| Is this layout file still valid for these parts and sheets? | `validate_layout` |
| What is left of the sheet as a reusable offcut file? | `export_offcut` (rectangular remnants by default, or `exact` ones; pieces under 2,500 mm² or 25 mm are left out unless asked for) |
| How long is the cut, how many pierces, what does the job cost? | `quote_layout` (speed in mm per minute, so 20 mm/s is 1200; without prices it gives lengths, pierces, areas and the offcut) |
| Write the cut files again as DXF | `export_layout` |
| Which piece is which after cutting? Something to print for the workshop | `job-sheet.html` beside the cut files, and `labels` in `export_layout` (servers newer than v0.5.0) |
| Generating tool paths or G-code, feeds and speeds, or machine settings | Not Nestbolt: it writes nested SVG or DXF files (or LightBurn projects, a preview feature) for the user's CAM or laser software. Drawings whose lines are already the tool paths can still be nested: see `tool_paths` below |
| A guarantee that parts fit the machine or are safe to cut | Not given: Nestbolt gives no machine-safety or fit certification |

LightBurn projects (`.lbrn2`, `.lbrn`) are a preview feature: Nestbolt nests one project and writes
an editable `.lbrn2` per sheet. Say it is a preview whenever you use or mention it.

## Workflow

All lengths are millimetres. Every path must be inside the workspace: the folder Claude Code was
started in (or `NESTBOLT_WORKSPACE` when set). Paths with `..` or outside it are refused, and
Nestbolt never overwrites a file: outputs go to new files and new or empty folders.

1. **Import.** `import_parts` with `paths` (SVG or DXF files inside the workspace). It writes a
   part library and returns part ids, areas, bounds and import warnings. Check each part's `bounds_mm`
   against the drawing, and read the warnings: they say when a DXF has no units and which layers or
   entities were skipped, duplicates cleaned or gaps closed. An open outline is an error, not a warning,
   except in an SVG, where an open path lying on a part (a score or fold line) moves with the part.
   An SVG can import at the wrong scale with no warning: if `bounds_mm` doesn't match the drawing, give
   a copy of the SVG a `viewBox` and a page size in mm (or, with no `viewBox`, pass `svg_user_unit_mm`),
   import again and check again. With no visible layer named cut, outline or profile, visible closed outlines
   on other layers can become parts: one inside another is its hole, and one inside a hole is a part again.
   Hidden ones are skipped with a warning. An outline on a layer named SHEET is read too, so name the
   part layers in `layers` when the drawing has a stock outline. Check the part count and the holes.
   `dxf_unit_mm`, `layers` and `close_gaps_mm` set the rest. Servers newer than v0.5.0 also read a cut list:
   give the CSV or .xlsx with the drawings, or type rectangles as `list_text` ("name,length,width,quantity", then a row
   for each), and leave `parts` out of the request. Never leave out rows with `skip_rows` without telling the user.
   They also say when a part is a thin ring because its outline is drawn twice, or has a line to stitch or fold inside: ask
   the user, and if it is one solid piece, import again with its id in `solid_parts`. `scale` corrects a drawing that states
   the wrong unit. If a message says that a file stops before its proper end, parts or holes may be missing: ask for a whole copy.
2. **Nest.** `nest` with the `library_path` and a `request`: parts by id with quantities, the sheets
   in mm, and spacing. For example:

   ```json
   {
     "parts": [{"id": "parts-1", "quantity": 4}, {"id": "parts-2", "quantity": 12, "rotations": {"kind": "free"}}],
     "sheets": [{"width_mm": 600, "height_mm": 400, "margins_mm": {"left": 5, "right": 5, "bottom": 5, "top": 5}}],
     "spacing_mm": 1.0,
     "edge_spacing_mm": 1.0
   }
   ```

   For a roll of fabric, leather or vinyl, servers newer than v0.5.0 take `{"width_mm": 1500, "roll": true}` as a sheet: it is as
   long as needed, and the summary says how much to cut off.

   Rotations default to 0, 90, 180 and 270 degrees, and mirroring to off. Small parts may go inside
   the holes of larger ones. `time_budget_s` (1 to 300, default 10) is the search budget; the same
   library, request, budget and `seed` repeat the same layout unless the reply says
   `"repeatable": false` (`time_limit_s`, up to 600, lets a slower computer finish the same
   repeatable work). The reply gives the sheets used, material use and the per-sheet SVG and
   DXF files it wrote.
   When not every part has a place, servers newer than v0.5.0 write nothing and name the parts and the reason. For
   `too_large` and `too_little_area` more time never helps: change the sheets or the quantities. For `not_found`, try
   a larger `time_budget_s` once, then more sheets. `"allow_missing": true` in the request writes the best layout
   without those parts: ask the user first, and say which parts are missing. Its `"valid": false` is meant so.
3. **Report.** Tell the user the sheets used and the material figures from the reply, and where the
   cut files are. Servers newer than v0.5.0 also write `job-sheet.html`: tell the user to print it, since it shows
   which piece is which. If they want that on the pieces, `export_layout` with `"labels": "number"` or `"name"` writes it
   on layer LABEL, to engrave or draw and not to cut. Give parts names people know with `"name"` in the request.
   `validate_layout` re-checks a layout file; `export_layout` writes SVG, DXF (or
   LBRN2 for a LightBurn library, a preview feature) into a new folder. `validate_layout` and
   `quote_layout` write no file: save their reply if the user wants it. Without `out_dir`, `nest` makes a new folder
   under `nestbolt/runs/` and names it in the reply. With v0.4.0 or earlier, give `out_dir` when you nest more than
   once in a row: there the folder name is only the second and the seed. Pass on every doubt in the reply's `warnings`
   (servers newer than v0.5.0; before, only `import_parts` gives them), such as a layer left out or a guessed size.

From v0.5.0, `nest` saves `run.json` beside `layout.json`, with the request and the library's path but not the library:
leave the library file where `import_parts` wrote it. For such a run, give `validate_layout` and `quote_layout` just
`layout_path`, and `export_layout` and `export_offcut` that and a new `out_dir`. Servers from v0.5.0 also take
`"margins_mm": 5` and `"rotations": [0, 180]`, and `"show_layout": true` in `nest` returns a picture. With v0.4.0 or
earlier, repeat `library_path` and the exact `request` in those calls and use the long forms above. Give both, too, for a
folder without `run.json`: a v0.4.0 run, or a folder of the `nestbolt` command below (its `library.json` as `library_path`,
the contents of its `request.json` as `request`; servers newer than v0.5.0 find these two by themselves).

Without the MCP tools but with a shell, the `nestbolt` command does the same in one step from v0.5.0:
`nestbolt nest parts.svg --sheet 600x400 --spacing 2 --quantity 4`, then `nestbolt quote parts-nested`.
It searches for up to 60 s unless `--seconds` says otherwise. A second run writes `parts-nested-2`: give `nestbolt quote`
the folder named in the last line on standard error. Newer than v0.5.0: Ctrl+C ends the search and keeps the best layout,
and a command that fails prints `{"error": {"code", "message", "file", "part"}}` on standard output, with
[exit codes](https://github.com/skulitom/Nestbolt/blob/main/docs/EMBEDDING.md#exit-codes-and-failures) of their own.

The request accepts `"quick_start": true` (off by default): it tries a conservative first layout
before improving it, and may change material use. The request schema refuses unknown fields. v0.1.0
has no `quick_start`, `time_limit_s`, `export_offcut` or `quote_layout`: leave them out with that server.

To add parts to an earlier layout, or to nest again around parts that must not move, call `nest`
with `keep_layout_path` set to that run's `layout.json` and quantities that include the kept
copies: those placements stay where they are and the rest are placed around them. To keep only
some placements, put a layout with just those placements and their sheets in the request's `keep`.
`"placement_anchor": "bottom-left"` or `"bottom-right"` moves each plain sheet's parts into that
corner after nesting; it cannot be combined with `keep`. Servers before v0.3.0 refuse `keep`,
`keep_layout_path` and `placement_anchor`.

When the drawn lines already include the kerf (many hobby lasers cut each line where it is drawn),
set `"common_line": {"tool_paths": true, "search_bonus": true}` in the request and leave out
`kerf_mm` and `lead_in`: parts may touch, and each shared straight edge is cut once, on the drawn
line (without `search_bonus`, parts that could share an edge may stay apart). Pass the same request
to `validate_layout`, `export_layout` and `quote_layout`. Tell the user that shared edges are on the
COMMON layer and the rest of each outline on CUT, often as open paths: both layers are cut as
exported, with no kerf compensation. It needs SVG or DXF parts: a LightBurn library is refused, so
export the cutting outlines from LightBurn as SVG or DXF first. Servers before v0.4.0 refuse
`tool_paths`. The limits on shared edges are in
[COMMON_LINES.md](https://github.com/skulitom/Nestbolt/blob/main/docs/COMMON_LINES.md#lines-that-already-include-the-kerf).

`estimate_sheets` is net part area over usable sheet area: a necessary lower bound for planning
and quotes, never a layout. It also flags parts that fit no sheet in any allowed rotation inside its margins; part and edge spacing aren't counted, so `nest` can still refuse one.

## If Nestbolt's tools are missing

The Claude Code plugin registers the `nestbolt` server and this skill, but it doesn't install the
program. Without `nestbolt-mcp` on PATH, the server fails to start (`/mcp` shows
`plugin:nestbolt:nestbolt` failed) and no Nestbolt tools appear. With the user's agreement, run the
[install script](https://github.com/skulitom/Nestbolt/tree/main/scripts), which checks the download and
puts both programs in `~/.local/bin`:

- Linux and macOS: `curl -fsSL https://raw.githubusercontent.com/skulitom/Nestbolt/main/scripts/install.sh | sh`
- Windows PowerShell: `irm https://raw.githubusercontent.com/skulitom/Nestbolt/main/scripts/install.ps1 | iex`

If it says the folder isn't on PATH, show the user what it prints. Then restart Claude Code from a
new terminal. On Linux the programs need glibc 2.28 or newer (Ubuntu 20.04, Debian 10 and later); on an
older system the script installs nothing and says so. By hand instead:

1. Download the archive for their computer from the
   [v0.5.0 release](https://github.com/skulitom/Nestbolt/releases/tag/v0.5.0):
   `nestbolt-v0.5.0-x86_64-pc-windows-msvc.zip`, `nestbolt-v0.5.0-x86_64-unknown-linux-gnu.tar.gz`
   or `nestbolt-v0.5.0-aarch64-apple-darwin.tar.gz`, and check it against `SHA256SUMS` from the
   same release.
2. Extract `nestbolt-mcp` (`nestbolt-mcp.exe` on Windows) into a folder on the user's PATH.
3. Restart Claude Code from a new terminal, so the plugin finds it.

Without installing anything, the [browser app](https://skulitom.github.io/Nestbolt/) nests SVG and
DXF files on the user's own computer; nothing is uploaded. More: the
[README](https://github.com/skulitom/Nestbolt#readme) and the
[agent interface](https://github.com/skulitom/Nestbolt/blob/main/docs/AGENT_INTERFACE.md).
