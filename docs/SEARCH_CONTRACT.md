# Repeatable search contract

The v1 MCP promise is that the same original job, engine version, seed and budget
produce the same successful layout. A seed combined with a wall-clock cutoff
does not satisfy that promise: scheduling changes how many search steps finish.

## Two timings

`nestbolt sheets` and the core search take `Timing::Wall` or `Timing::Work`.

- **Wall** (benchmarks, the CLI default): real seconds. Every tool gets the same
  60/300-second opportunity. Results depend on machine speed and scheduling and
  are never reported as repeatable. A search that has built no layout yet may run
  past a budget shorter than about five seconds, until five seconds after its start
  (`first_layout_seconds`), so that a busy computer ends a short run a little
  late instead of without a layout. With kept parts, each search gets its share
  of those five seconds, as it does of the budget; a sheet whose share of the
  budget is small gains from it at longer budgets too. Preparing a sheet is one
  step that no limit interrupts: with hundreds of detailed kept parts on it, that
  can take minutes at any budget.
- **Work** (MCP `nest`, CLI `--repeatable`): the search clock is charged with
  deterministic work counts converted to reference seconds by fixed coefficients
  (`crates/core/src/clock.rs`, version `nestbolt-work-v7`): sample evaluations,
  evaluated vertices, collision-tracker items and vertices, re-registered items,
  container builds, constructor collision checks (weighted by the square root of
  the mean outline vertex count), validated vertices and bounding-rectangle
  packing steps. The search is single-
  threaded with seeded streams, so the same inputs replay the same steps.

A work budget converts `WORK_SHARE` (0.5) of `time_budget_s` to work. The full
`time_budget_s` is the default real-time limit. If it arrives first, the search
stops at a cooperative checkpoint. It returns the best checked layout with
`repeatable: false` if one is available. Without a complete layout it can fail.
The CLI's `--time-limit`, MCP's `time_limit_s` and the Rust option `time_limit`
allow more time without changing the work. The limit must be at least the
budget. It is the search's: with lead-ins, the leads of the layout found are
checked after it, and a run that this takes past the limit says so. From v0.6.4, the same choice is available in the JavaScript
package (`timeLimitSeconds`) and browser app (**Advanced → Repeatable → Wait up to**).
The app still takes the best checked layout across workers. The winner can
change if any worker stops early, so replay requires all of them to finish.

The opt-in `quick_start` request field (CLI `--quick-start`, browser **Quick
initial layout**) tries the existing conservative rectangle packer before the
ordinary constructor. Its rectangle operations and original-geometry validation
are charged to the same clock. A valid rectangle layout is offered to the
progress callback before importing the separation model, then enters the usual
sheet search. Unsupported or unsuccessful attempts fall back to construction.
The option is off by default. It changes the search schedule and can change
material use, so retain it as part of the input when comparing or replaying runs.
The published v1 benchmark defaults and work coefficients remain unchanged.

For one copy on a single type of clear rectangular stock, a wall-clock
search from v0.6.3 can finish directly when every allowed angle is a
multiple of 90°. It checks which orientations fit inside the margins and
edge spacing and places the shortest fitting box at the bottom. The box
includes any reserved lead space. The result must pass the same geometry
checks as other layouts. If that placement fails, the ordinary search
still runs. Fill modes, parts grouped in holes, other angles and repeatable
runs follow the existing search schedule.

