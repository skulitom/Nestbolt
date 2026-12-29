# Offline workshop trial

Can a workshop operator prepare a correct cutting ZIP from 20 separate DXFs
and a spreadsheet order in under five minutes, on the first try without help?
Run this as a dry run on an offline computer. Keep the machine disconnected.
The drawings are synthetic and the trial does not authorize a cut.

## Prepare the USB drive

Use the [browser build prerequisites](../README.md#browser-app) and run
`python scripts/build_web.py --workshop` from the repository root. Copy
`target/Nestbolt-workshop-trial.zip` to a USB drive. The ZIP contains a
preview of the offline app from this checkout, a separate timer and checker,
a **Job** folder and a **Revision** folder. It works with no server or install.

Extract the whole ZIP to a fresh folder on the workshop PC. Leave the two
HTML files side by side. Use a current desktop browser, an empty downloads
folder if possible and the same mouse and display the operator normally uses.
Do not open a customer job. If you need to test the setup first, use another
person and mark that run **Practice**.

## Observe the first attempt

1. Open **START-HERE.html**. Give the operator the mouse and let them read
   the job card. They can work in the new Nestbolt tab and return to the
   trial tab when ready. Reloading the trial tab clears the attempt.
2. Let the operator work without hints. Note the first hesitation or wrong
   turn. If they ask for help, give it if needed and record that on the
   results page. Allow them to finish even after five minutes.
3. Ask for the original cutting ZIP saved by the browser on this PC. Moving
   it through another device can change its timestamp. If they get stuck,
   **I couldn’t finish** lets them record that result.
4. If the first order matches, offer the revision in the same job. It has a
   separate timer. The original sheets count as cut for this exercise only.
   After timing, ask the operator to try turning one uncut part and undoing
   the change. Ask how they would sort the pieces.
5. Record the answers, including where the operator first slowed down.
   Choose **Save trial report** and keep `Nestbolt-trial-result.json` for
   review. Leave names, paths and customer details out of the optional
   note. A repeat attempt is practice.

The app and checker run locally. The trial keeps its state in the current tab.
The report contains a build label, the supplied sample names, counts, sheet
numbers, elapsed times, check counts and the answers. A retry preserves the
first submission’s result, including the type of problem when known. A
random trial ID links repeat saves of the same form. Each new trial gets
a different ID. Nestbolt records no submitted CAD data, original paths,
operator ID or absolute clock times. Share only the JSON report if you choose.
Remove the practice downloads from the workshop queue after the trial.

## Review returned reports

The same build creates `target/workshop-review/REVIEW-REPORTS.html`. Keep
this single file with the observer. It is separate from the operator ZIP.
Open it offline and drop in the JSON reports together or use **Choose
reports**. You can rename files to keep several with the same download name.

- Compare first-time attempts from the same kit. Each build gets its own
  results. Look for repeated first delays, wrong submissions, help needed
  and orders entered manually. Expand an individual report to compare the
  original attempt with a correction. A successful retry still misses the goal.
- Identical copies count once. If two saves of one trial disagree, both
  stay out of the counts. Expand them and **Remove** the unwanted version.
  This leaves the files on disk intact. For older reports without trial IDs
  only identical copies can be detected. Check edited copies yourself.
- The viewer checks the sample, counts, timing rules and decision for
  consistency. It cannot inspect the original ZIP, confirm who ran the
  trial or verify whether someone helped. Rejected files stay out of the
  totals. Use the original JSON if a report fails to load.
- **Save summary** exports counts by build without filenames, trial IDs,
  individual times or private notes. Printing also hides individual reports.
  Turn off browser print headers and footers to keep local paths off paper.
  **Clear all** or close the tab to clear the review.

## Interpret the result

- The clock starts when the operator chooses **Start and open Nestbolt**.
  It stops at the original local ZIP’s modification time, excluding the time
  to return to the trial and find that file. Precision depends on the local
  filesystem and browser. Earlier or future files and significant clock
  changes cannot earn a passing time. Use an observer’s stopwatch as a
  cross-check near the boundary. The trial cannot detect unsubmitted downloads.
- **Target met** requires the first submitted ZIP to match, elapsed time below
  300,000 ms and an operator reporting no help on their first run. A wrong
  submission, retry, assisted run, timeout or unfinished attempt misses the
  target. Missing reliable timing on an otherwise successful attempt gets
  **Timing unavailable**. Practice and automated runs are **Unscored**.
- The checker reads the actual millimetre DXF cut outlines, allowing translation,
  quarter turns, either traversal direction and any starting corner. It checks
  the paired SVG’s cut paths and 600 × 400 mm stock size, at least 6 mm from each edge
  (5 mm margin plus 1 mm edge spacing), and at least 1 mm between pieces.
  It checks each design independently and rejects a reused original sheet
  number in the revision.
- With a linked order the checker also verifies both CSV reports, including
  the number already cut and the per-sheet sorting quantities. Manual entry
  is recorded separately. A correct manual job is useful evidence about the
  output, but gives no evidence that the operator discovered order import.
- This checker is specific to the supplied straight-edged drawings and the
  app’s unmodified ZIP format. It does not validate arbitrary customer files,
  machine settings, toolpaths or physical cuts.

Use the first point of difficulty to choose the next improvement. Compare
separate first attempts on the same build. Keep practice and automated runs
out of the operator results. For a guided walkthrough **after** the trial,
see [From an order to a cutting list](ORDERS.md).

## Check the packaged trial on Windows

Run **Checks** manually in GitHub Actions with **Build a workshop kit**
selected. The Windows job extracts the actual ZIP and uses Edge offline to
open the order, save and reopen the project, apply the revision and review
the saved JSON. It uses automated file selection and counts as a rehearsal.
After both jobs pass, the run’s **Nestbolt-workshop** artifact contains the
tested kit and viewer for 14 days. Give the operator only the inner
`Nestbolt-workshop-trial.zip`.

To repeat locally on Windows with Edge installed, put the extracted kit in
`target/workshop` and the viewer in `target/workshop-review`. From the root
run `npm --prefix web ci`, then
`npm --prefix web test -- --config=manual/workshop.config.ts`.

## Windows file selection check for maintainers

The browser suite normally supplies the file list directly. For a separate
check of both Windows pickers, run **Checks** manually in GitHub
Actions with **Check Ctrl+A** selected. This uses the latest released HTML,
verifies its checksum, then opens it in Edge with the page offline.
Select **Build a workshop kit** in the same run to repeat both checks
on the exact `Nestbolt.html` extracted from that kit. The separate Windows
jobs log the hash of each HTML file. These checks use the native dialogs
on disposable test desktops and still count as automated rehearsals.

- **Choose files** selects 24 synthetic DXFs with Ctrl+A in the Open
  dialog and checks the selected count against the names in Parts.
- **Open DXF folder** selects a generated folder with those drawings, an
  order CSV and an older drawing in a backup subfolder. All 24 top-level
  drawings must start checked and the order must match.

Both tests nest the job, drag one L-shaped bracket and rotate it 90°.
They compare the exported DXFs to verify that the other 23 cuts stayed in place.
On `main`, the folder test also saves that edited sheet beside a backup
subfolder containing an older file of the same name. It uses **Check sheet
files** and the Windows folder picker to verify the top-level DXF.
No user drawings or physical USB drive are involved.

On a dedicated Windows test desktop, the same check accepts a local build
with `npm --prefix web test -- --config=manual --workers=1` after
`npm --prefix web ci` and `python scripts/build_web.py --offline`. This uses
the English dialog shortcuts. Leave the keyboard and mouse alone while the
test has focus. Operators need only the HTML file.
