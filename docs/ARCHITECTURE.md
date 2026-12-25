# Architecture notes

The decisions in [PLAN.md](PLAN.md) control product scope. This file records the
implementation boundaries and issues found while setting up the repository.

## Shared engine, separate boundaries

`core` owns import/geometry and will own the problem model and search. `cli` handles
files and batch operation. `wasm` calls the same core from a dedicated Worker.
`mcp` handles native stdio and will call the same core for its seven tools. No GUI,
filesystem or MCP dependency belongs in the browser-compatible core.

Current inspection deliberately uses serial item/container imports. jagua-rs's BPP
instance helper uses Rayon internally; invoking it blindly in an unthreaded Worker
would complicate the no-SharedArrayBuffer baseline. A compile check is not yet a
browser runtime or responsiveness test. Browser Worker portfolio scheduling is M4.

Pin jagua-rs to crates.io 1.1.0, with `bpp` and `spp`; do not modify dependency files.
Original curves and f64 source geometry will need a separate representation from
the engine's f32 collision polygons to meet the 0.01 mm export fidelity gate.
Upstream BPP JSON is an inspection/interchange format, not our final project format.
It permits unrelated metadata and does not encode all planned Nestbolt constraints.

## Resolve before acceptance benchmarking

**Mixed sheet sizes:** [SCORING.md](SCORING.md) defines the area-normalised extension
and last-sheet choice, preserving the exact stated metric for equal rectangular
stock. The independent job validator implements it. Search still prioritises the
fewest sheets; G2 still measures material rather than sheet count alone.

**Determinism:** [SEARCH_CONTRACT.md](SEARCH_CONTRACT.md) separates repeatable work
quotas from explicit wall-clock benchmark mode. Hard timeouts cannot masquerade
as completed repeatable results. Calibration, implementation and repeated-run
acceptance tests remain M2/M4 work. The first constructor uses a fixed sample
quota and an explicit integer random stream; repeated native trials match exactly.
Repacking uses fixed passes and seeds; the versioned time-to-work mapping is pending.

## First M2 constructor

`core::construct` now uses unmodified jagua collision trees to place parts on
fixed and mixed sheets with stock limits. Single-component holes are reserved;
multipart pieces use one f64 convex hull before conversion to a collision proxy.
Every output refers back to the original part and one rigid transform. Exact
allowed f64 angles are retained on export instead of round-tripping f32 trig.

Remnant islands share a physical sheet identity and stock count, each with its own
collision region. Defects and margins are blocking zones. The first pass keeps the
part gap plus a scale-dependent rounding guard between a part and every collision
boundary, or the larger of the edge and part gaps when a stock has defects or a
remnant outline. A rectangular sheet's walls, its margin zones and the search
bounds lie outside the sheet's and margins' edges by that kept gap less the edge
gap (inside them when the edge gap is the larger), so parts keep the edge gap
(plus the guard) from the usable sheet edges and the part gap from each other. A
sheet size whose walls leave it no room this way takes no parts. With equal gaps
nothing moves. Defects and remnant outlines stay in place and keep the larger gap,
so the pass can be more restrictive than requested there.
Apart from parts that fit no stock at any allowed angle (below), it does not
claim infeasibility after failing to place a part.
Search must later recover those lost options and reduce sheet usage.

Free rotation starts from a grid of `free_rotations` angles, the four quarter turns
by default. A free part whose collision outline fits no stock region at a grid
angle (the bounding-box test placement search makes first) also gets up to four
angles from a 0.1-degree scan: the middle of the widest runs of angles at which it
fits, so each keeps room on both sides in f32. When no step fits, the scan bisects
between steps: the bounding box's overhang changes by at most twice the outline's
radius per radian, so a gap whose ends overhang by more than that (plus f32
rounding) is ruled out, and the middle of each fitting range found is used.
Parts that fit at a grid angle of the job keep exactly the grid, and so their
layouts and work counts; the sheet search's single-size warm starts use the grid
only, since a part that fits another size at a grid angle must not get the scan.
A part that fits at no allowed angle cannot be placed by any budget.
`PreparedJob::ensure_parts_fit` names it, a free part only when the scan rules out
every angle: a fit closer than f32 can tell is left to the search. A request names
all such parts before it searches, and `allow_missing` nests the others. For all-parts
jobs the sheet search fails with that message before its warm start, and `nestbolt
construct` and `nestbolt improve` after their passes, instead of asking for more
time. Fill modes leave such parts out. The test uses the constructor's search
bounds, so a part needs the edge gap, not the part gap, from the usable sheet
edges. It ignores defects and remnant outlines inside a region's bounds, so a
part that passes may still not fit.

