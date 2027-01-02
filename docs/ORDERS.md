# From an order to a cutting list

Use the [offline HTML](https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app.html)
or the [Windows app](https://github.com/skulitom/Nestbolt/releases/latest/download/nestbolt-app-windows-x64.zip).
Order import arrived in v0.6.1. Finding a copy, zooming to it and printing sorting maps
require v0.6.2 or later. Wheel zoom, **Pan** and **Check sheet files** arrived
in v0.6.3. Use v0.6.4 or later for [more time on slower computers](#repeating-a-search-on-a-slow-computer)
and [panels that nearly span the sheet](EMBEDDING.md#when-a-part-almost-spans-the-sheet).
The hosted app is updated separately. Look for **Import order** under Parts
after opening your drawings. Before updating an older copy, save your job
with **Project ZIP**. Use **Open ZIP** in the new app to continue.

For an uncoached first attempt with sample drawings, use the
[offline workshop trial](WORKSHOP_TRIAL.md) before reading this walkthrough.

## From a USB drive

Use **Choose files** to open several drawings together. In a folder of
drawings, press **Ctrl+A** on Windows to select them all.

For a folder with a mix of files, use **Open DXF folder**. Select the job
folder itself. All its DXFs start checked, and subfolders are skipped so an
older drawing in a backup folder stays out of the job. Clear any drawings you
want to leave out. **Reopen** means a file will replace an earlier import.
*On main after v0.7.0,* the window also names the SVG drawings and LightBurn
projects that it leaves out. Add the SVG drawings with **Choose files**. Open a
LightBurn project by itself, since it replaces the open job.

If the folder has one CSV or TSV and you have no pending order, tick
**Review quantities from** beside the filename. Leave it unticked to
open only the drawings. With multiple spreadsheets, a pending order or
v0.6.1, use **Order to review**. Check the source when two files have the
same name. Open the drawings, check the quantities in the preview, then
choose **Apply order**.

Some browsers call folder access “Upload”. The files stay on the computer.
If your browser has no folder picker, use **Choose files**.

For a batch, the file count starts again at each step as Nestbolt reads the
drawings, checks the layers and imports the parts. Wait for the parts list or
the order preview before switching projects or saving. Nestbolt temporarily
disables those actions so a slow USB drive cannot mix two jobs.
It also opens no file that you drop or paste meanwhile, or during a nest.
*On main after v0.7.0,* it names those files. Each name stays until you add that
file, choose **Close** or open another job.

## A first job

1. Drop your drawings and one CSV onto the page together or in either order.
   You can also copy two columns in Excel and paste them on the page. If a
   text field has focus, use **Import order → Paste order** after importing
   the drawings. For a file from Excel, save it as **CSV UTF-8** first.
2. Check every name and total in the preview. **Current** is what you have
   entered so far. **Order** is the new total. If you have already cut any
   sheets, **To cut** shows how many you still need. **Show only rows to check**
   helps find problems. Select a row number to edit that line without changing
   the original file. **Apply order** updates the whole job at once.
3. Give the project a name so its files are easy to identify. Confirm the
   imported sizes, units, layers, stock, margin and spacing. Press **Nest**.
   If you have [separate boards](IMPORTING.md#several-boards-in-one-drawing),
   nest each board.
4. Open **Counts by design** and check the order against the original customer
   request. A valid layout checks the geometry. An order check compares counts
   with the spreadsheet you supplied. Neither can tell whether that spreadsheet
   reflects what the customer meant.
5. Use **Cutting list** to print a sorting sheet or download a CSV. Use **Download
   all sheets (ZIP)** for the files and **Project ZIP** to keep the editable job.
   Check the cutting files in your machine software before starting.

**Check for missing cutouts.** A shape that crosses itself like a bow tie
can have two equal lobes. In v0.6.2 the importer can treat the outline as
empty and skip it, leaving a solid part. From v0.6.3, the importer
recognises the crossing. If the app flags a drawing or an older job reports
`degenerate contour skipped`, compare the exported outlines with the original. Correct any
missing cuts in the drawing and open it again. **Order matches** counts
copies and cannot detect a missing hole. If the corrected drawing changes
the geometry, use **Revise order** and check the changes before nesting
again, even if the quantities stayed the same.

For example, this order is for 15 pieces. The comma in the last filename is
part of its name, so the name is quoted.

```csv
filename,quantity
Plate.dxf,4
Bracket.dxf,8
"Rail, short.dxf",3
```

## When a large order runs out of time

With **Use first** on a small leftover, the first search can run out of
time before Nestbolt reaches the full sheets. From v0.6.3 the first pass can
use more of the [time reserved for leftovers](SEARCH_CONTRACT.md#two-timings).
If it still times out, increase **Time** or try one worker under **Advanced**
on a busy computer.

If the search times out before it finds a complete layout, choose **Retry
with Quick initial layout**. This keeps the order and tries fitting the
bounding rectangles of the parts first. You can also select **Advanced →
Quick initial layout** before pressing **Nest**.

From v0.6.2, a successful quick layout appears before the detailed search
starts. Choose **Stop and use this layout** to check it now, or let the
search run to see if it can save material.

For a timed order on one size of plain sheet, the browser can also check
the complete layout on screen when **Time** runs out. If it passes, you
can use it even while a longer search step would still be running. A
missing part or a failed check leaves the search running. Repeatable
runs, locked parts, fill modes and special cutting options wait for the
engine to finish.

If the quick attempt also runs out of time, increase **Time** and press
**Nest** again. Starting the engine and checking the result can add time
to the search budget. Check **Order matches** and the counts before exporting.

### Repeating a search on a slow computer

From v0.6.4, turn on **Advanced → Repeatable**. Keep the files,
settings, **Time**, **Seed** and **Workers** the same. If the search stops
early, increase **Wait up to** and run it again. For example, keep **Time**
at 5 and set **Wait up to** to 30 to allow up to 30 seconds for the same work.
Leave it blank to use **Time** as the limit.

The app can still show a checked layout if one worker ran out of time.
It warns that another run may differ. To keep the exact placement, including
any hand edits, save the **Project ZIP** and reopen it with **Open ZIP**.

## Turning a part on the sheet

Select a copy on the nested sheet. Its name, copy number and angle appear
above the sheet. **Rotate left** (R) and **Rotate right** (Shift+R) step
through the angles allowed in Parts. With **Free** rotation the buttons
turn by 15°. Hold Alt with the keyboard shortcut to turn by 1°.
If the turn causes an overlap or crosses the sheet edge, move the part or
press **Undo**. Cutting downloads wait for a valid layout.

*On main after v0.7.0,* Ctrl+Z does the same as **Undo**, also after a
button such as **Rotate left** or **Fit sheet**. While the cursor is in a
text or number field, the key takes back what you typed since the nest, and
your layout stays. If you typed after your last edit, click a part before you
press the key, or press **Undo**. Up to v0.7.0 it can change a number that you typed before
the nest and clear your layout: use the **Undo** button there.

The controls explain when a copy has a fixed angle, is locked or has
already been cut. Always leave finished sheets marked **Already cut**.

From v0.6.2, Escape stops the shortcuts and cancels a drag in progress.
Press Enter or Space to select the focused copy again.

An interrupted check shows **not checked**. **Retry check**
checks the same positions again. You can also undo the edit or save a
**Project ZIP** for repair. The affected board stays out of cutting files
and the cutting list until its layout passes. You cannot mark new sheets
on that board **Already cut** while the check is unresolved.

**Still using v0.6.1?** Click empty sheet space to finish editing. Escape
alone can leave shortcuts active. If the app reports an error while checking
an edit, stop even if the last check still says **valid**. Reopen the app,
load a copy saved before the edit and check the layout again before cutting.

<a id="finding-a-copy-on-main"></a>

## Finding a copy

After nesting, click a name in **Parts** to jump to its first unlocked copy.
If all copies are locked, this shows the first one.
For a particular copy, choose **Find part** above the sheet. Search by
filename, part name, ID or sheet. For example, enter `Bracket.dxf #2` to
find the second bracket, or `sheet-1` to see what is on that sheet. Click
a result or press Enter for a single match. Use the arrows beside **Find
part** to step through copies of that design across sheets.

### Zoom anywhere on the sheet

From v0.6.3, you can inspect any corner of a sheet before selecting a part.
Point at the detail and turn the mouse wheel, or use **+** and **−** above
the sheet. **100%** shows the whole sheet. To look around, drag empty space
or hold the middle mouse button and drag. On a crowded sheet, switch on
**Pan** and drag anywhere, even over parts. Switch **Pan** off to move a
part. Choose **Fit sheet** or press Escape to return to the whole sheet.

From v0.7.0, a list of several sheets scrolls back up with the wheel
too. While the top of the first sheet is out of view, turning the wheel up
scrolls and does not zoom. To look closer at a sheet further down, press
**+** above it: the wheel then zooms that sheet. When the first sheet is
back in view, wait half a second and the wheel zooms again.

From v0.6.4, wheel zoom and panning take the keyboard out of number
fields. A click that slips a few pixels selects a part without moving
it. Drag at least four screen pixels to start moving a part.

*On main after v0.7.0,* the wheel over a number field, such as **Width**,
scrolls the page and leaves the number alone. Up to v0.7.0, in Chrome and
Edge, move the pointer off the field before you turn the wheel, or the number
changes and your layout is cleared.

**In the v0.6.3 download**, click **+** or **Pan** after using a number
field. If **Width** still has focus, an arrow key can change the sheet size
and clear your layout. A small mouse slip when selecting a part can move
it. Use **Undo** for an unintended move. Save a **Project ZIP** to keep a
copy of your layout.

If you resize the window while zoomed in, Nestbolt keeps the same area
in view. When you nudge a selected part with the arrow keys, the view
follows it as the layout check and cut summary update.

In this sample, one large panel and 24 small tabs share a 3,000 × 1,500 mm
sheet. Point at the tabs in the lower right and turn the wheel to see
the holes. Each tab has two.

| Whole sheet | Detail under the pointer |
| --- | --- |
| ![The 24 tabs occupy a small corner of the sheet](images/sheet-zoom-fit.png) | ![Two holes in each tab at around ten times the original scale](images/sheet-zoom-detail.png) |

To centre a particular copy, select it and choose **Zoom to part**. You can
drag, turn or nudge it here. The arrows beside **Find part** bring the next
or previous copy into view at a suitable scale. With a part focused,
Escape also cancels a drag and clears the selection.

Zoom affects the view only. A cutting download still contains all the
uncut copies on the sheets you export.

The list shows only copies placed on the current board. Locked copies and
finished sheets are marked. Finding a part leaves its position, the order
quantities and the cutting checks unchanged.

## What matches

- Supply each design on the Parts list exactly once across the whole project.
  File order does not matter. A filename such as `Plate.dxf` also matches
  `plate` when there is only one possibility. A full filename takes priority
  over a shortened one. The importer accepts either slash in a path and uses
  its final filename. Text inferred from a drawing is never used as an ID.
- **Download CSV template** uses the current quantities. For a file with
  several designs, mirrored copies or conflicting names, it gives each part's
  ID instead. A `part_id` column identifies a design by its ID. Preserve its
  spelling and case. If two boards use the same ID, keep the `board` column too.
- CSV files can use commas or semicolons. Pasted cells and TSV files use tabs.
  You can omit the header for two columns in drawing, quantity order. With a
  header, use `filename` or `part_id` and `quantity` or `qty`. Other columns
  such as notes are ignored. Use at most 2 MB and 20,000 order rows.
  *On main after v0.7.0,* the preview names the columns that are not read, such as `material`, and
  Chinese headers work too, simplified or traditional: `文件名`, `图纸`, `图号` or `零件号` for the
  drawing, and `数量`, `件数`, `总数量` or `套数`, also as `数量（件）`. A Chinese header beside an English one
  for the same is not read. Of several for the drawing, one counts: a file name before a `零件ID`, that before a
  number such as `图号`, and a name such as `名称` last. Two Chinese columns of amounts, such as `数量` and `套数` or
  `每套数量`, stop the order, and so does a number of sets (`套数`, `台数`, `份数`) beside another column of numbers,
  which may be the amount for one set; numbers such as a thickness, a price, a weight or an order number are
  passed over. Keep one column with the total to cut. For separate boards, keep the template's
  `board` column.
- Quantities must be positive whole numbers. Each board can have up to 10,000
  copies in total. Keep boards separate if together they would exceed that
  limit. To leave a part out, remove it from Parts and update the
  order. A part on a locked or already-cut sheet must stay in the order.
  Resolve duplicate, missing and ambiguous rows before applying. The importer
  never adds duplicate rows together.

## Revisions and partial jobs

Keep the Project ZIP after each batch. In **Result**, mark a sheet **Already
cut** only after it has been cut. Every copy on that sheet stays in place.
If all 15 pieces above are cut and the customer needs two more brackets, use
**Revise order** and change the bracket row from 8 to **10**. Leave the other
rows at 4 and 3. Check for **17 ordered · 15 cut · 2 to cut**, nest again, then
choose **Download sheets not cut yet (ZIP)**. Use **Show only changes** in the
preview to compare a revision with the last order. Only the two additions belong
in the new cutting files.

| In the count report | What it means |
| --- | --- |
| Order | Total requested for this design, including earlier batches |
| Entered | Current quantity in Parts |
| Cut | Copies on sheets marked **Already cut** |
| To cut | Order minus Cut |
| On new sheets | Copies on validated sheets still to cut |
| Unplaced | Copies still waiting for a validated sheet |

**Locked** means a copy stays in position. It still needs cutting until you
mark its sheet cut. If the new total is below the number held, check the
locked copies and cut history. Never unmark a sheet that has really been cut
just to make the order fit.

Changing a quantity can leave the overall total the same. Nestbolt checks each
design separately and stops nesting and cutting downloads when the order
differs. **Restore order quantities** corrects a quantity-only mismatch. If a
drawing changed or a part was removed, check the drawing and any earlier cuts.
Restore the old drawing or confirm the changes in the revised order.
**Order check → Unlink order** asks for confirmation and
returns to manual quantities.

**Fill the sheets** or a board that has not yet been nested can leave some
copies unplaced. For a linked order, review the outstanding counts before
choosing **Allow partial cutting files**. The choice clears when the layout or
counts change and when the project is reopened. **Project ZIP** can still save
an unfinished or mismatched job. It omits cutting files for incomplete orders
even when you have authorised a separate partial cutting download.

## What goes to the workshop

From v0.6.3, a drawing can need attention even when **Order matches
(quantities only)** appears. Expand **Check for missing cuts** in Result or open the
cutting list. Compare the indicated drawings with the machine preview.
Open corrected drawings with **Choose files**, review any changed designs
and nest again. The warning clears when the import no longer reports the
problem. *On main after v0.7.0,* it stays when you tick or untick other
layers under **Layers and colours**. If you mean to leave out the layer that
it names, untick that layer there and choose **Apply import options**. If its
box is already empty, tick it and untick it again. A corrected drawing can
bring the first outlines to a layer. If you had chosen the cut layers by then,
the import messages say that this layer is new and is not cut: tick it and
choose **Apply import options**.

The app flags skipped crossing outlines, contours with no area, unreadable
splines, unsupported shapes, missing blocks or SVG references, and boards
using a previous revision. A drawing that failed to open in a batch stays
listed through later imports and project saves. Open a corrected copy with
the same filename or use **Leave it out** if you meant to omit it. If the
drawing previously supplied parts, the warning about those missing parts
remains. If any drawings need review, archives containing
cutting files include **CHECK-BEFORE-CUTTING.txt**. It lists the affected
drawings and files that use them, excluding sheets already marked cut.
The cutting list marks affected rows on paper, and the CSVs add a
`check_drawing` column. A warning applies to the drawing as a whole. It
cannot say which surviving part needed a missing cutout. Always check the
machine preview, including layers excluded by choice.

- **Cutting list** has one group per physical sheet with filenames, dimensions,
  outlines and quantities. Use one cutting format per sheet. With LightBurn
  lead-ins, use the cutting SVG or DXF for the new starts. Keep the editable
  LightBurn file for its original settings and artwork.
- Tick rows to count pieces as you sort them. Ticks are temporary and clear
  when you close the list. Mark **Already cut** separately to record the sheet
  in the job, then save the project again.
- From v0.6.2, turn on **Show sheet positions** in
  **Cutting list**. The small map beside a design shows every copy of it on
  that sheet. Select the map to see those copies filled in among the other
  outlines. **Print cutting list** includes visible maps. These are sorting
  guides in the same orientation as Result. They add no marks to cutting files.
- For an imported order, the sheets ZIP includes `cutting-list.csv` for the
  new sheets and `order-check.csv` for every design. Each row in
  `cutting-list.csv` counts a design on one sheet. The mirrored count is
  included in `on_sheet`. Both CSVs use UTF-8. Dimensions in CSV are in mm.
- For a manual job, **Cutting list** still works. Its counts use the quantities
  you entered and the sheets ZIP keeps its usual files.

Saved projects include the matched design references and quantities. Open a
linked project in a build with **Order check**. Older versions do not enforce
the link. See [privacy and storage](PRIVACY.md) before sharing any ZIP.

For a job split across boards, check the board names and the order totals
after opening it. In v0.6.1, a damaged board list can hide drawings and
leave them out of the next save. Keep the original and reopen an intact
copy if any board is missing.

From v0.6.2, Nestbolt checks each saved layout again when you
open a Project ZIP or a job saved in the browser. It recalculates the counts
and checks the geometry on every board without moving any parts. A layout
with an overlap opens for repair. If the board list is inconsistent or
the engine cannot read a layout, the current job stays open. From v0.6.3 this
also applies to damaged drawing warnings, invalid export switches and a
sheet marked cut that is missing from the saved layout.

<a id="check-a-sheets-zip"></a>

## Check sheet files

From v0.6.3, use **Check sheet files** to catch a stale copy on a USB drive.
This also works with manual quantities and with the standalone HTML offline.

When preparing a **Project ZIP** or a sheets ZIP, Nestbolt shows the filename
and progress. The job stays fixed until the ZIP is ready. If you need to change
a quantity or mark another sheet cut, press **Cancel download** or Escape,
make the change and download again. Cancelling before the browser receives
the ZIP keeps the job open and creates no download.

1. Open the job you intend to cut. On another computer, open the matching
   **Project ZIP** with the same version of Nestbolt.
2. Check the quantities, the marks for sheets **Already cut** and any
   drawing warnings. For a partial order, review the unplaced copies before
   allowing partial cutting files.
3. Choose **Check sheet files** beside **Cutting list**. Pick the copy
   you plan to take to the machine.
   - **Choose sheets ZIP** compares every file, including CSVs and any
     drawing note. You can also drop the original ZIP into the dialog.
     Renaming the ZIP is fine. Leave the contents and packaging intact.
   - **Choose DXF folder** compares the DXFs for all new sheets. For an
     extracted ZIP, choose the `sheets` folder. Keep the DXF filenames.
     Nestbolt skips other formats, subfolders and Finder metadata files.
     This choice appears when the browser supports folders and every new
     sheet has a DXF export.
4. Nestbolt regenerates the expected files from the job and compares
   filenames and contents byte for byte. A mismatch names missing, extra
   or changed files. For example, a DXF from a sheet already cut appears
   as an extra file. Check the job and revision before replacing anything.

Nestbolt checks each board's full layout once per download or comparison. A
sheet counts toward progress once all its requested files are ready. Use
**Cancel check** to stop a comparison at any time.

The check leaves the selected files and the open job unchanged. It covers the
current export only. Repeat it after any edit, settings change, revision or
cut mark. Matching files can share an import error or an incorrect order.
Compare the cut paths and dimensions with the source drawings in the machine
software before cutting.
