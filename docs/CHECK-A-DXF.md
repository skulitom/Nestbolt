# Check a DXF before you cut it

What Nestbolt's import report says about a drawing someone sent you, before anything is nested or cut: size and units,
which layers were read, open outlines, duplicated lines. The messages and numbers below are from
`nestbolt` v0.2.0 (the Windows x64 download of 28 November 2026), run on 1 December 2026 on test drawings published with the
project in `web/public/compare/data/dxf-fixtures-2026-11-27/fixtures` ([what each one is](../web/public/compare/data/dxf-fixtures-2026-11-27/README.txt)),
or on small edits of them described where they are used. The report tells you what was read. It does not know what
the drawing was meant to be: see [what it does not check](#what-it-does-not-check).

Import options in full: [IMPORTING.md](IMPORTING.md).

## Get the report

```sh
nestbolt import drawing.dxf --output lib.json
```

The command prints a JSON report and writes the part library, which must be a new file: a second run with the same name stops
with `cannot create lib.json (it may already exist)`. Part sizes below are read from each part's `bounds_mm`, rounded. `import_parts` on the MCP server returns the same report.
For `plates-mm.dxf` it lists three parts, `80 × 50 mm` with one hole, `60 × 40 mm` and `70 × 70 mm`, with
no warnings and `open_contours` empty, and:

| Field | In this report |
| --- | --- |
| `units` | `declared: true`, `mm_per_unit: 1.0`, `possible_inches: false`, `largest_dimension_in_drawing_units: 250.0` |
| `layers` | `CUT`: 4 entities, 4 selected; `selection_mode`: `named_cut_layers` |
| `cleanup` | 0 duplicate, 0 overlapping, 0 zero-length segments |
| `entries`, `warnings` | empty |

Check the sizes against the drawing you expect, and the number of parts. On the MCP server, `import_parts` gave the same
report for this file, and for `open-contour.dxf` below it returned the same message as an error.

## 1. The units

`plates-inch.dxf` (its header declares inches): the parts come out at the drawn size, `80 × 50 mm`, `60 × 40 mm` and
`70 × 70 mm`, with `mm_per_unit: 25.4` and `declared: true`.

`plates-r12-nounit.dxf` (an R12 file with no units, drawn in inches): by default the report reads it at 1 mm per unit and
says so. Its three parts came out as `3.15 × 1.969 mm`, `2.362 × 1.575 mm` and
`2.756 × 2.756 mm`, with `declared: false`, `possible_inches: true` and these two warnings:

```text
plates-r12-nounit.dxf: no drawing units; assuming 1 mm per unit
plates-r12-nounit.dxf: drawing units are missing and the largest selected dimension is 9.842520 units (under 60); this may be an inches drawing. Choose inches (25.4 mm per unit) if appropriate; current scale is 1 mm per unit. No automatic rescaling was applied
```

With the unit given (`nestbolt import plates-r12-nounit.dxf --output lib.json --dxf-unit-mm 25.4`) the same file gave the
drawn size, `80 × 50 mm` and the others; the report still says `declared: false` and `possible_inches: true`. The first
warning now names 25.4 mm per unit, and after v0.5.0 the second is gone. Until you give the unit, versions after v0.5.0
name the option to use in that second warning, and repeat in the result of `nestbolt nest` that the size is a guess.

The inches hint comes only when the largest dimension is under 60 units. `mm-no-unit.dxf` (`plates-mm.dxf` with `$INSUNITS`
set to 0, so 250 units across) got `possible_inches: false` and one warning, `no drawing units; assuming 1 mm per unit`.

A drawing with a declared unit keeps that unit: `nestbolt import
plates-inch.dxf --output lib.json --dxf-unit-mm 10` gave `25.4` mm per unit and the drawn sizes, not 10.

## 2. Hidden layers

`plates-hidden-layers.dxf` has the plates on a frozen layer (`CUT`) and a switched-off layer (`PROFILE`), and a visible
200 × 120 mm frame on `NOTES`. With no `--layers`, the import took only the frame: one part, `200 × 120 mm`,
`selection_mode: closed_contours`, and the report said what it left out:

```text
plates-hidden-layers.dxf: ignored 1 CIRCLE on layer "CUT": hidden DXF entity or layer
plates-hidden-layers.dxf: ignored 2 LWPOLYLINE on layer "CUT": hidden DXF entity or layer
plates-hidden-layers.dxf: ignored 1 LWPOLYLINE on layer "PROFILE": hidden DXF entity or layer
```

`nestbolt import plates-hidden-layers.dxf --output lib.json --layers CUT,PROFILE` read the plates: `80 × 50 mm`,
`60 × 40 mm` and `70 × 70 mm`, and reported the frame on `NOTES` as not selected.

## 3. Open outlines and small gaps

`open-contour.dxf` is `plates-mm.dxf` with the second outline's closed flag (group code 70) set from 1 to 0. Nothing was
written; the command exited with code 1 and said:

```text
Error: cannot import open-contour.dxf: 1 selected contour(s) remain open; no partial library was created. CUT:LWPOLYLINE: open path from (100.000000, 0.000000) to (100.000000, 40.000000); end gap 40.000000 mm; join these endpoints in the source drawing (automatic repair is limited to 1 mm). If these are score or construction paths, exclude their layer/colour and import again
```

`small-gap.dxf` is `plates-mm.dxf` with the second outline open and a fifth vertex added 0.03 mm from its first. The
import was refused in the same way and suggested the repair:

```text
Error: cannot import small-gap.dxf: 1 selected contour(s) remain open; no partial library was created. CUT:LWPOLYLINE: open path from (100.000000, 0.000000) to (100.000000, 0.030000); end gap 0.030000 mm; enable Close gaps up to 0.030000 mm. If these are score or construction paths, exclude their layer/colour and import again
```

Adding `--close-gaps 0.05` to the same command made it import, and recorded the closed gap
(`size_mm: 0.03`) and warned:

```text
small-gap.dxf: CUT:LWPOLYLINE: closed gap 0.030000 mm from (100.000000, 0.030000) to (100.000000, 0.000000) with explicit Close gaps
```

With a gap of 0.004 mm instead of 0.03 mm the drawing imported with no warning: that gap is smaller than the
0.005 mm silent join limit. With 1.5 mm, `--close-gaps 1` did not help: the error says the automatic repair is limited to 1 mm.

## 4. Duplicated lines

`duplicate-entity.dxf` is `plates-mm.dxf` with the second outline drawn twice, and `duplicate-hole.dxf` has the hole
twice. Both imported with the same parts as the original and reported `cleanup.duplicate_segments_removed`:
4 segments and 1 (the hole's full circle). In both, the copy keeps the original's entity handle, so a second
warning says that handle occurs twice. With a handle of its own the copy of the outline only gets the cleanup warning:

```text
duplicate-own-handle.dxf: cleanup removed 4 exact duplicate segment(s), 0 zero-length segment(s); merged 0 overlapping collinear segment(s)
```

The same straight-sided outline drawn in reverse order was also counted (4 segments). An outline whose two 40 mm
sides are arcs (bulge 0.5) drawn again in the same order was too (4); drawn again in reverse, the import stopped
with an open contour (`open path from (100.000000, 0.000000) to (100.000000, 40.000000)`). Reversed copies of curved outlines are not reliably caught.

## 5. Text

Text on a cut layer is left out and reported. `plates-mm.dxf` with one TEXT entity added on layer `CUT` gave the same three
parts and this warning:

```text
text-on-cut.dxf: ignored 1 TEXT on layer "CUT": not a cut outline, and left out of the exported files; name its layer, its colour or "text" for engraving if it is engraved, or explode/convert it to closed paths in the source drawing if it must be cut
```

## What it does not check

The report shows what was read. Four kinds of fault it can miss, each one tried on a drawing from the kit. Versions newer
than v0.5.0 say more: see [drawings that are cut short](IMPORTING.md#drawings-that-are-cut-short) and
[outlines drawn twice](IMPORTING.md#outlines-drawn-twice-and-lines-inside-the-edge).

- **A wrong unit in the header.** `inch-marked-mm.dxf` (the inch drawing with its `$INSUNITS` changed from inches to
  millimetres) imported with no warning, as `3.15 × 1.969 mm`, `2.362 × 1.575 mm` and
  `2.756 × 2.756 mm`. The report's `declared: true` only says the header named a unit. From the version after v0.5.0,
  `--scale 25.4` puts it right.
- **The wrong layer.** Choosing `--layers NOTES` on `plates-hidden-layers.dxf` imported the 200 × 120 mm frame with exit
  code 0. The warnings say the hidden layers were left out; nothing says the frame isn't the part you wanted.
- **A near-duplicate.** The second outline drawn again and moved 0.02 mm along one axis was not counted as a duplicate:
  the import stopped with two open contours (`open path from (100.020000, 40.000000) to (100.020000, 0.000000)` and one more), with no library written. Moved 0.02 mm
  along both axes, it imported with exit code 0, no warnings, and 4 parts instead of 3: `60 × 40 mm` twice, one on
  top of the other (versions newer than v0.5.0 name the two parts). Moved 0.004 mm along both axes there were still 3 parts, but the second had 1 hole and an
  area of 0.8 mm², and the only warning was `outline touches itself` (newer versions count the outline once, and say so).
- **A hole drawn twice in different ways.** `hole-circle-and-arcs.dxf` (the hole's circle and the same circle drawn again as two
  arcs) imported with exit code 0 as `80 × 50 mm` with 0 holes and area 4,000 mm²
  (the plate with its hole is 3,686.05 mm²), nothing counted as a duplicate, and one warning, `CUT:LWPOLYLINE: outline touches itself (for example relief loops); the nesting outline closes gaps under 0.010 mm, exports keep the exact curves`.
  The exported sheet's SVG traced the hole's circle twice. With the two arcs alone and no circle it imported correctly.
  Versions newer than v0.5.0 count such a hole once, and say so.

What the report says nothing about, and this page did not try: missing parts, wrong quantities, mixed materials, hole
sizes and fits, and cutting allowances (kerf, leads). Nestbolt does not certify that a part fits or is safe to cut. Compare the part count, the holes and the areas with the
drawing: in three of the cases above the count alone looked right (the wrong unit, the 0.004 mm copy and the hole drawn twice).

Nothing here was compared with another tool, and the hosted browser app was not run. Each drawing is small and was made
for this; a vendor's file can hold entities these do not.
