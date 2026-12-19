# "As many as fit": the count search on by default (2026-12-19)

**What was compared.** `fill_area` with one design on a stock of exactly one sheet, the case the count search
takes, on main and on this change. The jobs are the six ornament designs of the
[ornaments example](../../web/public/nesting-examples/nest-christmas-ornaments-on-one-sheet/) (`examples/ornaments.svg`;
each `fill-<design>-request.json`: quantity 40, one 304.8 × 304.8 mm sheet). They are development jobs, not held-out
ones, and nothing was tuned on them for this change.

**How.** `nestbolt nest --library library.json --request fill-<design>-request.json --seconds 60 --repeatable --seed <s>`
for seeds 0, 1 and 2, one nest at a time, on the reference PC (AMD Ryzen 9 7950X3D, Windows 11). Main's rows are
build `2529da55`, whose `fill_area` equals main `b229bcc0` (there the count search is off by default; byte-identical
layouts on 6 of 6 designs, 18 Dec). The change is [pull request 100](https://github.com/skulitom/Nestbolt/pull/100)'s code on `b229bcc0`, built before
its last test and comment edits, which change no production code. "Rising count" is
a person's workaround today: main's all-parts mode with unlimited sheets, 60 seconds, seed 0, the quantity raised by
one from two below the example's published best until a count needs a second sheet (17 Dec, `2529da55`); its
number is the largest count on one sheet, its seconds the sum of the runs to it. Every row is in
[fill-count-20261219.json](fill-count-20261219.json).

| Design | main `fill_area`, seeds 0/1/2 | this change, seeds 0/1/2 | this change, wall s | rising count (total wall s) |
| --- | --- | --- | --- | --- |
| bauble | 17 / 17 / 16 | 18 / 18 / 18 | 16 / 19 / 15 | 18 (76) |
| star | 20 / 21 / 21 | 23 / 23 / 23 | 33 / 32 / 46 | 23 (108) |
| tree | 24 / 25 / 25 | 26 / 26 / 26 | 44 / 48 / 50 | 26 (153) |
| bell | 20 / 20 / 20 | 21 / 21 / 21 | 43 / 49 / 41 | 21 (120) |
| snowflake | 18 / 17 / 18 | 20 / 19 / 19 | 37 / 32 / 38 | 19 (234) |
| stocking | 22 / 22 / 22 | 25 / 25 / 25 | 17 / 18 / 20 | 25 (97) |

**Result.** On 18 of 18 runs the change placed at least main's `fill_area` (more on 18 of 18, by 1 to 3 copies) and
at least the rising count's best (one more on snowflake seed 0), every layout valid on one sheet and reported
`repeatable: true`, in 15 to 50 seconds of a 60-second budget against 76 to 234 seconds for the rising count. The
search uses its whole work budget, so on a slower computer these runs may need a larger real-time limit to stay
repeatable.

**Other jobs.** The example's eight all-parts requests (`all-*-request.json`, `mixed-18`, `mixed-24`) at 20
seconds, seed 0, repeatable, gave byte-identical layouts on main and on the change (8 of 8, all valid).

**Not measured.** Other designs, sheet sizes, shaped stock, budgets other than 60 seconds, wall-clock (not
repeatable) runs, other computers, and the browser's WebAssembly build.
