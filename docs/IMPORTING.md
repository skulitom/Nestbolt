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
endpoints, endpoint gap and a suggested repair tolerance when it is within the
1 mm limit. Larger gaps require editing the source drawing. If any selected
contour remains open, the UI, CLI and MCP reject the import without producing a
partial library. Exclude score/construction layers or repair the cut outlines
and import again. In an SVG, an open path lying on a part is not an error: it
is [artwork that moves with the part](#svg-scores-engraves-and-text-move-with-their-part),
unless it nearly closes. *On main after v0.7.0:* in a DXF, bend lines on the layer of the cuts are such open lines: when the browser app refuses one
for them, it offers **Engrave open lines on parts instead of cutting them, and import again**, which is the name
[`open`](#engraving-in-dxf-files) of the command line and MCP. Low-level geometry inspection still returns the
open-contour report. In the browser, a failed re-import removes those files' earlier parts
and clears the previous layout; unrelated files stay available.
The browser keeps the other drawings opened with such a file, and shows what was left
out, and why, until you repair it or choose **Leave it out**.

*From v0.6.0.* Open a drawing again in the browser after a change, and each part whose outline is still in it keeps
its quantity and settings, its locked places and its place on sheets already cut, wherever it is drawn now and whatever
its number. A part with another outline, or another name in a DXF, is not the one that was cut or locked: the import
messages name it, and its copies are nested as new ones. The same holds after a version that could not be imported: **Nest**
waits until the drawing is opened again or, *from v0.7.0*, until you choose **Leave it out**, which gives up the places
of its parts; a sheet that was cut with nothing else counts as unused again, so lower its **Count** if you set one. Parts with one outline, such as name tags, are told apart by their text and
engraving too, so a tag that is cut does not stand for one with another name in the same place. Text cannot be compared
with the lines that engrave it: when you choose engraving, or take it back, for a drawing that is open, a part counts as
the same one in its place in the drawing, or as the only one with its outline. The first text or engraving on a blank part
is not noticed after a version that could not be imported, or in an older saved project: take its **Already cut** mark back.
*From v0.7.0,* what the import messages say of parts that are gone, changed or no longer in place stays there while
you answer a question or apply import options, until the drawing is opened again or the boards are put together. They also name each part that has another
outline than the one whose number and quantity it takes over, as when a drawing of the same name comes from another folder.
A part that goes off the list with one of its layers has its quantity again once the layer is chosen again, unless the
drawing was opened again in between.

*From v0.6.0.* A drawing opened again also keeps the choices that its parts were imported with: engraving, cut
layers and colours, and sheet layers. A kept pocket stays a pocket. The answer about its size holds while a part of the new
version has the size that it gives; otherwise the app asks again. With several boards, each has its own choices, and a
saved project keeps them; put together again, the boards engrave what any of them did, and cut layers that they chose
differently are chosen automatically. A chosen layer or colour that a version does not have is left out until one has it
again. The import messages name it, as well as a layer or colour that is new beside the cut layers or colours that you
chose, since nothing on it is cut, and shapes outside every part when a layer is engraved, since they are in no file.
**Use automatic selection** clears the choices of a file.

*From v0.6.0.* Two drawings that differ only in their ending, such as `plate.svg` and `plate.dxf`, can be open
together in the browser: the parts of the second are called `plate.dxf-1` and so on. The command line and MCP refuse such a pair; rename one file.

Libraries and CLI/MCP responses include an `imports` entry per file (MCP responses
from v0.6.0 omit empty fields):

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
10.35 mm. The import says when a size is a guess and gives the largest part at both
scales; the browser asks which is right. To choose 72 yourself, use
`--svg-user-unit-mm 0.352778` (MCP `svg_user_unit_mm`, npm `svg_user_unit`), or save
the drawing with its page size in mm. A page size in mm, inches or another real unit
is always used as it is. In the report, `units.likely_mm_per_unit` is the other scale
when the drawing looks like one from Illustrator, or like a DXF in inches. Versions up
to v0.5.0 do not warn, and do not apply the option to a page in pixels.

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
DXFs use their `$DWGCODEPAGE` setting, and Windows-1252 when it is absent;
DXF R2007 and later use UTF-8. *From v0.7.0,* AutoCAD's older names `GB2312`, `BIG5`, `KSC5601` and `DOS932` are
read too, and so is an older DXF in UTF-8 that names no code page, if it has Chinese, Japanese or Korean letters. In any
other drawing without a code page such names come out as wrong letters. An import message then shows one name that has
two letters in a row beyond ASCII, except in a drawing that also writes such letters as `\U+` escapes. If the name looks
wrong, save the drawing as DXF 2007 or later. DXF Unicode escapes are decoded too, so non-ASCII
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

*From v0.6.0.* Drawings imported together may have their cut outlines on different layers. Name them all: each file
uses those that it has, and a warning names the ones it lacks. A layer that no file has is refused, and so is a file with
none of them.

The browser shows a per-file list of layers and colours with entity counts,
including ignored entities. Automatic selection prefers layer names containing
`cut`, `outline` or `profile`, but not a layer called `OFFCUT`; otherwise it uses closed contours. *From v0.7.0,* when a DXF has no such name and
closed outlines of one layer are cut out of parts drawn on another, a message names their layers, since they may be
engraving or pockets. The browser asks, and offers **Keep … on the part** for a layer that no part is drawn on. Layers
named for holes, such as `HOLES` or `INNER`, need no message. *On main after v0.7.0,* the same question comes for marking on
the layer of the cuts that only its colour tells apart: when a closed outline in another colour than its part is cut out of
it and has further outlines inside, those become parts of their own, and the message names the colour. The browser offers
to keep that colour on the part. Plain holes in another colour need no message, and once
you choose cut colours there is none.

*On main after v0.7.0,* there is a question whenever closed shapes lie inside a hole of another part of a DXF and so became parts of their own,
also if no colour or layer of its own tells the outline around them from the cuts. It names those parts. Small
parts drawn in the waste of a large one look the same, so nothing changes until you answer. **They are parts** leaves the list as
it is. **Keep the outline on the part** engraves the outline, with any line that doubles it, and the shapes inside become holes of
the part: right for marking, and for a countersink drawn as two circles. A shape inside that has holes itself is engraved too,
and its holes are cut.

- The answer is for the whole drawing. With several such outlines the button says how many it keeps, and the app names
  every part that the answer takes off the list. If only some are marking, give the marking a layer or colour of its own in the
  drawing: then it has its own question, which comes first.
- If whole parts are drawn inside one border on the layer and in the colour of the cuts, neither answer is right, since the border is
  taken for a part and the parts for its holes. Delete the border in the drawing, or choose the layers or colours to cut.
- Letters in the colour and on the layer of the cuts need another colour: the inside of an *O* would be cut out as well.
- An outline that touches or crosses a hole or the edge of its part is neither cut nor engraved, and a message says so.

This question does not come once you choose the layers or colours to cut; the one about a colour still comes with chosen layers.
An SVG drawing gets none of these three messages, and its shapes inside a hole are parts.

*On main after v0.7.0,* what the browser asks about a drawing stays until you answer, also while you open other drawings, and a
saved project still says it: to keep something on the part then, open the drawing again. An answer imports only its own drawing
again. The part that stays keeps its quantity, and the other drawings keep theirs; a part that you took off the list stays off.
**Not needed** leaves out layers that are not cut. To change an answer later, open the drawing again and use **Layers and colours**.
A part that lies inside what you keep becomes a hole: the import messages name it with its copies, unless the question had said that
such shapes became parts and you changed nothing for it. That all marks of a drawing are in its files stands under **Show all
import messages** only.

Choose individual
layers or colours and press **Apply import options**. Choices apply per file;
when both filters are set, an entity must match both. **Use automatic selection**
clears the filters. The inventory is available even if every outline is open.

CLI equivalents are `--layers CUT,PROFILE` and `--colors 7` for DXF ACI colour 7,
or `--colors '#000000'` for RGB black. MCP accepts `layers: ["CUT", "PROFILE"]`
and `colors: ["7"]` or `colors: ["#000000"]`. DXF ACI entries are reported as
`aci:7`; RGB colours are normalized to lowercase six-digit hex. Layer names match
without case sensitivity. Unknown choices name the available alternatives.

DXF counts include expanded block instances and each INSERT. Layer-0 children
inherit the insertion layer; BYBLOCK and BYLAYER colours are resolved before
selection. Block base points, rotation, scale and the negative-Z INSERT extrusion
are applied to the source curves. *On main after v0.7.0,* a block is found whatever the capitals of its name: an INSERT
of `Slot` places the block `SLOT`, unless there is one of exactly that name. MINSERT repeats the block along its rotated
row and column axes. Scaling changes each copy's geometry. Grid spacing stays
in drawing units. A zero count or zero spacing makes one copy on that axis.
Expansion across nested block instances and arrays is limited to one million
records per drawing. Split a larger drawing into smaller jobs before importing.
*On main after v0.7.0,* a `POLYLINE` without its closing `SEQEND`, as LightBurn's **Convert Arcs to Lines** writes many, ends at the next
outline, line or text. It requires a corrected export where corners can be missing: in a file that breaks off, with something unknown between
its vertices, or with fewer than two of them. Text,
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

*From v0.6.0.* DXF exports hold only cuts unless you name the engraving layers:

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
| `around-holes` | *on main after v0.7.0:* closed outlines in a DXF part that have further ones inside, on any layer and in any colour | `ENGRAVE-AROUND-HOLES` |

Give several with commas: `--engrave-layers text,open`. Other closed shapes in the colour and on the layer of the cuts
are holes: give them another colour in the drawing to engrave them.

Lines, curves and text named this way are never cut. They move and turn with the part they lie on, by the rule above, and are
written to a layer of the same name in DXF exports, before the cuts, and to the
`ARTWORK` group in SVG exports. Each engraving layer gets a colour of its own that no cut has,
so check that your laser software marks that layer or colour and does not cut it. A layer keeps the colour of
the drawing, in a standard shade, if it can. It gets another if a cut has one like it, or if it was blue or red:
DXF exports have shared cuts in blue and lead-ins in red. It never gets the drawing colour of another engraving layer.
Things to know:

- Text is drawn as single lines (from v0.6.0 in DXF files without splines and ellipses, which some laser software
  cannot read), with its position, height, angle and alignment: `TEXT` and plain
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
- Text, lines and images on the parts of an SVG drawing that you do not name stay in the SVG exports and are
  missing from the DXF ones. From a DXF drawing they are missing from both. The import warns about text, and the summary of a nest counts the parts concerned.
- Contents of drawing layer `0` are written to `ENGRAVE`. A layer called `CUT`, `COMMON`, `LEADIN` or
  `SHEET` cannot be engraved, since exports write cuts and sheets there.
- The search never turns a part with engraving over. `quote` gives the length of its
  score and engraving lines, and counts their time once it has a speed for them: `--mark-speed` in mm/min
  (`mark_speed_mm_per_min`). Filled engraving takes longer than its lines.

The same option is for pockets and drill holes on a CNC router: name their layers, and they stay on layers of their
own, apart from the cut-out, for your CAM program to give each its tool and depth. Circles stay circles.

### Left and right pairs

*From v0.6.0.* When only the left side of a cabinet is drawn, name its part id to get the right one too:

```sh
nestbolt import cabinet.dxf --engrave-layers POCKET,DRILL --mirrored-copies cabinet-1 --output library.json
```

MCP's `import_parts` and the npm package call this `mirrored_copies`. It adds the part `cabinet-1-mirrored`, with its
own quantity in the request, and with the pockets, drill holes and engraving where they belong. Text that Nestbolt
draws stays readable; text that is shapes in the drawing is reversed. Import once without the option to see the ids.
This is not `allow_mirror`, which lets the search turn copies of a part over to save material, in any number.
A sheet drawn in the same file stays as it is drawn.

### Part names from the drawing

For quantities from a spreadsheet, see [From an order to a cutting list](ORDERS.md).
Use the template's part IDs when a drawing contains several designs.

*From v0.6.0.* A DXF part takes its name from the drawing's own text: the largest line on the part, or else the
closest one beside it, up to three times its height away. Sizes such as "300 mm" name nothing, and neither does a text
about as close to two parts. It is a guess for people to go by: parts keep their ids, and cut files don't contain it.

*On main after v0.7.0.* An SVG part takes the Inkscape label of its outline, or else the label or id of the closest group
around it that holds no other part. So `--quantity side=4` works for the only part of a group called `side`. The id of an
outline and the name of a file work as before, and come first. A group's name does not count when a drawing program can
have given it (`g101`, `Layer 1`, `XMLID_5_`), when it only says what a layer is for (`CUT`, `Holes`), or when it is a single
letter. When the drawing is opened again, a part is found as before, whatever its groups are called then.

### Several boards in one drawing

*From v0.6.0.* When a drawing has its outlines on two to six cut layers, such as `18MM_CUT` and `6MM_CUT`, the
browser app asks whether they are different boards. **Nest each layer on its own sheets** gives each a tab with its own
parts, sheets, settings and result; the next board starts with the sheet size, margin and spacing of the one before it.
Downloads carry the board's name. **Download all sheets (ZIP)** has the sheets of every board that is nested, and the app
names the boards that are not; one saved project keeps them all. Keep pockets and engraving before you split.

Import a corrected drawing on each board that it changes. The board on screen takes its own layer from it, and layers
that no board is for; the others keep the parts they have. When the newer drawing has other outlines for one of them,
the app says so and names the parts. Engraving alone is not compared. A drawing with nothing on the board's own layer
comes whole, such as a small part for whichever board is on screen, except for a layer that its own board already has
from it; imported on two boards, it is cut for each. **Put all parts together again** keeps every part on every list: a
part whose id is taken by a different part gets the next free number, and the same part on two boards becomes one, with
the copies of both.

Locked parts and sheets marked **Already cut** stay as they are when you split the parts or put them together, and so they
do in a project saved before the next nest. A sheet that is cut with parts of several layers shows that they are one
board, so the app does not split them. The parts together have the sheet sizes of the board on screen; a sheet cut from
another size is added to the sizes, with a count that leaves none of it to nest on. Where the two boards turn or mirror
a part by different rules, its copies stay two parts. The rest has to be nested again.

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
| SKELETON | C09 | `#0000a0` | 172 |
| OFFCUT | C10 | `#a00000` | 12 |
| SHEET | T1 | `#f36926` | 30 |
| DEFECT | T2 | `#0c96d9` | 150 |

SHEET, and DEFECT for a sheet's damaged areas (from v0.6.0), are only drawn when the sheet outline is asked for, and OFFCUT
(after v0.7.0) with an [offcut line](OFFCUT_LINE.md), SKELETON (after v0.7.0) with [skeleton cuts](SKELETON_CUTS.md).

*From v0.6.0.* An outline of lines and circular arcs is one polyline (`LWPOLYLINE`), so CAM software does not
have to join its edges, and a full circle is one `CIRCLE`. Outlines with splines or elliptical arcs are still written
piece by piece, with ends that meet.

*From v0.6.0.* Some older cutting software cannot read splines or ellipses. For it, DXF files can have circular
arcs and lines in their place, within 0.01 mm of the drawing: tick **Only lines and arcs in the DXF files** in the
browser app, add `--dxf-arcs` to `nestbolt nest` or `nestbolt export`, or set `"dxf_arcs": true` in the request.
Drawn lines and circular arcs stay exact, SVG files keep the drawn curves, and gaps between parts can shrink by up to
0.02 mm.

*From v0.6.0.* DXF files are in millimetres and say so. For software that ignores the unit and takes the numbers as
inches, tick **DXF files in inches** in the browser app (shown while its lengths are in inches), add `--dxf-inches` to
`nestbolt nest` or `nestbolt export`, or set `"dxf_inches": true` in the request. Offcut drawings of that run are then in
inches too. Requests, reports and SVG files stay in millimetres.

DXF export is now AutoCAD 2007 (`AC1021`). Entities use BYLAYER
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
when a boundary is unnecessary.

The core exporter can accept already-computed COMMON and LEADIN review paths,
preserving open endpoints. Their generation and user-facing controls belong to
N4/N5 and are not implemented by this palette change.

The [ten-file native check](../benchmarks/results/h2-lightburn-20261013T195848Z.md)
records sizes and palette assignments, including a small LightBurn spline-size
display discrepancy whose saved geometry remains exact within native precision.
These are initial N1 capabilities. Full corpus fidelity and 10,000-case property
testing still need their H2 evidence. The frozen corpus and held-out partition
must not change in response to these tests.


## Sheet outlines in pre-arranged nests

Importing a drawing offers closed boundaries on its `SHEET` layer separately
from the cutting parts. The availability message and `sheet_outlines` list give
each outline an ID, measured size and original position. Discovery does not
change the chosen cutting layers or automatically replace your stock.

In the browser, select **Imported sheet outline** for the required sheet size.
The **Remnant outline** file picker also prefers `SHEET` over `CUT`, so parts
already placed on a sheet do not become holes in the stock. For another layer
name, tick it under **Sheet outline layers**, apply the import options, then
choose the resulting outline. Several separate stock outlines are offered
individually; the file picker asks you to choose rather than guessing.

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
`estimate_sheets`. `from_import` resolves against the same part library. A drawing
that is only the sheet, such as a leftover on layer 0, imports as a part: give that
part's id (from v0.6.0). It is then not cut unless `parts` names it. `"turn_degrees": 90` turns the drawn sheet
counterclockwise, for example to line up a leftover's grain with the other sheets (from v0.6.0).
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
shared sheet importer; it cannot be combined with `from_import`. Without a width and
height, the sheet is the rectangle around the outline.

The shared WebAssembly `import_sheet` entry point returns
[`SheetImport`](../schemas/sheet-import.schema.json), including selected outlines,
import warnings and the layer/colour/gap report. Plain remnant drawings without
a `SHEET` layer still use their closed outlines.


## Editable LightBurn projects

Open one `.lbrn` or `.lbrn2` project in the browser. Groups remain rigid units, with all
separate components shown in the preview. Layer modes, output flags and kerf
values are displayed; kerf does not change part spacing automatically. Choose
quantities, rotations, mirroring and sheet sizes as usual. Download one
`<project>-sheet-<k>.lbrn2` per sheet, all sheets as a ZIP, or a Project ZIP that
also retains the original XML and nesting request. The T1 sheet outline is on
by default and can be turned off. The preview shows collision footprints;
exports retain editable text, images, curves and project settings.

Up to v0.7.0, `<k>` counts the files from 1, so the files of `sheet-0` and `sheet-1` end in `-sheet-1` and `-sheet-2`.
The count follows the list of sheets, which changes once one is **Already cut**: a new sheet can then get the name of the
file that was cut.
*On main after v0.7.0,* the file has the sheet's own name, as the app and the cutting list show it: `<project>_sheet-0.lbrn2`
is `sheet-0`, and stays so when other sheets are cut or added. The `_` tells these files from the earlier ones,
so a job that was half cut with v0.7.0 can go on. Delete its old `-sheet-<k>` files that are not cut yet before you download
again: `flange-sheet-1` and `flange_sheet-1` are different sheets.
`<project>` keeps the letters of every script, as in `法兰盘_sheet-0.lbrn2`,
where each of them was a dash before; spaces, ASCII signs and invisible characters still become dashes.
The CLI and MCP name the files the same way.

CLI accepts the original project directly:

```powershell
nestbolt nest --library drawing.lbrn2 --request request.json --out-dir nested --seconds 30
nestbolt export --library drawing.lbrn2 --request request.json --layout nested/layout.json --out-dir without-outline --sheet-outline false
```

`nestbolt import drawing.lbrn2 --output library.json` also works. The library
keeps the source XML, and nesting/validation re-derive geometry from it rather
than trusting editable cached preview polygons. Files from different projects
cannot be combined because their layer settings may conflict. SVG/DXF layer,
colour, gap, sheet and engraving layer overrides must be cleared for LightBurn imports.
The editable export is a LightBurn project. Enabling lead-in allowances also
writes separate SVG/DXF cutting files with the selected contour starts and
the LEADIN review paths. See [lead setup](LEAD_INS.md).

Legacy `.lbrn` projects export as modern `.lbrn2`: compact path data is added,
while the original path elements, attributes and comments are retained. Native
LightBurn checks confirm that the retained legacy data does not duplicate cuts.
The source stored in the library or Project ZIP remains unchanged.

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

A part whose outline crosses or touches itself is left out with an
`outline_crosses` entry. From v0.6.0 the entry and its sentence say where, as
`at_mm`: the first such place, in the same coordinates as the parts (Y up). It is
absent when a ring crosses another ring instead. The browser app lists these
parts beside the drawing and again beside the result. From v0.6.3, `nest`
of the command line and the MCP server also counts them for each drawing, in the
summary and in the report's `skipped_at_import`.

*On main after v0.7.0,* they also name the blocks (DXF) and the `<use>` references (SVG) that a drawing uses and does
not define, in the summary and in the report's `undefined_blocks`. Whether such a block held parts cannot be known. A
CAD program leaves them out when a drawing refers to another file: bind the reference, or explode the block, and export again.

Sources refer to the effective DXF layer or SVG group. A single SVG entity can
also carry its original `id`. Grouped warnings carry a count. For a joined
contour, the source follows its first contributing piece. Retained overlap
pairs carry one source per counted pair. The zero-based indices in
`gap_closed` and `open_contour` refer to `closed_gaps` and `open_contours`
in the same report. Drawing-level entries identify missing units, duplicate
handles and undefined layers.

Find each file's report at `imports[i].report` in the CLI library and MCP
`import_parts` result. From v0.6.0 the MCP result leaves out `entries`, whose sentences
it has in `warnings`, and everything empty; the library file at `library_path` has it all.
In a browser project ZIP, open `project.json` and read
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
