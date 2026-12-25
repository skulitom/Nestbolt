# Import options and repair reports

Curve precision controls how closely nesting polygons follow the exact source
curves. It does not permit larger gaps to close: the silent endpoint join limit
is always **0.005 mm**.

To repair larger gaps, press the button that the import error offers, or opt in to **Close larger gaps** and enter a maximum from
0 to 1 mm. Import the drawing, or use **Apply import options** to re-read the most
recent files with the new setting. Re-reading replaces those files' parts and
messages; it does not leave parts from an earlier import behind. The option is
off by default and resets when another project is opened.

The equivalent CLI command is:

```powershell
nestbolt import drawing.dxf --output library.json --close-gaps 0.05
```

MCP `import_parts` accepts `close_gaps_mm: 0.05`. Omit the parameter to leave
larger-gap repair off. Values over 1 mm, negative values and non-finite values
are rejected with a corrective message.

Every repaired gap over 0.005 mm is recorded with its source, endpoints and size
in millimetres. Repair inserts a straight bridge so the original neighbouring
curve endpoints remain intact. Open contours that remain unimported report their
layer, endpoints, endpoint gap and a suggested repair tolerance when it is within
the 1 mm limit. Of an outline drawn in several strokes, whose ends are far apart,
that is the gap to the next stroke. Larger gaps require editing the source drawing.
If any selected contour remains open, the UI, CLI and MCP reject the import without producing a
partial library. Exclude score/construction layers or repair the cut outlines
and import again. In an SVG, an open path lying on a part is not an error: it
is [artwork that moves with the part](#svg-scores-engraves-and-text-move-with-their-part),
unless it nearly closes. Low-level geometry inspection still returns the
open-contour report. In the browser, a failed re-import removes those files' earlier parts
and clears the previous layout; unrelated files stay available.
The browser keeps the other drawings opened with such a file, and shows what was left
out, and why, until you repair it or choose **Leave it out**.

Libraries and CLI/MCP responses include an `imports` entry per file:

```json
{
  "file": "drawing.dxf",
  "report": {
    "silent_join_mm": 0.005,
    "close_gaps_mm": 0.05,
    "closed_gaps": [
      {
        "source": "CUT:LINE",
        "from_mm": [0, 0.05],
        "to_mm": [0, 0],
        "size_mm": 0.05
      }
    ],
    "open_contours": []
  }
}
```

## File encoding and units

SVG page sizing follows `viewBox` and `preserveAspectRatio`: the default fits the
whole viewBox inside the page, `none` permits different horizontal and vertical
scales, and `slice` fills the page. All nine alignment choices and the root
`transform` are applied before converting to millimetres and Y-up coordinates,
following the [SVG viewport transform specification](https://www.w3.org/TR/SVG2/coords.html#ComputingAViewportsTransform).
If only width or height is provided, the other dimension inherits the viewBox
aspect ratio.

An SVG without a real size, with its page in pixels, in percent or without a
`width` and `height`, is read at 96 units to the inch. **Adobe Illustrator counts
72**, so its drawings then come out at 75% of their size: 13.80 mm cutouts at
10.35 mm. In a drawing written by hand or by a script, a unit is often 1 mm. The
import says when a size is a guess and gives the largest part at each of these
scales; the browser asks which is right. To choose yourself, use
`--svg-user-unit-mm 0.352778` for 72 or `--svg-user-unit-mm 1` for mm (MCP
`svg_user_unit_mm`, npm `svg_user_unit`), or save the drawing with its page size in
mm. A page size in mm, inches or another real unit is always used as it is, unless
you [correct it](#a-size-that-is-wrong). In the report, `units.likely_mm_per_unit` is
the other scale when the drawing looks like one from Illustrator, or like a DXF in
inches, and `units.other_mm_per_unit` has every scale worth asking about. Versions
up to v0.5.0 do not warn, and do not apply the option to a page in pixels.

Page sizes that cannot be read need a size in mm.
Nested SVG viewports must be flattened into a single page first.

SVG rectangles, circles, ellipses, lines and `<use>` offsets accept unitless
coordinates, pixels, mm, cm, quarter-millimetres (`Q`), inches, points and picas.
For example, `r="0.125in"` and `r="12px"` describe the same circle before group
and page transforms. Percentage positions and dimensions use the corresponding
viewBox or viewport axis. A circle's percentage radius uses the normalized
diagonal. If a selected shape needs a font-relative length or a percentage
without a known page dimension, the error identifies the attribute. Convert
the shape to a path or set the dimension explicitly before importing.
[SVG coordinate units](https://www.w3.org/TR/SVG2/coords.html#Units),
[CSS absolute lengths](https://www.w3.org/TR/css-values-4/#absolute-lengths).

SVG polygon and polyline points can use compact coordinate pairs. For example,
`10-20` represents the point (10, −20). Separate successive pairs with a comma
or whitespace. If a selected outline has a malformed or incomplete pair,
the import error names the element. Correct its coordinates or convert it to a
path before importing. [SVG point-list grammar](https://www.w3.org/TR/SVG11/shapes.html#PointsBNF).

Page clipping does not trim cutting paths. A `slice` mapping that extends beyond
the page warns that complete paths were imported; convert visible edges into
closed paths if clipping is intended to define the cut.

DXF polyline widths do not change cutting geometry: Nestbolt imports the
centreline and warns when an LWPOLYLINE, POLYLINE or VERTEX specifies a nonzero
width. This covers both constant and variable widths from the
[DXF polyline fields](https://help.autodesk.com/cloudhelp/2026/ENU/AutoCAD-DXF/files/GUID-748FC305-F3F2-4F74-825A-61F04D757A50.htm).
Convert widths to closed outline paths in the source drawing if their outer
edges are the intended cut. This warning appears in the UI, CLI and MCP.

DXF `SPLINE`s of degree 1 to 3 are read from their control points and knots
as exact lines and Bézier curves. A spline flagged rational (flag 4) with
weights (group code 41) other than 1 is a NURBS curve, as CAD programs write
exact circles, ellipses and their arcs. Nestbolt splits it into rational Bézier
spans by knot insertion on the weighted control points. A quadratic span is a
conic: an elliptical or circular arc stays an exact arc and a parabola an exact
quadratic Bézier, so the NURBS circle imports like a `CIRCLE`. A hyperbolic span,
a rational cubic span, or an arc so flat that it is almost a parabola, becomes
cubic Béziers within 1% of the curve tolerance (0.00005 mm at the default
0.005 mm), and the import warns with a `rational_spline_approximated` entry.
A rational spline whose weights are not all positive, or don't match its
control points one for one, is still skipped with a warning naming the problem.
A spline that gives only fit points is imported as a polyline through them,
with a `fit_point_spline` warning.

For a DXF with extrusion `(0, 0, -1)`, a 2D `POLYLINE` uses an object
coordinate system whose X axis points left. A flat outline stored as a 3D
`POLYLINE` already gives its vertices in world coordinates. Nestbolt applies
the enclosing block placement to both. See Autodesk's
[DXF vertex reference](https://help.autodesk.com/cloudhelp/2024/ENU/AutoCAD-DXF/files/GUID-0741E831-599E-4CBF-91E1-8ADBCFD6556D.htm).

The UI, CLI and MCP decode the original file bytes with the same reader. Older
DXFs use their `$DWGCODEPAGE` setting, defaulting to Windows-1252 when it is absent;
DXF R2007 and later use UTF-8. DXF Unicode escapes are decoded too, so non-ASCII
layer names remain selectable. SVG follows its byte-order mark or XML encoding
declaration. Invalid bytes or unsupported encodings give a re-export instruction;
no replacement characters are silently inserted. These DXF rules follow the
[ezdxf encoding reference](https://ezdxf.readthedocs.io/en/stable/dxfinternals/fileencoding.html).

Binary DXF files are read too, with R12's one-byte group codes or the two-byte
codes of R13 and later. Each value is read in the type its group code gives it
and becomes the same group-code text an ASCII DXF holds, so the encoding rules
above apply to its strings. Control characters in a string, such as the line
breaks in a tolerance frame, take caret notation (`^J`), as in ASCII DXF. A
truncated binary file, or one without its closing `EOF` group, gives a re-export
instruction. See Autodesk's
[binary DXF layout](https://help.autodesk.com/cloudhelp/2026/ENU/AutoCAD-DXF/files/GUID-FC1C3C69-DBC2-49E4-893A-000D6538C0FE.htm)
and [group code value types](https://help.autodesk.com/cloudhelp/2026/ENU/AutoCAD-DXF/files/GUID-2553CF98-44F6-4828-82DD-FE3BC7448113.htm).

DXF file units take precedence over a fallback. Every `$INSUNITS` length unit
from code 1 to 21 converts to millimetres by its exact definition: inches, feet,
miles, mm, cm, metres, kilometres, microinches, mils, yards, ångströms,
nanometres, microns, decimetres, decametres, hectometres, gigametres,
astronomical units, light years, parsecs and US survey feet (1200/3937 m).
Other codes, including 22 to 24 (the US survey inch, yard and mile), request a
re-export in a length unit. Converted coordinates must
still lie within the validator's 10 km range. See Autodesk's
[INSUNITS values](https://help.autodesk.com/cloudhelp/2026/ENU/AutoCAD-LT/files/GUID-A58A87BB-482B-4042-A00A-EEF55A2B4FD8.htm).
Without declared units, the default remains 1 mm per drawing unit. If the largest
selected dimension is under 60 drawing units, the report warns that the drawing
may be in inches. It never changes scale automatically.

For a DXF without units, use its **DXF units when missing** dropdown and apply
the options. CLI uses `--dxf-unit-mm 25.4`; MCP uses `dxf_unit_mm: 25.4`. A value of
10 selects centimetres. These settings do not override units declared by the
file. The structured `units` report records whether units were declared, the
applied millimetres per unit, the largest selected dimension in drawing units
and the possible-inches flag.

### A size that is wrong

*Newer than v0.5.0.* A drawing can state the wrong unit: millimetres saved as inches come out 25.4 times too large.
`--scale` multiplies everything in it, whatever unit it states:

```sh
nestbolt import plate.dxf lid.svg --scale plate.dxf=1/25.4 --output library.json
```

`--scale 25.4` without a name is for every drawing. Holes, engraving, text and sheet outlines take part in it; tolerances
and gaps stay in mm. MCP's `import_parts` has `scale` for all files of a call, and in the npm package each file can have
its own. The import says how long the largest part is now, and the report keeps the factor as `scale`.

### Drawings that are cut short

*Newer than v0.5.0.* A broken download leaves half a drawing. A DXF that stops in the middle of a shape is refused, and
so is an SVG that stops before its closing `</svg>`. A DXF that stops between two shapes may have lost some: it is read,
and the first message says after how many shapes it stops. If only the last lines are missing, a message says that every
shape is there.

### Files that are no drawings

*Newer than v0.5.0.* A photo renamed to `.svg`, a PDF, a Word file, a DWG, a ZIP and other common files are recognised by
their first bytes. The message says what the file is and what to do with it.

## Files with the same name

*Newer than v0.5.0.* Part ids are `<file name>-<number>`, such as `bracket-1`. Files that share a name are all kept, and
their ids tell them apart:

| Files | Part ids |
| --- | --- |
| `bracket.svg` and `bracket.dxf` | `bracket.svg-1`, `bracket.dxf-1` |
| `ada/part.dxf` and `ben/part.dxf` | `ada/part-1`, `ben/part-1` |
| two files `part.dxf`, given without their folders | `part-1`, `part (2)-1` |

The same names stand in messages, in the `source` of a part and in `imports[i].file`. `imports[i].stem` is what the ids
begin with, where that is not simply the name, and `imports[i].given_name` the file's own name where a number was added.
In `--quantity` and in a parts list, `ada/part` names all parts of that file. Plain `part` could mean either file, so it is
refused, and the message lists both. A file given twice by mistake is refused too. In the npm package, `nameFiles` gives
these names to files with folders, or to files that are added to a library.

## Parts lists

A parts list says how many of each part to cut, and adds rectangles and discs
that have no drawing. It is an Excel or LibreOffice workbook (`.xlsx`, `.ods`) or a CSV or
text file, with one row for each part (newer than v0.5.0):

```csv
Part;Length;Width;Quantity;Material;Thickness;Grain
Side;720;560;4;Birch;18;length
Shelf;562;540;4;Birch;18;
bracket.dxf;;;12;Birch;18;
Back;710;590;2;HDF;3;
```

```powershell
nestbolt nest bracket.dxf cabinet.csv --material birch --sheet 1220x2440 --spacing 6
```

- **Columns** are found by their titles, in any order, in English and a few other
  languages. A list without titles is read as a name and a quantity, or a name, two sides
  and a quantity; where that is not certain, the list is refused with the title row to add.
  Lines such as `600x300 4` and `4 x bracket` work too.
- **A name** may be a part's id, its name in the drawing, or a file's name, which means all its
  parts. Case, spaces, `-` and `_` make no difference. A name that [several files share](#files-with-the-same-name)
  needs its folder or ending. A row that names a drawn part takes its shape from the drawing;
  a row with a size and an unknown name becomes a rectangle, or a disc for a diameter.
- **Sizes** are millimetres unless the title or the cell names another unit: `Length (in)`,
  `23 1/2"`, `60 cm`. For a list in inches without units, use `--list-unit-mm 25.4`. A decimal
  comma and a semicolon between cells are understood.
- **Grain** along the length runs along the longer side of the first sheet; `width` turns the part. An empty
  cell leaves the part free to turn.
- **Material and thickness** keep parts apart, since they need sheets of their own: a list with several is
  nested one at a time, chosen with `--material`.
- **Sets**: `--sets 3` makes everything on the list three times.
- **Workbooks**: of several sheets, the one that looks most like a parts list is read, and the messages name
  it; `--list-sheet` takes another. Hidden rows, columns and sheets are left out, as a filter leaves
  them. Formulas count with the result that was saved. Old `.xls` files and workbooks with a password cannot be
  read: save them as `.xlsx`, or the list as CSV.
- **Drawings that no row names** are left out, and the messages say so. A list of sizes alone does not speak of the
  drawings beside it: they are nested too, one of each for every set.

A row that cannot be used stops the import and is named, so that no part goes missing
unnoticed. `--skip-rows` leaves such rows out and names them in the messages. The list's
quantities stay in the library: a request without `parts` nests them.

Without a list, `--quantity` takes a file's name for all its parts, and `--quantity names` takes
the number in each file's name, such as `bracket_x4.dxf` or `4x lid.svg`. The app asks whether to use such numbers.

**In the app**, drop the list with its drawings, choose **Type sizes or paste a list…**, or paste cells from a
spreadsheet anywhere on the page. The window shows how each row is read while you type, and names rows that cannot be used.
Nothing changes until **Use these parts**, and Undo takes it back. Each material gets a tab with sheets of its own.

- **Change** opens a list again: only the rows that you change there are changed in the project, so a quantity set by
  hand stays.
- What you type or correct stays until you use it or press **Discard**, also in another sheet of the workbook and after a
  reload. A list that you only looked at goes when you close the window.
- **Another file with the name of a list**, such as the next `order.csv`: the window asks whether to use it instead of
  the one before, or to add it as another list, `order (2).csv`.
- **While a nest runs**, a list can be opened and read. It can be used when the nest is done.
- **A drawing belongs to all tabs**: an answer to a question about it, or a corrected file with the same name, changes it
  on every tab that has it, and on no other. Quantities and rotations stay.
- **Sets**, above the parts, makes everything on all tabs several times.

MCP `import_parts` takes the list in `paths`, or its rows in `list_text`, with `list_sheet`,
`material`, `sets`, `list_unit_mm` and `skip_rows`; each part in the reply then has a
`listed_quantity`. The npm package has `decodeList` and `addList`.

## Duplicate and overlap cleanup

Before joining paths, the importer removes exact duplicate segments (including
reversed lines and Béziers) and genuinely zero-length segments. Full circles and
closed Bézier loops are retained. Overlapping collinear lines are merged into
their union; neighbouring parallel lines are not merged. This does not flatten
curves or increase the 0.005 mm join threshold.

Retraces needed to keep a closed path connected retain their exact curves and
produce a warning plus `cleanup.closed_path_overlaps_preserved`. Cleanup does
not disconnect a neighbouring arc to remove a short overlapping bridge.

Every report has `cleanup.duplicate_segments_removed`,
`cleanup.zero_length_segments_removed` and `cleanup.overlapping_segments_merged`,
including zero counts. The browser displays these counts beside each file's
inventory, and nonzero cleanup also appears in its import messages. CLI and MCP
return the same report. Selection happens first, so excluded operation layers do
not participate in cleanup of the chosen cutting geometry.

## Layers and colours

The browser shows a per-file list of layers and colours with entity counts,
including ignored entities. Automatic selection prefers layer names containing
`cut`, `outline` or `profile`; otherwise it uses closed contours. The names may leave
out marks that lie on the parts, but no part: if a closed outline on another layer
lies outside the chosen parts, or goes round them, that layer is cut too, and the
first message names it (newer than v0.5.0). Layers with a name such as `Engrave`,
`Stitch line` or `Title block` stay out, and so does the border of a page round
finished parts. Choose individual layers or colours and press **Apply import
options**. Choices apply per file;
when both filters are set, an entity must match both. **Use automatic selection**
clears the filters. The inventory is available even if every outline is open.

CLI equivalents are `--layers CUT,PROFILE` and `--colors 7` for DXF ACI colour 7,
or `--colors '#000000'` for RGB black. MCP accepts `layers: ["CUT", "PROFILE"]`
and `colors: ["7"]` or `colors: ["#000000"]`. DXF ACI entries are reported as
`aci:7`; RGB colours are normalized to lowercase six-digit hex. Layer names match
without case sensitivity. Unknown choices name the available alternatives.

*Newer than v0.5.0.* Drawings of different customers have different layers: name the drawing to choose
for it alone, as in `--layers door.dxf=PROFILE_THRU --layers lid.dxf=0`. The others keep their
automatic selection, or a list that names no drawing. In the npm package, each file can have `layers`
of its own.

DXF counts include expanded block instances and each INSERT. Layer-0 children
inherit the insertion layer; BYBLOCK and BYLAYER colours are resolved before
selection. Block base points, rotation, scale and the negative-Z INSERT extrusion
are applied to the source curves. MINSERT repeats the block along its rotated
row and column axes. Scaling changes each copy's geometry. Grid spacing stays
in drawing units. A zero count or zero spacing makes one copy on that axis.
Expansion across nested block instances and arrays is limited to one million
records per drawing. Split a larger drawing into smaller jobs before importing.
Malformed model-space POLYLINE sequences require a corrected export. Text,
dimensions, hatches, leaders, solids, attributes and images appear in the
inventory. Bend, extent, construction, hidden and paper-space entities are
reported and excluded from cutting. A chosen layer is still read when it is
off or frozen, or when its name marks bend, extent or construction lines. A
negative entity colour also marks the entity's layer as off, so it doesn't
hide an entity on a chosen layer either. Entities hidden on their own, or by
an INSERT that is hidden on its own or sits on a hidden layer that isn't
chosen, stay excluded. A paper-space INSERT passes its layout status to nested
blocks. A model-space instance of the same block can still supply cut
outlines. An entity in paper space, including one placed by a paper-space INSERT,
is reported as paper space even when it is also hidden or is text or another
kind that isn't a cut outline. [Autodesk entity group codes](https://help.autodesk.com/cloudhelp/2024/ENU/AutoCAD-DXF/files/GUID-3610039E-27D1-4E23-B6D3-7E60B22BB5BD.htm).
The block fields follow Autodesk's [BLOCK](https://help.autodesk.com/cloudhelp/2024/ENU/AutoCAD-DXF/files/GUID-66D32572-005A-4E23-8B8B-8726E8C14302.htm)
and [INSERT](https://help.autodesk.com/cloudhelp/2018/ENU/AutoCAD-DXF/files/GUID-28FA4CFB-9D5E-4880-9F11-36C97578252F.htm)
references; the exact-arc tests cover the composed placement.

SVG layers use Inkscape layer labels or top-level group IDs. Stroke colour is used
when present, otherwise fill colour. Presentation attributes, inline styles and
simple tag/class/ID stylesheet rules are supported, including inheritance through
groups and `<use>`. More complex CSS selectors require a plain SVG export with
presentation attributes; the importer reports this fix instead of guessing.
Ordinary SVG DOCTYPE declarations are accepted without fetching external resources.
Text and images require conversion to paths if they are to be cut.

Reports include `layers` and `colors` lists. Each entry has `name`, `entities`,
`geometry_entities` and `selected_entities`. `geometry_entities` counts hidden
entities that hold geometry too; text and paper-space entities aren't geometry.
`selection_mode` is `explicit`,
`named_cut_layers` or `closed_contours`. These counts describe selection before
chaining; the open-contour messages still need review for missing outlines.

The browser can expand its import messages to show every warning. Its worker
uses the same native import options and report model. The existing WebAssembly
`import_files` entry point remains available; new integrations can pass JSON
options to `import_files_with_options`.

## Outlines drawn twice, and lines inside the edge

*Newer than v0.5.0.* A closed line inside an outline is a hole. If it follows the edge all round, it may be something else:

- the same line, drawn or traced twice, which leaves a ring a few tenths of a millimetre wide;
- a line to stitch, fold or engrave, a few millimetres inside the edge.

Both would be cut, and other parts could go into the "hole". The import says which parts are such rings and how wide they
are, and changes nothing, since frames and gaskets are drawn the same way. If a part is one solid piece, say so:

```sh
nestbolt import wallet.svg --solid wallet-1,wallet-2 --output library.json
```

An inner line right beside the edge then counts as the edge drawn twice and is left out. One further inside is engraved
on the layer `ENGRAVE-INNER`, not cut, and holes inside it stay holes. In a part without a line that follows the edge,
every inner line is engraved. The option is `solid_parts` in MCP's `import_parts` and in the npm package. All other parts
keep their ids.

The import speaks of a ring if the inner line keeps an even distance all round of up to 0.6 mm (at most 7% of the part's
smaller side), 1.5 mm (5%) or 2 mm (3%). A dashed line, or one in another layer or colour than the edge, is found further
inside too, usually up to 15 mm, unless lines like it are real holes elsewhere in the drawing. Frames, washers and gaskets
in one colour are left in peace.

Two parts that lie on top of each other with nearly the same outline, as after pasting twice, are named too: set the
quantity of one of them to 0. The same goes for a hole that is drawn twice a little off, whose second line comes out as a
part that fills the hole. A closed line that lies exactly on another one counts once, also if it is drawn in other pieces,
as a circle and two arcs are.

## SVG scores, engraves and text move with their part

An SVG part keeps its colours and the artwork drawn on it, the same rule the
[LightBurn route](#editable-lightburn-projects) follows: artwork inside a
part's outline moves with that part. Closed contours of the selected layers
and colours set the collision outline and holes. Every other visible element
that lies on the part moves with it in SVG exports:

- open paths, whether of a selected colour or not, such as score and fold lines;
- shapes of colours or layers that were not selected;
- fill-only shapes (a fill and no stroke) lying on a part formed by stroked
  outlines. Laser software engraves such fills, so in automatic selection they
  are engraving artwork, not holes. Fill-only shapes elsewhere, and in drawings
  without stroked closed outlines, are cut along their outlines as before. To
  cut one as a hole, give it a stroke or choose its colour explicitly;
- text, kept as editable text, and images embedded as `data:image/...`.

The browser app draws the lines and shapes on the pictures of the parts and on
the sheets. Text shows there once it is engraved or turned into paths, and images
and very detailed artwork, such as a traced photo, are only in the files.

"On the part" means inside its outer outline and outside its holes, within 0.1
mm (or twice the curve tolerance, if larger) of its contours, so a fold line
that runs from edge to edge belongs to the part, even when it was snapped to the
outline's visual edge and starts half a stroke width outside it. A part the
element lies on within twice the curve tolerance (at least 0.01 mm) comes first,
so a nested or adjacent part within 0.1 mm never takes artwork that lies on
another part. Text belongs to the part holding the start of its baseline, since
its glyphs' extent is unknown without the font; keep text inside the outline.
Text positions (`x`, `y`, `dx`, `dy`, `textLength`, each entry of a list) given
as percentages or absolute units are resolved against the source page into user
units, so they stay put on a sheet of another size; `em` and `ex` stay as
written, since the font size moves with the text. When parts overlap, an element
goes to the smallest part holding it.

An open path of a selected colour that lies on no part, or crosses a part's
outline, still fails the import with the open-path report above. So does one
on a part that nearly closes, with an end gap within the 1 mm Close gaps limit
and a length more than twice that gap: it is an unfinished cut, and the report
suggests the Close gaps value that closes it. A short straight score mark is
still artwork. Elements of
other colours, text and images lying on no part are left out of exports, as
before; the `artwork` entry counts them. Hidden elements, elements on bend,
extent or construction layers, and linked images are never kept.

With the green outline, red holes and grey score line of a Glowforge file,
`nestbolt import part.svg --output library.json` now succeeds without
`--colors`: one part with its holes, the score line and any text and engraves
as artwork. `--colors '#00ff00,#ff0000'` gives the same part.

The import warns once per file: `open_artwork` lists the open paths kept as
artwork, `skipped` with reason `fill_only` counts engraved fills, and
`artwork` counts the elements kept (`kept`, on `parts` parts) and those left
out (`left_out`).

Each library part stores this as an optional `artwork` field (see
[library.schema.json](../schemas/library.schema.json)):

- `contour_colors`: the colour of the outer contour, then of each hole, from
  the element that drew it (its stroke, or the fill of a fill-only shape);
- `elements`: one entry per kept element, in document order. `svg` is the
  element rewritten in its own user units, and `transform` the SVG matrix from
  those units to the part's millimetre, Y-up frame. Paths, rectangles,
  circles, ellipses, lines and polygons become one `<path>` with their exact
  segments. Each element carries every presentation property it inherited
  from groups, classes and `style` (fill, stroke, colour, opacity, stroke
  width, caps, joins, dashes, fill rule and font properties) as plain
  attributes. Text keeps its `<tspan>` children; links and text on a path keep
  only their characters.

Kept elements are sanitised. Scripts, event handlers (`onclick` and the like),
`<a>` links, `foreignObject` and any `href` other than an embedded raster
image are dropped; a `<use>` instance is kept as the element it shows.
Property values that refer to another resource, such as `url(...)`
gradients, filters, masks, clip paths and markers, are not carried; gradient
or pattern paint becomes black.

A library is a file that can be edited by hand or received from someone else,
so loading one (CLI `--library`, the MCP tools, the browser build) checks
every part's artwork again. Each `svg` must be exactly one `<path>`, `<text>`
(with only text and `<tspan>` children) or `<image>` element, with only the
attributes the reader writes: presentation properties with safe values, path
data, text positions, `xml:space="preserve"`, and an image's rectangle,
`preserveAspectRatio` and an embedded raster `xlink:href`. Each contour colour
must be `#rrggbb` and each transform finite. Anything else refuses the whole
library with an error naming the part and the element, for example
`part "glowforge-1": unsafe or invalid SVG artwork: artwork element 1:
attribute "onload" is not allowed on <path>`. Accepted elements are written
again from their parsed tree, and SVG exports check artwork built in code the
same way, so an export never writes stored markup as it was given.

Parts whose contours are all black and which hold no artwork store no `artwork`
field, and LightBurn parts never do. A DXF part keeps the colours of its
contours: true colours as given, colour numbers in AutoCAD's default palette as
plotted on white, with colour 7 as black. With an explicit layer or colour
selection, the unselected entities lying on a DXF part are kept as its artwork,
as 0.1 mm strokes in their colour, unless drawn in a cut colour: laser software
would cut those with the outlines, so they stay out. An open entity of a
selected colour still fails a DXF import as an open contour. Libraries written
before this field still load. Releases up to v0.2.0 refuse a library that has it
as an unknown field; re-import the drawing with that release if needed.

### Engraving in DXF files

*Newer than v0.5.0.* DXF exports hold only cuts unless you name the engraving layers:

```sh
nestbolt import bracket.dxf --engrave-layers ENGRAVE --output library.json
```

MCP's `import_parts` and the npm package call this `engrave_layers`; in the browser it is
**Engraving** under a file's "Layers and colours", or press **Engrave them** when the app says that text or open
lines will be missing from the DXF files. The app draws the engraving on the parts. A name can be:

| Name | What is engraved | Layer in the DXF |
| --- | --- | --- |
| `ENGRAVE` | everything on that layer | `ENGRAVE` |
| `'#0000ff'` or `aci:5` | everything in that colour, for a drawing without layers | `ENGRAVE-WAS-0000FF`, `ENGRAVE-WAS-ACI5` |
| `text` | all text, even in the colour of the cuts | `ENGRAVE-TEXT` |
| `open` | open lines lying on a part, even in the colour of the cuts | `ENGRAVE-OPEN` |

Give several with commas: `--engrave-layers text,open`. Closed shapes in the colour and on the layer of the cuts
are holes: give them another colour in the drawing to engrave them.

Lines, curves and text named this way are never cut. They move and turn with the part they lie on, by the rule above, and are
written to a layer of the same name in DXF exports, before the cuts, and to the
`ARTWORK` group in SVG exports. Each engraving layer gets a colour of its own that no cut has,
so check that your laser software marks that layer or colour and does not cut it. A layer keeps the colour of
the drawing, in a standard shade, if it can. It gets another if a cut has one like it, or if it was blue or red:
DXF exports have shared cuts in blue and lead-ins in red. It never gets the drawing colour of another engraving layer.
Things to know:

- Text is drawn as single lines, with its position, height, angle and alignment: `TEXT` and plain
  `MTEXT` from a DXF, `<text>` from an SVG. Laser programs read these lines alike, while
  some leave live text out and others set it in a font of their own. The letters are Nestbolt's plain
  ones, whatever font the drawing names; convert text to paths there if its look matters.
- To keep the text itself, for editing in the laser software, add `--live-text` (`live_text` in MCP and
  the npm package). An SVG's text then stays out of DXF exports. Text that Nestbolt cannot draw, with
  Chinese or Japanese characters, or an SVG line of mixed sizes, stays text too, and the import warns about it.
- Underlined, stacked, resized or wrapped text, attributes, dimensions and hatches are left out, and
  the import warns about each. Engraving outside every part, or across an outline, is left out and counted.
- Text belongs to the part that holds its starting (or centre, or right-hand) point. Keep all of it
  inside the outline: lettering can come out wider or narrower than in the drawing.
- Text, lines and images that you do not name stay in the SVG exports and are missing from the DXF
  ones. The import warns about text, and the summary of a nest counts the parts concerned.
- Contents of drawing layer `0` are written to `ENGRAVE`. A layer called `CUT`, `COMMON`, `LEADIN` or
  `SHEET` cannot be engraved, since exports write cuts and sheets there.
- The search never turns a part with engraving over. `quote` does not count engraving time.

The same option is for pockets and drill holes on a CNC router: name their layers, and they stay on layers of their
own, apart from the cut-out, for your CAM program to give each its tool and depth. Circles stay circles.

### Left and right pairs

*Newer than v0.5.0.* When only the left side of a cabinet is drawn, name its part id to get the right one too:

```sh
nestbolt import cabinet.dxf --engrave-layers POCKET,DRILL --mirrored-copies cabinet-1 --output library.json
```

MCP's `import_parts` and the npm package call this `mirrored_copies`. It adds the part `cabinet-1-mirrored`, with its
own quantity in the request, and with the pockets, drill holes and engraving where they belong. Text that Nestbolt
draws stays readable; text that is shapes in the drawing is reversed. Import once without the option to see the ids.
This is not `allow_mirror`, which lets the search turn copies of a part over to save material, in any number.

### Several boards in one drawing

*Newer than v0.5.0.* When a drawing has its outlines on two to six cut layers, such as `18MM_CUT` and `6MM_CUT`, the
browser app asks whether they are different boards. **Nest each layer on its own sheets** gives each a tab with its own
parts, sheets, settings and result; the next board starts with the sheet size, margin and spacing of the one before it.
Downloads carry the board's name, and one saved project keeps all boards. Keep pockets and engraving before you split.
With the command line or an agent, nest each board as a job of its own, with only its parts in the request.

### SVG export of parts with artwork

An SVG export writes each placement of a part with artwork as one group. The
group's transform places the part on the sheet, including rotation.
A part with artwork elements is never mirrored: a request that allows
mirroring for it is refused, since its scores, engraves and text would be
written reversed on what is then the underside. Contour colours alone do not
prevent mirroring, as cuts go through the material. Inside it, a group labelled `ARTWORK` holds the artwork elements,
each in a group carrying its own transform, and a group labelled `CUT` holds
the holes and then the outer contour as stroked paths in their source colours.
The outline keeps its own colour, so the holes can run before the outline as a
separate step. The labels are Inkscape layer labels: importing the exported
sheet again with default options reads every `CUT` group as cut geometry,
next to the parts on the top-level `CUT` group, and keeps the `ARTWORK`
elements as artwork. For example, one placement of the Glowforge part:

```xml
<g id="CUT" fill="none" stroke="#000000" stroke-width="0.1">
</g>
<g id="part-1#0" transform="matrix(1 0 0 -1 -5 135)">
<g xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" inkscape:label="ARTWORK">
<g transform="matrix(1 0 0 -1 0 0)"><path d="M 40 15 L 40 55" fill="none" stroke="#808080" stroke-width="0.2"/></g>
<g transform="matrix(1 0 0 -1 0 0)"><text x="45" y="30" fill="#0000ff" stroke="none" font-family="Arial" font-size="5">Hello</text></g>
</g>
<g xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" inkscape:label="CUT">
<path data-contour="hole" fill="none" stroke="#ff0000" stroke-width="0.1" d="M 31 -25 A 6 6 0 0 0 19 -25 A 6 6 0 0 0 31 -25 Z"/>
<path data-contour="outer" fill="none" stroke="#00ff00" stroke-width="0.1" d="M 10 -10 L 70 -10 L 70 -60 L 10 -60 L 10 -10 Z"/>
</g>
</g>
```

Cut contours are written from the exact curves at 0.1 mm stroke width in the
colour that selected them; a fill on a cut outline is not repeated. Parts
without artwork stay on CUT exactly as before. With
[common-line cutting](COMMON_LINES.md) or [lead allowances](LEAD_INS.md), the
contours stay on CUT, where those workflows expect them, and each placement's
group, with id `<part>#<copy>-artwork`, holds only its artwork. With common-line
tool paths (v0.4.0 and later), the shared stretches of
those contours are on COMMON. DXF exports
write the cut contours on CUT, and artwork only from [engraving layers](#engraving-in-dxf-files); use the DXF when a single black
cut layer is wanted.

## Export colours and LightBurn

SVG groups and DXF layers use the locally verified LightBurn palette:

| Operation | LightBurn layer | SVG / DXF true colour | DXF ACI fallback |
| --- | --- | --- | --- |
| CUT | C00 | `#000000` | 7 |
| COMMON | C01 | `#0000ff` | 5 |
| LEADIN | C02 | `#ff0000` | 1 |
| SHEET | T1 | `#f36926` | 30 |
| [LABEL](#labels-on-the-pieces) | by its colour | `#00a0ff`, or another if the job has one like it | 140 |

*Newer than v0.5.0.* An outline of lines and circular arcs is one polyline (`LWPOLYLINE`), so CAM software does not
have to join its edges, and a full circle is one `CIRCLE`. Outlines with splines or elliptical arcs are still written
piece by piece, with ends that meet.

DXF export is now AutoCAD 2007 (`AC1021`), in millimetres. Entities use BYLAYER
colour; each layer records both its exact RGB and an ACI fallback. SVG uses the
same RGB strokes. True-size closed part outlines remain on CUT, except that an
SVG part with [kept colours or artwork](#svg-export-of-parts-with-artwork)
is written as its own group per placement. Exporting and
re-importing a drawing with these groups automatically selects CUT, while the
other operation layers remain available for explicit selection. With common-line
[tool paths](COMMON_LINES.md#lines-that-already-include-the-kerf) (v0.4.0
and later), CUT keeps each outline without its shared
stretches, which are on COMMON.

When including a sheet outline, enable **Settings → Import / Export → Allow
Importing to Tool Layers** in LightBurn before importing. This is required for
SHEET to arrive on T1. With the option off, LightBurn can assign that colour to
a cutting layer. ACI 30 alone is also insufficient; see the [native palette
probes](LBRN2.md#export-palette-and-dxf-variants). Leave sheet-outline export off
when a boundary is unnecessary. The browser app puts it into the SVG and DXF files of
each sheet that has an outline of its own (newer than v0.5.0).

The core exporter can accept already-computed COMMON and LEADIN review paths,
preserving open endpoints. Their generation and user-facing controls belong to
N4/N5 and are not implemented by this palette change.

The [ten-file native check](../benchmarks/results/h2-lightburn-20261013T195848Z.md)
records sizes and palette assignments, including a small LightBurn spline-size
display discrepancy whose saved geometry remains exact within native precision.
These are initial N1 capabilities. Full corpus fidelity and 10,000-case property
testing still need their H2 evidence. The frozen corpus and held-out partition
must not change in response to these tests.


## Telling the pieces apart

*Newer than v0.5.0.* After cutting there is a heap of pieces. These say which is which, and never change the layout.

### Numbers and names

A part's number is its place in the request's list, from 1. Its name is the first of these that there is:

1. the `name` that the request gives it: `"parts": [{"id": "box-1", "name": "Lid, oak"}]`;
2. its file's name, when it is the only part in its file;
3. what the drawing calls it: an Inkscape label, an id that is a word, a block, a text on the part, or a layer that
   only this part is on. `path1007`, `Layer 1` or `0` are no names;
4. its id, which is also its name in a [parts list](#parts-lists).

Two parts of one name get the file's name in front, or their id behind it.

The browser app shows both in the table of parts, on the sheets and in every message. Click a name in the table to change
it: Enter takes the new one, Escape leaves the old one, and an empty box goes back to 2. The layout stays. On the sheets,
a piece has its number where there is room for it, and its name where that fits too and is more than a file's name with a
number behind it. **2×**, **4×** and **8×** above a sheet show it larger, with
more of them; so do a double click on it, and the wheel with Ctrl.

### The job sheet and the table of parts

`nestbolt nest` and `nestbolt export`, and MCP's `nest` and `export_layout`, write two more files beside the cut files:

- **`job-sheet.html`** is for the workshop. Open it in a browser and print it, on A4 or Letter. The first page says what
  to fetch and what to know before cutting, and lists all parts with a box to tick. Then each sheet has a page with the
  number on every piece, the defects and what is left over. It holds everything it needs, and works without a network.
  `--job-sheet-unit in` gives the sizes in inches (MCP: `"inches": true`).
- **`parts.csv`** is for a spreadsheet: `sheet, number, name, id, copies, width_mm, height_mm`, with a row for each part
  on each sheet. A part that is on no sheet has a row without one. With `--decimal-comma` it opens correctly in
  Excel where 1.5 is written 1,5. A name that a spreadsheet would take for a formula, a number or a date has an apostrophe in front.

Sheet 1 is the first of the layout, whose files are called `sheet-0`: the job sheet names the files of each sheet.

In the app, **Print job sheet** or Ctrl+P (⌘P on a Mac) prints the material on screen, and **Print all 3 materials** the
others with it. The ZIP of all sheets holds both files. The app counts sheets from 1 in its file names too: Sheet 1 is `sheet-1.svg` and
`sheet-1.dxf`, in releases up to v0.5.0 `sheet-0`. A sheet that is ticked as **Already cut** keeps its number and its
page, goes to the end, and has no files any more.

### Labels on the pieces

`--labels number` or `--labels name` writes each part's number or name on all of its pieces, in single lines for a pen,
an engraving pass or a V-bit. No new nest is needed for them:

```sh
nestbolt export parts-nested --labels number --out-dir parts-labelled
```

In a request, for MCP or the npm package, they are `"labels": {"text": "name", "height_mm": 4}`. In the app, choose
**number** or **name** under **Label on each piece** beside the downloads: the sheets show where the labels will be, and
the line below says on which layer and in which colour. The layout stays, and the choice is saved with the project.

- **Set layer `LABEL` to engrave or draw, not to cut.** It comes before the cuts in both the SVG and the DXF files. The
  cuts are the same as without labels. If a drawing has a layer `LABEL` of its own, the labels are on `LABEL-2`: the
  summary and `report.json` name the layer.
- A label lies on the part's own material, clear of its edges, holes and engraving, and reads the right way round on a
  copy that is turned over. A number that would read as another one upside down, such as 6 or 9, is underlined.
- Capitals and digits are 5 mm high, or what `--label-height` says, from 1 to 100. They shrink to fit, down to 2 mm.
- A letter that Nestbolt cannot draw is left out of a name. A name that loses too much by that, or does not fit even
  so, becomes the number, and a part with no room for the number has no label. The summary and the job sheet name
  all of these.
- The files of a LightBurn project have no labels: it is exported as it was drawn.

Releases up to v0.5.0 refuse the request fields `name` and `labels` as unknown.

## Sheet outlines in pre-arranged nests

Importing a drawing offers closed boundaries on its `SHEET` layer separately
from the cutting parts. The availability message and `sheet_outlines` list give
each outline an ID, measured size and original position. Discovery does not
change the chosen cutting layers or automatically replace your stock.

In the browser, select **Imported sheet outline** for the required sheet size.
**Outline from a drawing…** at a sheet size (**Remnant outline** up to v0.5.0) reads the outline from a file of
its own, which you can also drop on that sheet size. It prefers `SHEET` over `CUT`, so parts
already placed on a sheet do not become holes in the stock. For another layer
name, tick it under **Sheet outline layers**, apply the import options, then
choose the resulting outline.

Newer than v0.5.0, a sheet with an outline is one piece that is used first, until you change its **Count** or untick
**Use first**. It shows its shape with the bad spots, a name that you can change, and the file it came from. Its sheet in the
result has that name too, and so has the job sheet, under **Fetch**. The app takes the
largest of several outlines in the file and shows the others to choose from. When the drawing does not say its units, it asks how
large the sheet is, and **Width** and **Height** can be typed: the whole outline follows, with its bad spots.

**Keep for other jobs** puts such a sheet on the shelf, which opens with **Leftovers** beside the sheet sizes: with its shape, bad
spots, margin and count, in this browser (newer than v0.5.0). **Keep the rest for another job** under a layout does the same with
what is left of a sheet, in its exact shape or as the straight piece above the parts. A leftover stays on the shelf when a job
takes it and leaves it when its sheet is marked **Already cut**. **Save to a file** and **Read from a file…** take the shelf to
another computer.

In a drawing of a sheet or hide alone, the outermost closed line is its edge, and every
closed line inside it is a hole or a bad spot, whatever the layers are called. Beside a
`SHEET` layer, layers named `Defects`, `Bad spots`, `Scars` or the like count as well, and
the browser app asks about closed lines on any other layer. A bad spot that runs over the edge, such as a tear,
is cut off the sheet. A line round a bad spot that does not close stops the import, and closed lines that your
own choice of layers leaves out are named (newer than v0.5.0).

CLI imports discover `SHEET` automatically, also when a DXF `SHEET` layer is
off or frozen. Use `--sheet-layers MATERIAL` for a
custom stock layer; MCP `import_parts` takes `sheet_layers: ["MATERIAL"]`.
An explicit empty list disables discovery; CLI uses `--sheet-layers` without
values. Cut-layer and cut-colour choices
remain independent of stock-layer discovery. Failed automatic stock discovery
is reported while valid cutting parts remain importable; an explicitly requested
invalid stock layer fails with a repair instruction.

```powershell
nestbolt import arranged.dxf --output library.json
```

A nesting request can select the returned ID without copying its geometry:

```json
{
  "sheets": [{"from_import": "arranged-sheet-1", "count": 1}],
  "spacing_mm": 1,
  "edge_spacing_mm": 1
}
```

This works with CLI `nest` and MCP `nest`, `validate_layout`, `export_layout` and
`estimate_sheets`. `from_import` resolves against the same part library.
Dimensions may be omitted or set to the measured values; conflicting sizes are
rejected, never used to stretch the stock. Count, margins and defects remain
request settings. MCP returns bounded summaries; complete outline geometry is
kept in the library file.

The sheet and its own holes move together to the lower-left origin in mm, Y-up
coordinates. `origin_mm` records that translation. Curved stock records its
flattening error; edge clearance covers both this error and the part-library
curve tolerance. Self-intersecting or touching stock contours require repair in
the source drawing: the outward repair used for part collision proxies cannot
create extra usable stock. Gap closure still requires the same explicit setting.
An explicit `outline_mm` may carry `outline_tolerance_mm` when supplied by the
shared sheet importer; it cannot be combined with `from_import`.

The shared WebAssembly `import_sheet` entry point returns
[`SheetImport`](../schemas/sheet-import.schema.json), including selected outlines,
import warnings and the layer/colour/gap report. Plain remnant drawings without
a `SHEET` layer still use their closed outlines.


## A sheet outline from a photo

*Newer than v0.5.0, in the browser app.* **Outline from a photo…** at a sheet size turns a photo of a hide, a scrap of
plate or a leftover board into its outline in true size, with its bad spots. The photo is not sent anywhere and not kept.
Scripts and AI agents give `outline_mm` and `defects_mm` themselves.

**Taking the photo.** Lay the piece flat on something of another colour. Lay a sheet of A4 or Letter paper on it, near
its middle: it gives the size, and has to be as high as the piece, so not on the table beside a thick board. On a piece
longer than about 1 m lay two sheets, far apart; on a small one a bank card is enough. Hold the camera straight above,
as far away as the room allows, and zoom in until the piece fills the photo. A scan works too, with two points and the
length between them.

**The outline.** Click the four corners of the paper: the app puts them exactly where its edges meet, if it can see
them, and shows the photo from straight above, where what is square must look square. A corner that you move while zoomed
in, or with the arrow keys, stays where you put it. A click on the piece then looks for its edge by colour. That is a
proposal: a line is dashed where the piece looks like what it lies on, and every point can be moved, added and taken out.
Holes, scars and burns become bad spots.

**How exact it is.** The last step says how far off the outline can be at its worst place, as this photo and its corners
have it, and offers an edge spacing that keeps the parts so far from the edge. To check it, measure the piece between the
two points that the window names; what you type sets the size. In 19 of 20 photos no place was farther off than this:

| Longest side | Lying on it | Camera 5° from straight above | 25° | 40° |
| --- | --- | --- | --- | --- |
| 150 mm | a bank card | 0.4 mm | 0.5 mm | 0.7 mm |
| 300 mm | a bank card | 1.6 mm | 2.0 mm | 2.5 mm |
| 400 mm | one A4 | 0.9 mm | 1.1 mm | 1.6 mm |
| 800 mm | one A4 | 3.0 mm | 3.5 mm | 4.5 mm |
| 1200 mm | one A4 | 7 mm | 9 mm | 11 mm |
| 1200 mm | two A4, far apart | 3.3 mm | 4.2 mm | 5.4 mm |
| 2000 mm | one A4 | 28 mm | 33 mm | 43 mm |
| 2000 mm | two A4, far apart | 7 mm | 9 mm | 12 mm |
| 2600 mm | two A4, far apart | 12 mm | 15 mm | 19 mm |

These are 200 photos for each number, computed so that the true outline is known: 12 megapixels, a phone's usual lens
that bends straight lines a little, a piece that fills the photo, and corners about a pixel off. No real photo is among
them. A piece that does not lie flat, or paper that lies higher or lower than its edge, adds an error that no photo shows.

**Laying the piece on the machine.** The SVG and DXF files of a sheet with an outline, from a photo or from a drawing,
have that outline on the layer `SHEET`. In the cutting program, move everything together until it lies on the real piece,
and set the layer not to be cut; for LightBurn see [export colours](#export-colours-and-lightburn). Before you cut, move
the laser or the tool, switched off, to two places of the outline that are far apart: both must be on the edge.

**On the machine's bed.** A piece that lies ready to be cut can stay there. Take the photo with the front of the machine
at the bottom, choose **Another rectangle** in place of the paper, and give the bed's sides and corners. The sheet is then
as large as the bed, and parts go only where the piece lies on it. Its bottom left corner is the zero point of the DXF
file, and the page of the SVG file is as large as the bed.


## Editable LightBurn projects

Open one `.lbrn` or `.lbrn2` project in the browser. Groups remain rigid units, with all
separate components shown in the preview. Layer modes, output flags and kerf
values are displayed; kerf does not change part spacing automatically. Choose
quantities, rotations, mirroring and sheet sizes as usual. Download one
`<project>-sheet-<k>.lbrn2` per sheet, all sheets as a ZIP, or, with **Save as a file**
(**Project ZIP** in v0.5.0 and earlier), a project ZIP that also retains the original XML
and nesting request. The T1 sheet outline is on
by default and can be turned off. The preview shows collision footprints;
exports retain editable text, images, curves and project settings.

CLI accepts the original project directly:

```powershell
nestbolt nest --library drawing.lbrn2 --request request.json --out-dir nested --seconds 30
nestbolt export --library drawing.lbrn2 --request request.json --layout nested/layout.json --out-dir without-outline --sheet-outline false
```

`nestbolt import drawing.lbrn2 --output library.json` also works. The library
keeps the source XML, and nesting/validation re-derive geometry from it rather
than trusting editable cached preview polygons. Files from different projects
cannot be combined because their layer settings may conflict. SVG/DXF layer,
colour, gap, scale, sheet, engraving layer and solid part overrides must be cleared for LightBurn imports.
The editable export is a LightBurn project. Enabling lead-in allowances also
writes separate SVG/DXF cutting files with the selected contour starts and
the LEADIN review paths. See [lead setup](LEAD_INS.md).

Legacy `.lbrn` projects export as modern `.lbrn2`: compact path data is added,
while the original path elements, attributes and comments are retained. Native
LightBurn checks confirm that the retained legacy data does not duplicate cuts.
The source stored in the library or project ZIP remains unchanged.

If movable text lacks embedded outlines, save a copy in LightBurn or convert
the text to paths. If a group mixes cutting artwork with Tool or output-disabled
shapes, regroup the movable artwork in LightBurn before nesting. See
[project preparation](LBRN2.md#required-preparation-for-older-or-mixed-projects)
and the [completed native round-trip checks](../benchmarks/results/h3-complete-20261015.md).

For compensated shared cuts in SVG/DXF workflows, see
[Common-line cutting](COMMON_LINES.md), including the required CAM layer setup
and current development limitations. From v0.4.0,
SVG/DXF drawings whose lines already include the kerf can use
[tool paths](COMMON_LINES.md#lines-that-already-include-the-kerf) instead: CUT
and COMMON are then cut as exported, with no kerf compensation.

## Structured diagnostics for library users

`ImportReport.entries` contains one tagged entry for each sentence in
`Import::warnings`, in the same order. Match on `ImportEntry` in Rust or the
`kind` field in JSON. For example, a rational spline on the CUT layer that is
skipped because a weight is zero has this representation.

```json
{"kind":"skipped","source":{"layer":"CUT","entity":"SPLINE"},"reason":"rational_spline","count":1}
```

A rational spline imported partly as cubic Béziers gives
`{"kind":"rational_spline_approximated","source":{"layer":"CUT","entity":"SPLINE"},"within_mm":0.00005}`,
where `within_mm` is the largest distance allowed between those Béziers and the
spline.

Sources refer to the effective DXF layer or SVG group. A single SVG entity can
also carry its original `id`. Grouped warnings carry a count. For a joined
contour, the source follows its first contributing piece. Retained overlap
pairs carry one source per counted pair. The zero-based indices in
`gap_closed` and `open_contour` refer to `closed_gaps` and `open_contours`
in the same report. Drawing-level entries identify missing units, duplicate
handles and undefined layers.

These kinds are newer than v0.5.0. Each has what a program needs to offer the correction beside the message:

| `kind` | Fields | What it says |
| --- | --- | --- |
| `outlines_taken` | `cut_layers`, `layers`, `outlines` | `layers` are cut too, though their names say nothing: `outlines` on them lie outside the parts of `cut_layers` or go round them |
| `border_left_out` | `layer`, `outlines` | a rectangle round finished parts is taken for the border of a page |
| `left_out_of_sheet` | `layers`, `lines` | closed lines inside a sheet outline that a choice of layers leaves out |
| `end_missing` | `shapes_complete` | the file lacks its proper end; if `false`, shapes may be missing |
| `thin_rings` | `parts`, `drawn_twice`, `narrowest_mm`, `widest_mm` | parts to offer `solid_parts` for |
| `same_outline` | `pairs`, `apart_mm` | parts on top of each other with the same outline |
| `fills_hole` | `pairs`, `apart_mm` | the first part of each pair fills a hole of the second: that hole drawn twice, or an inlay |
| `holes_twice` | `parts`, `apart_mm` | parts with a hole that is drawn twice, so that both lines are cut |
| `repeated_outlines` | `sources` | closed lines left out because they lie exactly on another one |
| `made_solid` | `parts`, `left_out`, `marks`, `absorbed`, `unchanged` | what `solid_parts` did; `absorbed` are no parts any more |
| `sheet_edge_twice` | `apart_mm` | the edge of a sheet is drawn twice, and its inner line left out |
| `scaled` | `factor` | the drawing is read at `factor` times its size |
| `too_many_points` | `source`, `points` | a part is left out, since it has more points than can be checked |

In a library, `parts`, `pairs`, `absorbed` and `unchanged` hold the ids of its parts.

Find each file's report at `imports[i].report` in the CLI library and MCP
`import_parts` result. In a browser project ZIP, open `project.json` and read
`library.imports[i].report`. Older JSON can omit `entries`. Rust reads that
field as an empty list, and TypeScript callers can use `report.entries ?? []`.

An import that finds no part still has its warnings and report. When
`import_dxf` or `import_svg` finds no closed part outline, or nothing to cut on
the chosen layers and colours, its error is an `ImportFailed`. Its `reason` tells
the two apart, and its `warnings` and `report` are those of the import when it
stopped: every warning, the `entries`, `open_contours`, layers and colours, and
for DXF the units. The error message is unchanged. It lists the first eight
warnings when no outline closes and all of them when nothing is selected.

```rust
if let Err(error) = import_dxf(&text, &options)
    && let Some(failed) = error.downcast_ref::<ImportFailed>()
{
    for open in &failed.report.open_contours {
        println!("{}: end gap {} mm", open.source, open.end_gap_mm);
    }
}
```

The CLI and MCP still report such a failure by its message only.

The development corpus produced 520 structured warnings. [Compatibility results for 440 drawings](../benchmarks/results/h2-import-entries-20261120/README.md).