Constructor v2 anchors candidates to actual inset sheet/margin bounds, not the
square quadtree root. It compensates jagua's 0.1-radian inscribed offset joins by
dividing the requested guarded separation by cos(0.05), and nudges contact
candidates by the scale-dependent rounding guard. A narrow-sheet regression with
zero random samples and an exact-angle clearance regression cover these cases.

Constructor v3 first tests an interior-circle surrogate before full polygons;
all 30 retained maker layouts are exactly equal to v2, with cheaper rejection.
`core::optimize` reuses prepared geometry, changes part order deterministically,
and periodically attempts one fewer sheet. Independent validation accepts an
improvement only if it beats the incumbent under the declared all/fill objective.
Incomplete capped trials have no score. Progress reports every completed pass.
`optimize_controlled` shares a deterministic collision-query allowance across
passes and accepts an external cancellation/deadline callback. Checkpoints occur
between imports, parts, orientations and refinement steps, and every 64 collision
queries. An interrupted trial is discarded; the last independently checked
incumbent survives. Interruption before the initial construction completes is a
typed error. Individual geometry operations and validation are not preempted.
The CLI exposes `--max-checks` and `--timeout-ms`; the versioned time-to-work
calibration and browser/MCP cancellation wiring remain to be built.

The optional refinement stage makes bounded translations from a feasible
placement, using progressively smaller steps and several downward slopes. It
keeps the exact rotation/reflection and reconstructs each source translation from
the actual f32 displacement, avoiding accumulated proxy/source drift. Repacking
first compares this refined construction against the original incumbent with the
same order and seed, then compares a contact-candidate construction. Contact
candidates align bounding corners and sampled convex/concave vertices of the
inflated outlines; every candidate still passes the collision tree. A separate
random stream preserves the ordinary placement quota, and cached anchors bound
the cost for large contours. Later passes alternate translation/contact search
with other orders and attempts at one fewer sheet. Orders alternate between
whole part types and individual copies; a complete unique `(part, copy)`
permutation prevents duplicates or missing quantities. Both choices use fixed
integer shuffles and are recorded in per-pass progress.
Failed/incomplete trials are recorded without a score.

The first repair stage rebuilds occupied collision trees from a valid incumbent,
then tries to remove a lightly loaded physical sheet. It preserves original
transforms on the other sheets and inserts donor parts into their gaps. Up to
eight one-item displacement trials per blocked insertion can move an obstacle
and find room for both parts. Failed trials restore the complete affected region,
including collision data, bounding boxes and contact anchors. It opens no stock,
preserves copy identities, and independently validates the resulting original
geometry. Incomplete trials remain unscored. If these attempts fail, a second
bounded list collects the actual one or two movable blockers at candidate
positions. Static boundaries and defects are never candidates for displacement.
It reinserts larger victims first and restores every changed receiver region if
any reinsertion fails. Stable blocker ordering and cost ties preserve repeatability.
The same collision scan keeps separate candidate lists: ejections rank by blocker
count/area, while separation ranks by total overlap penalty. One list cannot
displace the other's choices. Hazard keys are indexed once per receiver and
restored to source order before scoring. If ejection fails, up to two trials
insert the donor part with at most eight initial blockers and separate the group
by translation. Each trial has a local
20,000-query cap plus the caller's shared work/cancellation limit. Jagua detects
collisions; an MIT-licensed Sparrow pole-overlap proxy ranks moves. Persistent
pairs gain weight at local minima. Angles, reflections, stock boundaries and
defects stay fixed. Only a completely separated group survives; failure or
interruption restores the receiver snapshot. The final original-geometry check
still decides acceptance. Rotation improvement remains future search work.

The separate compaction stage restores a valid layout into the collision trees,
then makes bounded bottom-up sweeps. Translation-only sweeps preserve each exact
source angle and reflection. Optional relocation removes one item, rebuilds its
other-item contacts, searches permitted orientations/positions and reinserts it.
A relocation must lower placement cost without raising its proxy's top edge.
Candidates outside those bounds skip collision checks while preserving random
stream consumption. The independent material metric also guards final acceptance;
a regression restores the original layout.
Physical sheets, stock identities, original copy selection and source ordering
remain intact. The source is immutable on interruption, and the complete trial
passes the independent checker. Trials show modest gains but expensive searches
on some large jobs; automatic scheduling inside repacking remains pending.

