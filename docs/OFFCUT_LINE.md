# Offcut line

*After v0.7.0.* When the parts fill only a part of a sheet, one more cut can separate the rest, so that it goes back on
the shelf without the skeleton hanging on it. Nestbolt works that cut out from the finished layout. It moves no part,
and you can turn it on after nesting.

- **Browser app:** tick **Offcut line** above the sheets, then choose the shape and the distance from the parts. The
  line is drawn on each sheet, with the size of what it cuts off.
- **Command line:** `nestbolt nest … --offcut-line straight`, or `nestbolt export RUN --out-dir DIR --offcut-line
  stepped --offcut-gap 10` for a layout that you have already.
- **Requests (CLI, MCP, npm):** `"offcut_line": {"shape": "straight", "gap_mm": 5}`; `export_layout` takes it too.

| Shape | The cut |
| --- | --- |
| `straight` (default) | One straight cut across the sheet, so that the offcut is a rectangle. Of the four sides, it takes the one with the largest offcut. |
| `stepped` | Follows the last parts in steps across the sheet's width. The offcut is larger, and has corners. Steps lower or narrower than 50 mm are left out, and so are gaps between parts narrower than an eighth of the sheet. |

`gap_mm` (default 5) is the distance from the parts, their [lead-ins](LEAD_INS.md) and any defect that the line would
cross, measured to the box around each of them. It is never less than the part spacing. The line itself is drawn
without compensation: half of your kerf comes off each side.

## In the files

The line is on a layer of its own, **OFFCUT**, in the SVG and DXF files (LightBurn C10, `#a00000`, DXF colour 12). It runs
from one sheet edge exactly to another. Everything else in the files stays as it is without the line.

- **Cut it last.** Give OFFCUT its place after CUT in your cutting software: once the sheet is separated, it can move.
- It is an open line. Turn kerf compensation off for it.
- **Offcut SVG** and **Offcut DXF** (`nestbolt offcut`, `export_offcut`) then hold what the line cuts off, stepped or
  straight, on layer SHEET for the next job. Take half of your kerf off if that matters to you.
- The cut length and the pierces of a [quote](AGENT_INTERFACE.md) count the line.

## No line

A sheet gets no line, and the app and the report say so, when

- less than 50 mm of it is left on every side (`too_small`);
- it is a remnant with an outline of its own (`remnant`).

A LightBurn project is written as `.lbrn2` with its own layers: draw the line in LightBurn. Only the cutting SVG and DXF files
that come with [lead-ins](LEAD_INS.md) can have it.

The last sheet is pressed towards its lower edge while it is nested. For an offcut across the short side of a long sheet, enter
the sheet upright: 1500 wide and 6000 high, not the other way round.

## The check

Before a file is written, the finished line is compared with the original outlines of the parts by the independent geometry
kernel: a band as wide as the distance on both sides of each cut has to be empty. A line that failed would stop the export.
