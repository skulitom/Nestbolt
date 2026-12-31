# Benchmark scoring conventions

These conventions are defined before the sheet benchmark matrix or optimiser is
frozen. They preserve the plan's fewest-sheets objective and equal-stock metric,
and make the mixed-stock case measurable. `validator::job` computes scores from
original geometry and placements, not from a solver's reported utilisation.

## Complete jobs

The search objective remains lexicographic: place every required copy, minimise
the sheet count, then minimise consumed material and keep a trailing offcut.
Reports show both sheet count and material area. The headline G2 comparison uses
material, as required by the plan; a favourable sheet count alone cannot pass it.

Stock coordinates have X to the right and Y upwards. A last sheet is compressed
towards Y=0. Its used height is the largest placed-part Y plus the top margin and
edge clearance, rounded upwards to the independent checker's grid. One sheet
may be treated as the last sheet: choose the one with the largest trailing offcut
area (stable sheet-ID order breaks a tie). All other occupied sheets are charged
in full. Empty declared sheets are invalid, not free stock.

For rectangular sheets of one size, the reported `normalized_material` is exactly
`(sheets_used - 1) + last_used_height / sheet_height`, including the declared
margins/edge clearance in the used height. A regression test checks this identity.

For mixed sizes:

1. Sum the physical areas of all occupied stock outlines.
2. Subtract the trailing offcut of the chosen last sheet only.
3. Divide by the largest **available stock outline area in the job**, a fixed
   reference independent of either solver's choices.

The denominator cancels in a percentage comparison for a given job. Thus mixed
stock is compared by actual material area, without pretending that different
sheet sizes consume the same amount. Remnant area is its supplied physical
outline (including existing holes). Defects affect where parts fit but do not
discount purchased material. For a remnant, the last-sheet charge is the outline
intersected with the used-height prefix.

`trailing_offcut_area` is geometric uncut stock, not a guarantee that a particular
future part will fit it. Utilisation is original net placed-part area divided by
consumed material. Areas are mm² for physical units and squared model units for
unitless academic jobs. Only valid layouts receive metrics.

## Fill and strip jobs

Fill permits missing copies but prohibits duplicate, unknown or excess copies.
`fill_area` is scored by net placed area. `fill_priority` places parts with a
higher `priority` first and fills the space that is left with the others.
*On main after v0.7.0,* one more copy of a higher priority counts for more than
any number of copies of a lower one: layouts are compared by the copies placed at
the highest priority, then at the next, and so on, then by net placed area and
material. The report's `placed_by_priority` lists the copies placed and asked for
at each priority. In v0.7.0 and earlier, the priorities of all placed copies were
added up, so many small parts could take the place of a more important one: with
those versions, give the important parts a number larger than the priorities of
all other copies together. Without a `count`
on the sheets, parts of a low priority also go on further sheets.
Both modes still report material and utilisation; an empty fill
layout has zero area/priority/material. A validity pass alone says nothing about
the quality of that empty solution.

**As many as fit** (from v0.5.0). A `fill_area` job with one design on
a rectangular stock of exactly one sheet (`count: 1`) asks how many copies fit:
set the design's `quantity` higher than can fit; it stays a cap. From the
ordinary fill's first layout the search adds one copy at a time, keeps a count
only after the original job's independent check, and reports
`nestbolt-fill-count-v1` as its algorithm; the layout's placements are the count.
`nestbolt nest`, the MCP `nest` tool and the browser app's **Fill the sheets
(most area)** all reach it through the same core search, common-line cutting
included. In the browser app, **As many as fit** under the settings (shown with
one design) sets this request for the one sheet size: Fill the sheets, Count 1
and a quantity above what can fit. It is disabled, with the reason, in the
cases below where the ordinary fill would run (and, erring towards safety, with
locked parts or defects where curve allowances may decide). The result then reads "N copies
fit on one sheet", and a note in the count search's own words says why it kept
its last checked count if the climb stopped on an error. The ordinary fill runs instead with more sheets allowed, several
designs, a shaped stock, a sheet with defects whose edge clearance is larger
than its part clearance (each spacing plus its curve allowance), or the
common-line search bonus (`search_bonus`), except on kept sheets, which never
use the bonus. Unless it reaches the quantity or the area bound first, the
search uses its whole work budget: on the six ornament designs below, a
repeatable run of 60 seconds took 15 to 50 seconds of real time on the
reference PC, so a slower computer may need a larger real-time limit
(`--time-limit`, `time_limit_s`) to stay repeatable. On the six ornament
designs at 60 seconds (repeatable, seeds 0 to 2) it placed 1 to 3 more copies
than the ordinary fill in every run and never fewer than raising an all-parts
count by hand, in 15 to 50 seconds where that took 76 to 234
([measurements](../benchmarks/results/fill-count-20261219.md)).

Strip jobs retain strip length as their metric. The Sparrow adapter feeds the
same job validator but returns the original strip-width value for comparison.
M0's predeclared reference/method is unchanged by these sheet conventions.

The final G2 matrix, time budgets, settings and held-out split are not frozen yet.
No headline quality pass or material-reduction claim follows from these formulas.
