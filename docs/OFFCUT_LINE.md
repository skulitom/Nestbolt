# Offcut line

*After v0.7.0.* When the parts fill only a part of a sheet, one more cut can separate the rest, so that it goes back on
the shelf without the skeleton hanging on it; [skeleton cuts](SKELETON_CUTS.md) divide that skeleton. Nestbolt works that cut out from the finished layout. It moves no part,
and you can turn it on after nesting.

- **Browser app:** tick **Offcut line** above the sheets, then choose the shape and the distance from the parts. The
  line is drawn on each sheet, with the size of what it cuts off.
- **Command line:** `nestbolt nest … --offcut-line straight`, or `nestbolt export RUN --out-dir DIR --offcut-line
  stepped --offcut-gap 10` for a layout that you have already.
- **Requests (CLI, MCP, npm):** `"offcut_line": {"shape": "straight", "gap_mm": 5}`; `export_layout` takes it too.

| Shape | The cut |
| --- | --- |
| `straight` (default) | One straight cut across the sheet, so that the offcut is a rectangle. Of the four sides, it takes the one with the largest offcut. |
| `stepped` | Follows the last parts in steps across the sheet's width, below them if more is free there. The offcut is larger, and has corners. Where the parts allow it, steps lower or narrower than 50 mm are left out, and so are gaps between parts narrower than an eighth of the sheet. |

`gap_mm` (default 5) is the distance from the parts, their [lead-ins](LEAD_INS.md) and any defect that the line would
cross, measured to the box around each of them. It is never less than the part spacing, or the kerf that you gave for lead-ins,
common lines or [skeleton cuts](SKELETON_CUTS.md). The line itself is drawn without compensation: half of your kerf comes off each side.

## In the files

The line is on a layer of its own, **OFFCUT**, in the SVG and DXF files (LightBurn C10, `#a00000`, DXF colour 12). It runs
from one sheet edge exactly to another. Everything else in the files stays as it is without the line.

- **Cut it last.** Give OFFCUT its place after CUT in your cutting software: once the sheet is separated, it can move.
- It is an open line, in one piece. Turn kerf compensation off for it.
- **Offcut SVG** and **Offcut DXF** then hold what the line cuts off, stepped or straight, on layer SHEET for the next job.
  Take half of your kerf off if that matters to you.
- The cut length and the pierces of a [quote](AGENT_INTERFACE.md) count the line. Its offcut and the credit are those of the piece behind
  the line, and so are the utilisation and the last line of a nest. `offcut --mode exact` gives that piece as well.
- `nestbolt offcut` and `nestbolt quote`, and the MCP server's `export_offcut` and `quote_layout`, use the line that the run was
  nested with. If you added or changed it in `export`, give them the same option.

## No line

A sheet gets no line, and the app and the report say so, when

- no piece at least 50 mm wide and high would come off, after the distance (`too_small`);
- it is a remnant with an outline of its own (`remnant`). A rectangle, as a straight line leaves it, is a sheet like any other.

A LightBurn project is written as `.lbrn2` with its own layers: draw the line in LightBurn. Only the cutting SVG and DXF files
that come with [lead-ins](LEAD_INS.md) can have it.

The last sheet is pressed towards its lower edge while it is nested. For an offcut across the short side of a long sheet, enter
the sheet upright: 1500 wide and 6000 high, not the other way round.

## The check

Before a file is written, the finished line is compared with the outlines of the placed parts by the independent geometry
kernel: a band as wide as the distance on both sides of each cut has to be empty. A line that failed would stop the export.
