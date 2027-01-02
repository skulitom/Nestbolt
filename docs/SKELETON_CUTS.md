# Skeleton cuts

*After v0.7.0.* What is left of a full sheet hangs together as one grid, the skeleton. It is heavy and hard to lift off the
machine. Skeleton cuts divide it: straight lines at even distances across the whole sheet that run only through the scrap between
the parts. Nestbolt works them out from the finished layout. They move no part, and you can turn them on after nesting.

- **Browser app:** tick **Skeleton cuts** above the sheets, then choose the direction, the number of pieces and the width of your
  cut. The cuts are drawn on each sheet, with the size of the pieces. The [offcut line](OFFCUT_LINE.md) is switched on with them, so that the
  unused part of a sheet stays whole. Untick it if the whole sheet is scrap.
- **Command line:** `nestbolt nest … --skeleton-cuts 4 --skeleton-kerf 1.5`, or `nestbolt export RUN --out-dir DIR
  --skeleton-cuts 4 --skeleton-direction vertical` for a layout that you have already.
- **Requests (CLI, MCP, npm):** `"skeleton_cuts": {"direction": "horizontal", "pieces": 4, "kerf_mm": 1.5}`; `export_layout` takes
  it too.

`direction` is that of the cuts, on the sheet as the app draws it: width from left to right, height upwards. A sheet of
1500 × 6000 mm in 4 pieces gets three horizontal cuts at 1500, 3000 and 4500 mm, or three vertical ones at 375, 750 and 1125 mm.
`pieces` is 2 to 50. Every part that a line meets divides it, so three lines are often twenty cuts or more, each with its own pierce.

## The width of your cut

`kerf_mm`, from 0.05 to 20, decides how near to a part a cut ends: at **three quarters of the kerf**. There it meets the slot round the part,
so that the scrap falls apart, and it does not touch the part. That holds for machines that cut beside the outline and for those that cut on it.

| Your real cut, against the `kerf_mm` that you gave | What happens |
| --- | --- |
| more than 1.5 times as wide | The cuts burn into the parts. |
| from 0.75 to 1.5 times as wide | Right. |
| much narrower | A thin neck stays at every part, and the scrap stays in one piece. |

Without `kerf_mm`, Nestbolt takes the kerf of [lead-ins](LEAD_INS.md) or [common lines](COMMON_LINES.md) in the same job, and otherwise 0.3 mm:
right for a cut from 0.23 to 0.45 mm wide. `export`, `offcut` and `quote` keep what the run was nested with and change only what you give them. **Plasma and flame cut wider than that, so give their kerf.** The check below can't see a wrong one.

## Where the cuts run

- They end before the outer outline of each part and before a defect, at that distance. Nothing is cut inside a part's window: that scrap falls out
  by itself. A defect in the way leaves the scrap joined at that place, and Nestbolt names the sheet.
- Where two parts stand nearer together than 1.5 times the kerf, or a part nearer to the sheet's edge than three quarters of it, there is
  no room for a cut. A machine that cuts beside the outline needs none there: the parts' own cuts take that scrap away. One that cuts on
  the line leaves a thin neck, so give the parts more space.
- Lead-ins don't stop them. A lead lies in the scrap, and its slot would otherwise hold the scrap together.
- With an [offcut line](OFFCUT_LINE.md), only the used side is divided. The cuts end on that line, and the offcut stays whole.
- A remnant with an outline of its own gets none. A rectangle, as a straight offcut line leaves it, is a sheet like any other.

## What is left of the sheet

Without an offcut line, Nestbolt counts nothing as left: the lines run across the whole sheet, its free end included. It then shows no
offcut, `offcut` writes no file for that sheet (`cut_up` in its report names it), and a [quote](AGENT_INTERFACE.md) credits none, also
where no line happens to meet the free end. To keep the free end, turn on
the offcut line as well: what it cuts off is then the only piece that is shown, saved and credited.

Sheets that you marked as cut keep their cuts in the view and in the price.

## In the files

The cuts are on a layer of their own, **SKELETON**, in the SVG and DXF files (LightBurn C09, `#0000a0`, DXF colour 172), as open lines.
Everything else in the files stays as it is without them.

- **Cut them after the parts and before OFFCUT.** A part would move with the piece of scrap round it.
- Turn kerf compensation off for them.
- The cut length and the pierces of a quote count them.

A LightBurn project is written as `.lbrn2` with its own layers: draw the cuts in LightBurn. Only the cutting SVG and DXF files that
come with lead-ins can have them.

## The check

Before a file is written, every cut is compared with the outlines of the placed parts, the defects and the offcut by the independent
geometry kernel. A cut that comes nearer than the distance, by more than 0.01 mm, stops the export.