For this bootstrap, core consumes the polygon contract from the validator crate.
The checker is called for source preflight and final acceptance, never to choose
placements. Search intersections stay in jagua; final intersections stay in
Clipper2. Extract shared data types when introducing the public curve/project
model. No upstream dependency was modified and no Deepnest code was copied.

**Independent validation:** jagua-rs 2.0.0 itself depends on `geo`. Choosing `geo`
again does not automatically create an independent validator. Keep separate source
geometry, transforms and intersection/offset code paths. The new `validator` crate
uses Clipper2 1.2.0 independently, with a working historical strip adapter. See
[VALIDATION.md](VALIDATION.md) for verified scope, precision and remaining M1 work.
Never score from solver density alone.

**Area lower bounds:** `estimate_sheets` must label lower bounds as necessary, not
sufficient, conditions. Grain, spacing, holes, defects, stock mix and oversized parts
can make a job infeasible despite enough total area. Avoid representing an estimate
as a successful layout.

## The job in the browser app

`web/src/job.ts` lists what a job is, in two interfaces: `BoardState`, what each board has of its own, and `Job`. The
history, the boards and saved projects follow from them, so whatever a person changes belongs there and not in a
`useState` of the page. A new field is part of every Undo step at once, and `projectOf` does not compile until the field
is saved or left out by name.

- The page changes the job only through `change(job => next)`. One call is one step (`history.ts` keeps the last 100);
  calls with the same `by` object, and the keys typed in one visit to a box, are one step together. Values are
  replaced, never changed in place, because the steps refer to them.
- A layout stays only as long as the request and the drawings are the ones it was made for. `withLayout` sets it aside
  after any other change, and brings an earlier one back when the job asks for the same again.
- A layout changed by hand counts as invalid until the validator has answered, and its answer goes to every step that
  has this layout.

`app.tsx` only puts the page together. `use-app.ts` holds what all of it shares: the job and the ways to change it, the
unit, what is going on, and what a part is called. One hook beside it holds each kind of work, and one file each part of
the page:

| Work | Part of the page |
|---|---|
| `use-projects.ts`: New, Open and Save, and keeping the project without them | `header.tsx` with `open-panel.tsx`, `news-line.tsx` |
| `use-drawings.ts`, `use-lists.ts`, `use-examples.ts`: files, parts lists and examples | `parts-section.tsx` with `drop-box.tsx`, `boards-bar.tsx`, `import-questions.tsx`, `parts-table.tsx`, `import-options.tsx`; `list-dialog.tsx` |
| `sheet-sizes.ts`: what a new job begins with, and how sheet sizes come and go; `sheet-outline.ts`: the outline of a leftover from a drawing; `rolls.ts`: sheets that are as long as the parts need; `sheet-rest.ts`: what is left of a sheet, for this job; `use-shelf.ts` with `shelf.ts`: the leftovers kept for others | `sheets-section.tsx` with `sheet-settings.tsx`, `sheet-questions.tsx`, `sheet-picture.tsx`, `photo-dialog.tsx` and `shelf-panel.tsx`; `settings-section.tsx` with `cutting-options.tsx` |
| `use-search.ts`: starting and stopping a search | `run-bar.tsx` with `failure-box.tsx` |
| `use-editing.ts`: moving parts by hand, and the check after it | `result-panel.tsx` with `before-result.tsx`, `edit-actions.tsx`, `result-headline.tsx`, `cutting-reports.tsx`, `download-row.tsx`, `quote-panel.tsx`, `result-sheets.tsx`, `unused-sheets.tsx`, `sheet-leftover.tsx`; `sheet-figure.tsx` and `preview.tsx` for each sheet |

What `use-drawings.ts` and `use-lists.ts` decide is in files that know nothing of the page, so tests can call them:
`drawings.ts` says what a drawing that was read changes, on every board that has it; `parts-list.ts` what a list changes,
and `drafts.ts` which list a file is, among those in the project and those that are not used yet. Lists that are not used
are not part of the job: `use-lists.ts` keeps them by the job's id, so Undo after **New** has them back.

