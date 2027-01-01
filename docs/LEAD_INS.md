# Lead-in allowances

Enable **Lead-in allowances** in the browser settings, add `lead_in` to the
CLI/MCP request, or pass `nest --lead-in --kerf 0.2`. Leads reserve space and set
contour starts; the exported red **LEADIN** paths are for review. The cutting
program generates the actual leads.

```json
"lead_in": {
  "kerf_mm": 0.2,
  "length_mm": 3.0,
  "style": "arc",
  "outer_angle_degrees": 45.0,
  "hole_angle_degrees": 90.0
}
```

Only `kerf_mm` is required. Defaults are length 3 mm, style `line`, outer angle
45° and hole angle 90°. Kerf must be positive (maximum 1000 mm); length must be
0.5–50 mm; angle magnitudes must be 0–90° with at most two decimal places.
Arc length follows LightBurn:
`radius = length / abs(angle in radians)`, with a straight limit at zero angle.
This replaces the original fixed-radius assumption under
[plan decision 3](PLAN_V1_1.md#10-reviewed-decisions).

The CLI overrides are `--lead-length`, `--lead-style line|arc`,
`--lead-outer-angle` and `--lead-hole-angle`. Supply them with `--lead-in` and
`--kerf`. `--common-line` can be enabled together with leads; both features must
use the same physical kerf. The browser keeps their kerf controls synchronized.

## Placement and reports

The search reserves both possible cutting directions, including the half-kerf
stroke and a pierce disc whose diameter is twice the kerf. It uses enlarged
collision geometry but scores original part area. Lead waste never counts as
useful part area in either fill mode. The final report recomputes stock use and
the trailing offcut from original parts plus the actual final lead footprints.

Starts prefer outer convex corners, then long straight edges, then curves.
Hole starts favour a long straight edge or a point toward the interior of a
smooth hole. Leads shorten in trials down to 0.5 mm. Each trial rounds its length
down to 0.1 mm before constructing the path, matching LightBurn 2.1.01's native
length field. The reported setting describes the actual reserved lead. Each
placed contour has one reservation or an explicit flag; a flag means the tested candidates did
not fit, not a proof that every conceivable start is impossible.

After placement, each copy is checked against stock, other copies and leads.
Starts on that copy's actual common-line segments are excluded and tried again.
Unused initial reservations remain conservative obstacles when choosing new
starts; this can flag a contour whose space could be recovered by moving parts.
Existing valid layouts can also acquire leads by reselecting starts, shortening,
or reporting flags. Standalone export recomputes this plan from the source
request and layout, rather than trusting saved report JSON.

The final validator derives contour coverage from the original job. Every placed
contour must have exactly one allowance or a nonempty explicit flag. It evaluates
the original line, quadratic/cubic Bézier or elliptical-arc start independently,
checks both reserved lead endpoints against it within 0.000008 mm, and rebuilds
the original material boundary to 0.0001 mm. Each lead and pierce must clear its
own material as well as other copies, leads and usable stock. The ordinary
half-kerf cut at the attachment remains permitted. Coverage includes flags;
it does not certify that a flagged contour has a safe lead.

`report.json` and MCP/browser results include `lead_in` with options, expected,
reserved and flagged contour counts, and one record per placed copy. Each record
lists source contour indices, exact start parameters, actual lengths, shortened
status, analytic paths for both directions, flags and world-space bounds. Indices
are zero based in JSON; the browser displays copy and contour numbers starting
at one. Browser previews draw one lead direction in red and include all reserved
space in the offcut extent.

`lead_in.validation` includes independently derived `coverage` counts and
`source_checked: true`. The kernel's older partial footprint API explicitly
returns `coverage: null` and `source_checked: false`; it is not the final export
check. [Source-validation evidence](../benchmarks/results/h6-lead-source-checkpoint-20261015.md)
includes adversarial attachments, missing decisions, inward leads and curved
neighbours that extend beyond their search polygons.

Validate a public request including its leads with:

```sh
nestbolt validate --library library.json --request run/request.json --layout run/layout.json
```

`validate --job ... --layout ...` remains the polygon-job checker; it has no
lead settings. MCP `validate_layout` and browser validation use the request,
return the final lead report and include reserved space in material metrics.

## LightBurn setup

1. Use millimetres when entering these settings. Keep **Choose best starting point**
   off. Both cutting directions have reserved space, so the checked coupons
   allowed **Choose best direction**.
2. Disable output for **LEADIN / C02**. It shows the allowance; it is not another
   cut to run. Disable the sheet-outline layer too. SVG/DXF sheet colours can map
   to C05 in LightBurn; colour alone does not guarantee a Tool layer.
3. Configure native leads with the reported style and length. Outer angle signs
   are positive and hole angle signs negative. The angle fields above are
   magnitudes. Keep lead-out and overcut off; those paths are not reserved.
4. Assign separate cut settings to contours with different angles or lengths.
   In particular, the defaults use different outer and hole angles. Apply every
   shortened length from the report. For flagged contours, disable that native
   lead or adjust its start manually and inspect the result.
5. Review the native preview before cutting. Automatic start changes, new lead
   settings, added overcut or moved geometry invalidate the checked allowance.

The [three searched native coupons](../benchmarks/results/h6-lead-planner-checkpoint-20261015.md)
verified line/arc previews and 24 contour starts in LightBurn Pro 2.1.01. Each
coupon used one angle for outer and hole contours. The separate-layer workflow
for different defaults and shortened lengths is now checked in the
[mixed-settings native follow-up](../benchmarks/results/h6-lead-settings-checkpoint-20261015.md):
3.0 mm outer leads at +45°, 1.7 mm straight or 1.2 mm arc hole leads at −90°,
and native leads off for the two flagged tiny holes. After importing, ungroup
the contours and assign the different settings to separate layers. The cut
outlines and starts remained unchanged within 0.00000224 mm in both saved projects.

## Current scope

SVG/DXF cutting parts and original LightBurn cutting paths are supported. Rigid
groups can contain disconnected pieces, holes and nested islands. Contour indices
visit each component's outer boundary and holes, followed by open cuts. Open cuts
retain their source path and receive an explicit flag; no automatic lead or start
change is applied to them. Engraving, cached text on engraving layers, images and
their protected bounds never become cutting contours.

For a LightBurn source, enabling leads exports three files per sheet:

- `<name>-sheet-<k>.lbrn2` preserves the editable project, including original
  starts, child shapes and layer settings; only the existing placement/sheet
  changes apply.
- `<name>-sheet-<k>-cuts.svg` and `.dxf` carry the original cutting curves with
  checked starts and the LEADIN review layer. They do not carry engraving,
  images or the project's operation settings. Apply the setup above to these files.

*On main after v0.7.0,* these names are `<name>_sheet-<k>.lbrn2` and `<name>_sheet-<k>-cuts.svg` and `.dxf`, where `sheet-<k>` is
the sheet's name in the app and the cutting list. See [editable LightBurn projects](IMPORTING.md#editable-lightburn-projects).

Use the cutting file for the cut pass and retain the project for its editable
artwork. If combining them in CAM, disable the project's duplicate cut paths.
The browser offers all three downloads and includes them in its ZIP exports;
CLI/MCP default exports do the same. An explicit format still selects one file
type. Sheet outlines default on for LBRN2 and off for cutting files.

This follows [reviewed decision 4](PLAN_V1_1.md#10-reviewed-decisions). Incomplete
uncached text and mixed fixed/active groups retain their existing import errors.
Native common-line cutting is still separate: import SVG/DXF cut parts for that
mode. Material-cost measurements on the common-line development set remain
unfinished. These controls are a development checkpoint, not completion of H6
or a new quality claim.
