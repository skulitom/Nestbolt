# Skeleton cuts

*After v0.7.0.* What is left of a full sheet hangs together as one grid, the skeleton. It is heavy and hard to lift off the
machine. Skeleton cuts divide it: straight lines at even distances across the whole sheet that run only through the scrap between
the parts. Nestbolt works them out from the finished layout. They move no part, and you can turn them on after nesting.

- **Browser app:** tick **Skeleton cuts** above the sheets, then choose the direction, the number of pieces and the distance from
  the parts. The cuts are drawn on each sheet, with the size of the pieces.
- **Command line:** `nestbolt nest … --skeleton-cuts 4`, or `nestbolt export RUN --out-dir DIR --skeleton-cuts 4
  --skeleton-direction vertical --skeleton-gap 1.1` for a layout that you have already.
- **Requests (CLI, MCP, npm):** `"skeleton_cuts": {"direction": "horizontal", "pieces": 4, "gap_mm": 0.2}`; `export_layout` takes
  it too.

`direction` is that of the cuts, on the sheet as the app draws it: width from left to right, height upwards. A sheet of
1500 × 6000 mm in 4 pieces gets three horizontal cuts at 1500, 3000 and 4500 mm, or three vertical ones at 375, 750 and 1125 mm.
`pieces` is 2 to 50. Every part that a line meets divides it, so three lines are often twenty cuts or more, each with its own pierce.

## The distance from the parts

`gap_mm` has to suit the width of your cut, the kerf. **Three quarters of it is right**, and Nestbolt takes that by itself when the
request names a kerf for [lead-ins](LEAD_INS.md) or [common lines](COMMON_LINES.md). Otherwise it takes 0.2 mm, which suits a cut 0.2 to
0.4 mm wide.

| Distance | What happens |
| --- | --- |
| less than half of your kerf | The end of the cut burns into the part. Nestbolt never goes below half of a kerf that it knows. |
| about three quarters | The cut meets the slot round the part, and the skeleton falls apart. |
| 1.5 times and more | A thin neck stays at every part, and the skeleton stays in one piece. With a known kerf, Nestbolt says so. |

For a plasma cut 1.5 mm wide, enter 1.1 mm. The app, the command line and the MCP server say for which width a distance is right.

## Where the cuts run

- They end before the outer outline of each part and before a defect. Nothing is cut inside a part's window: that scrap falls out
  by itself. A defect in the way leaves the skeleton joined at that place, and Nestbolt names the sheet.
- Lead-ins don't stop them. A lead lies in the scrap, and its slot would otherwise hold the skeleton together.
- With an [offcut line](OFFCUT_LINE.md), only the used side is divided. The cuts end on that line, and the offcut stays whole.
- A remnant with an outline of its own gets none. A rectangle, as a straight offcut line leaves it, is a sheet like any other.

## What is left of the sheet

Without an offcut line, nothing: the grid and the free end of the sheet are cut up. So Nestbolt then shows no offcut, `offcut` writes no
file for that sheet (`cut_up` in its report names it), and a [quote](AGENT_INTERFACE.md) credits none. To keep the free end, turn on
the offcut line as well: what it cuts off is then the only piece that is shown, saved and credited.

Sheets that you marked as cut keep their cuts in the view and in the price.

## In the files

The cuts are on a layer of their own, **SKELETON**, in the SVG and DXF files (LightBurn C09, `#0000a0`, DXF colour 172), as open lines.
Everything else in the files stays as it is without them.

- **Cut them after the parts and before OFFCUT.** A part would move with the piece of skeleton round it.
- Turn kerf compensation off for them.
- The cut length and the pierces of a quote count them.

A LightBurn project is written as `.lbrn2` with its own layers: draw the cuts in LightBurn. Only the cutting SVG and DXF files that
come with lead-ins can have them.

## The check

Before a file is written, every cut is compared with the outlines of the placed parts, the defects and the offcut by the independent
geometry kernel. A cut that comes nearer than the distance, by more than 0.01 mm, stops the export.