From v0.6.4, if the constructor's rounded collision outline
cannot fit any sheet, both timings try the rectangle packer before
returning the named part error, unless they already tried it. This needs
one clear rectangular stock size and an allowed quarter turn for each
requested part. A box that just spans the usable sheet can use the full
distance between the requested edges. The inter-part gap stays unchanged.
Only a complete layout that passes the independent check can start the
sheet search. A short wall-clock search can use its remaining first-layout
allowance for this attempt. The operation budget and work charges are the
same as for `quick_start`. See the [example and release workaround](EMBEDDING.md#when-a-part-almost-spans-the-sheet).

From v0.7.0, the wall-clock sheet search can try two ways
to fit long parts with overlapping bounding boxes on a single size
of clear rectangular stock. It can [stagger the arms of L sections](EMBEDDING.md#when-long-l-sections-can-share-a-row)
or [face two tapers toward opposite ends of the sheet](EMBEDDING.md#when-two-tapers-can-share-a-sheet).
Both use permitted half turns and share up to 3% of the search budget.
Smaller parts can fill the spaces beside or between the legs before extending
the used length. Sheet count and trailing offcut still determine the score.

When the total area of the parts in a hole-free order fits within
one sheet’s margins, the ordinary search can try these arrangements
before importing the separation model. The first preview can then
respect a one-sheet stock limit.
The packer restores individual placements and replaces the checked start
only if it saves a sheet and passes independent validation. If time runs
out, the checked start stays available. The repeatable work schedule
stays at version 7.

While a browser search runs, one worker can show a checked layout before
trying to fit smaller parts in holes. This preview has a tenth of the
wall-clock budget. The worker prepares a checked rectangle fallback and
uses the remaining preview time to try the ordinary constructor. **Quick
initial layout** offers the rectangle layout as soon as it passes validation.
Neither preview supplies the starting layout for the search that fills the
holes. Repeatable runs skip this preview.

For a browser wall-clock run placing all copies on one type of plain
rectangular stock, a complete live layout starts a timer for the remaining
engine budget plus one progress interval (0.5 s). If a worker is still
running, the browser checks the current layout against the original job
before stopping the search. An invalid, incomplete or superseded preview
cannot stop it. A better checked result from another worker wins. This
does not apply to kept or preferred stock, defects, remnants, anchors,
common lines, lead-ins or repeatable runs. Worker startup, the final check
and browser scheduling can still add time.

`placement_anchor` runs after the search and leaves its schedule, budget and
work counts unchanged. Its checks run after the budget: without lead-ins one
more final report only when a move is undone, with lead-ins at most two more.

`keep` splits the budget between searches that each follow this contract. The
kept sheets share up to half of it: half when the remaining copies could fit
their open area, otherwise a tenth to a half by the share of area they can
take, divided between the kept sheets by open area. Each kept sheet is searched
as if any number of sheets carried its kept parts, and takes the fullest sheet
of that result. If that search finds no layout, a filling search with 0.4 of
the sheet's share places what it can. The rest of the budget nests the
remaining copies on further sheets, so a run that places everything on the kept
sheets ends after about half its budget. Kept parts are keep-out areas in these
searches, as sheet defects are. The merged layout is checked against the
original job after the budget.

When a job has stock marked `use_first`, Nestbolt fills that stock after
the kept sheets and before the other stock. This step can take up to half
the remaining budget. A small leftover might normally get only a tenth.
From v0.6.3, a wall-clock search that still needs its first filling layout
can use the unused part of that half of the first-layout allowance.
For example, with an eight-second budget and the default five-second
allowance, the first pass on a small leftover can use up to 2.5 seconds.
If it needs extra time, that reduces what is left for the other stock.
At least half the remaining budget stays available for those sheets.
The ordinary improvement time, work budgets and runs with
`first_layout_seconds` set to zero keep their existing allocations.

An order that fills more than 12 sheets is not improved sheet by sheet: the search
only works on the last 12. Half of the time that is left after the first layout goes
to a smaller order instead, with the same mix on about four sheets (more when the
parts have too few copies). Its sheets, but the emptiest, are repeated, what is left
over is constructed, and the usual search then continues from that layout if it is
the better one.

The `count` of a single rectangular sheet size is held against the result of the
search, not against its first layout, which often needs a sheet or two more. A job
whose parts have more area than those sheets still fails after the first layout.

## Calibration

Version 7 keeps the coefficients of versions 5 and 6. Its layouts differ for orders
of more than 12 sheets, and for jobs with a limited number of sheets.

Version 6 keeps version 5's coefficients. It changes one route: a `fill_area`
job with one design on a rectangular stock of exactly one sheet (`count: 1`),
under the conditions listed in [scoring](SCORING.md#fill-and-strip-jobs), now
searches for as many copies as fit, so its repeatable layouts differ from
version 5. A `keep` run reaches the same route whenever one of its
`fill_area` searches has one design left and runs on a single kept sheet (a
kept sheet is one sheet, `count: 1`, with the kept parts as its defects): a
kept sheet's filling search (above), or a `fill_area` request whose only sheet
is kept. Under the same conditions those layouts can differ from version 5 too.
Every other job replays as in version 5.

Version 5 moves the engine to jagua-rs 2.0.0 and refits the six coefficients
that measure collision-engine work (sample evaluations, evaluated vertices,
tracked items and vertices, re-registered items and container builds). The same
queries take less real time on that engine, so a budget now covers more search.
The fit used 58 development jobs with separator work in 20-second wall-clock
runs on the reference machine. Predicted/real search time is 0.46 to 1.96 per
job, with a median of 0.95; the version 4 coefficients gave 0.87 to 4.61 on
this engine. A later run of the final build gave 0.38 to 2.21, with a median of
1.03. Constructor checks, validation and rectangle packing keep their
version 4 values. Layouts differ from version 4 for the same job, seed and
budget.
[Calibration runs](../benchmarks/results/jagua-2-port-20261127.md)

Version 4 charges warm-start validations and accounts for constructor checks as
they occur, at 0.5 microseconds per weighted check. The first construction can
finish before the work quota stops later passes.

Version 3 adds fitting angles for free-rotation parts that fit available stock
only between grid angles. This can change a repeatable fill layout by placing
a part that version 2 skipped. Version 3 uses the same work coefficients as
version 2.

The version 1 coefficients were fitted on 16 development jobs (20-second
wall-clock runs on the reference AMD Ryzen 9 7950X3D, one core, jagua-rs 1.1.0).
Predicted/real search time ranged from 0.72 to 1.23 per job. Detailed outlines with many interlocking contacts
(public gears) cost more per evaluated vertex than the model assumes and can
reach the real limit at short budgets. Changing a coefficient changes repeatable
results, so it requires a new `WORK_VERSION`.

## Scope and limits

- Repeatability covers placements, scores and exports on the same build and
  platform. Floating-point libraries may differ between operating systems and
  WebAssembly, so cross-platform equality is not promised.
- Wall-clock and work runs with the same seed are different searches.
- Cancellation and the hard limit always return either a checked layout or an
  explicit error; no unchecked layout escapes.

## Evidence

Repeated work-mode CLI runs gave identical layouts on fu, jakobs1 strip, sign 2,
frame inserts, box batch 500 and Shapes0 (15–20 s budgets). Two public-gear runs
were identical but flagged not repeatable because they reached the real limit.
The MCP integration test nests twice with the same seed and requires identical
layouts whenever both runs report `repeatable: true`.