The window "Outline from a photo" (`photo-dialog.tsx`, with `photo-stage.tsx` for the picture and `photo-steps.tsx` for what
stands beside it) has a state and an Undo of its own, `Work` in `photo-work.ts`: nothing of it belongs to the job until
**Use this outline**, which is one `change`. `photo-geometry.ts`, from corners to millimetres and how far off they can
be, and `photo-edge.ts`, from pixels to lines, know nothing of the page, so that they are tested alone.

A project is in the browser in two ways. **Saved** projects are in the database `nestbolt` (`storage.ts`) under their
name, in the form of `Project`, which the project ZIP has too. What nobody saved is in `nestbolt-recent` (`recent.ts`) under
the job's `id`: the whole `Job` of each open tab and the ten newest others, with the drawings apart, because they are
large and seldom change. `project-state.ts` says how the two compare and has no part of the browser in it.

- `use-projects.ts` writes the job down at a change, and at most every 0.8 s while more follow. Do not leave it to
  `pagehide`: Chromium drops a write that begins there when none came in the half minute before. What is still on its
  way when the page closes also goes into localStorage, which takes it at once, and the next page moves it.
- A tab remembers its project's id in sessionStorage and holds a Web Lock on it (`tab.ts`). So a reload finds its own
  project, a new tab offers only what no other has open, and a duplicated tab goes on with a copy.
- What is said of the project as a whole goes through `say` to the line under the header (`news-line.tsx`): news, a
  question or a problem. The next change takes it away.

What a part and a sheet are called comes from few places, so that the table, the sheets, the files and the printed pages
say the same:

- The engine gives every part its number and its name (`part_names`, asked by `use-names.ts`). Write a part as
  `label(id)`, "3 Side panel", or as `nameOf(id)` where its number stands beside it, and send what the engine says
  through `named`, which puts names in place of ids. An id shows only in the window for parts lists, where a row can use
  it if several parts have the name. Until the engine has answered, a new part has its number alone.
- `sheets.ts` numbers and orders the sheets. `sheet-0` is only their id in the layout.
- `piece-text.ts` finds the place for number and name on a piece, `piece-texts.tsx` draws them over the sheet, a few
  milliseconds at a time. The marks between the table and the pieces (`pointing.ts`) are not in the state of the page:
  a thousand pieces would be drawn again for every row that the pointer passes.
- The job sheet and the labels are the engine's too (`job_sheet`, `part_labels`). `job-sheet.ts` says what a job sheet is
  made from, `print.ts` prints it from a hidden frame, and `use-labels.ts` keeps the choice of labels in the requests.
  Neither a name nor a label sets a layout aside: `asksTheSame` in `job.ts` leaves them out.

## MCP and distribution

The current rmcp server negotiates a real stdio connection and identifies itself
as an unfinished scaffold. It does not advertise unimplemented tools. Future tools
use file references for geometry, replies below roughly 50 KB, actionable errors,
progress/cancellation and a maximum 300-second search budget. Define the workspace
file boundary and export collision policy before adding filesystem tools.

M4 packages the native CLI/MCP binaries for Windows x64, Linux x64 and macOS arm64,
links the Windows C runtime statically, produces SHA-256 sums and validates MCPB
and MCP Registry metadata. Follow the cited Cutbolt/Inkbolt distribution work and
retain notices for anything reused. The first release and registry publish require
Artem's instruction. Pages deployment follows a tested browser build, not this scaffold.

## The app inside the command-line tool

`nestbolt app` serves the browser app to the browser of the same computer. `crates/cli/build.rs` puts it into the
program when `NESTBOLT_APP` names the folder of a built app (`web/dist`); without that the program has no app, and
building it needs no Node.

- `pack.rs` says what goes in: the page, `assets/`, `examples/` and the notices, each compressed once with gzip. A new
  folder that the app loads files from belongs there. Other pages of the website stay out, and `server.rs` leads links to
  them to the website.
- The page in the program is `<html data-program>`. `engine.ts` reads it, where words that are true on the website
  would be wrong.
- A browser keeps saved projects for each address, so the port in `app.rs`, 16378, and the name `127.0.0.1` must stay.
- A debug build also takes the app from the folder in `NESTBOLT_APP` when it runs, which the tests in
  `crates/cli/tests/app.rs` use. A release build serves only what is inside it.
- `checkApp` in `mcpb/archive.mjs` starts the program and loads the page, all it names and the examples; no release
  archive is made without that.
