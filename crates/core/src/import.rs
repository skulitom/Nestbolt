//! SVG and DXF import into exact source contours and nesting polygons.
//!
//! Geometry is converted to millimetres in a Y-up frame. Each closed outer
//! contour becomes one physical part, with the contours directly inside it as
//! holes; islands inside holes are parts of their own. Open paths are chained
//! end to end; anything still open is reported and skipped. Nesting polygons
//! are chord flattenings within `tolerance` of the exact curves; callers widen
//! clearances by that tolerance so the true curves keep the requested gaps.
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::f64::consts::{PI, TAU};

use anyhow::{Context, Result, bail, ensure};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::curves::{
    Affine, Contour, Point, Segment, bounds, contains, contains_reach, signed_area,
};

mod artwork;
mod bounds_tree;
mod cleanup;
mod diagnostics;
pub(crate) mod engraving;
mod labels;
mod lettering;
mod nurbs;
mod selection;
use diagnostics::{Diagnostics, Origin};
pub use diagnostics::{ImportEntry, ImportSource, SkipReason};
mod svg_style;
mod svg_viewport;
mod text;
#[cfg(feature = "search")]
pub(crate) use artwork::StoredArtwork;
pub use artwork::{ArtworkElement, PartArtwork};
pub use cleanup::Cleanup;
pub use selection::Channel;
use selection::{Drawing, DrawingEntity};
pub use text::{decode_drawing, other_format};

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    /// Maximum distance between an exact curve and its nesting polygon, in mm.
    pub tolerance: f64,
    /// Millimetres per SVG user unit, and pixel, when the document gives no size
    /// in mm or another real unit. CSS pixels (25.4 / 96 mm) by default; Adobe
    /// Illustrator counts 25.4 / 72 mm.
    pub svg_user_unit: f64,
    /// Millimetres per DXF drawing unit when `$INSUNITS` is absent or unitless.
    pub dxf_unit: f64,
    /// Explicit repair of larger gaps, in mm (off by default, at most 1 mm).
    /// The silent join threshold remains 0.005 mm regardless of curve precision.
    pub close_gaps_mm: Option<f64>,
    /// Explicit layer names; None uses cut/outline/profile names, then all contours.
    pub layers: Option<Vec<String>>,
    /// Explicit DXF ACI numbers ("7" or "aci:7") or SVG/DXF RGB colours.
    pub colors: Option<Vec<String>>,
    /// Stock-outline layers to offer separately in a part library. None detects
    /// the SHEET layer; an empty list disables stock-outline discovery.
    pub sheet_layers: Option<Vec<String>>,
    /// Layers of lines and text to engrave, or their colours (`#0000ff`,
    /// `aci:5`): never cut, moved with the part they lie on, and written to a
    /// layer of the same name in DXF exports, `ENGRAVE-WAS-0000FF` for a colour.
    /// `text` names all text, on `ENGRAVE-TEXT`, whatever its layer and colour,
    /// and `open` the open lines lying on a part, on `ENGRAVE-OPEN`. In a DXF,
    /// `around-holes` names the closed outlines in a part that have further ones
    /// inside, on `ENGRAVE-AROUND-HOLES`: what lies inside is a hole of the part.
    pub engrave_layers: Option<Vec<String>>,
    /// Keep text on engraving layers as text, for the laser software to set in a
    /// font of its own. Otherwise it is drawn as single lines, which every
    /// program reads alike.
    pub live_text: bool,
    /// Part ids (`<file stem>-<n>`) to add a mirror image of, as the part
    /// `<id>-mirrored`: a left side also gives the right one. For a
    /// [`Library`](crate::project::Library); importing one file or a sheet ignores it.
    pub mirrored_copies: Option<Vec<String>>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            tolerance: 0.005,
            svg_user_unit: 25.4 / 96.0,
            dxf_unit: 1.0,
            close_gaps_mm: None,
            layers: None,
            colors: None,
            sheet_layers: None,
            engrave_layers: None,
            live_text: false,
            mirrored_copies: None,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct ImportedPart {
    pub id: String,
    /// Source element id, layer or block, for the user's reference.
    pub source: String,
    /// The text that names the part in a DXF drawing: on it, or beside it. In an
    /// SVG, the label of its outline or the name of a group with this part only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    pub outer: Contour,
    pub holes: Vec<Contour>,
    /// Counter-clockwise outer and clockwise holes, flattened within tolerance.
    pub polygon: nestbolt_validator::Polygon,
    pub area: f64,
    pub bounds: [f64; 4],
    /// SVG only: contour colours and the elements lying on the part, for SVG
    /// exports. None when the part has black outlines and nothing else.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artwork: Option<PartArtwork>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Import {
    pub parts: Vec<ImportedPart>,
    pub warnings: Vec<String>,
    pub report: ImportReport,
}

/// Why an import found no part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FailureReason {
    /// The selected geometry holds no closed, nonzero-area outline.
    NoClosedOutlines,
    /// The chosen layers and colours hold nothing to cut.
    NoCuttingGeometry,
}

/// The error of an import that found no part, with every warning and the report
/// as they stood when it stopped. Reach it with
/// `anyhow::Error::downcast_ref::<ImportFailed>()`. Its message lists the first
/// eight warnings (`NoClosedOutlines`) or all of them (`NoCuttingGeometry`).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ImportFailed {
    pub reason: FailureReason,
    pub warnings: Vec<String>,
    pub report: ImportReport,
}

impl std::fmt::Display for ImportFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.reason {
            FailureReason::NoClosedOutlines => write!(
                f,
                "no closed part outlines found; repair the cut outlines or re-export the drawing with closed, nonzero-area geometry; {}",
                self.warnings[..self.warnings.len().min(8)].join("; ")
            ),
            FailureReason::NoCuttingGeometry => {
                let names = |channels: &[Channel]| {
                    channels
                        .iter()
                        .map(|c| c.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                write!(
                    f,
                    "no cutting geometry selected; choose a layer/colour containing closed outlines or convert text to paths. Layers: {}; colours: {}. {}",
                    names(&self.report.layers),
                    names(&self.report.colors),
                    self.warnings.join("; ")
                )
            }
        }
    }
}

impl std::error::Error for ImportFailed {}

pub const SILENT_JOIN_MM: f64 = 0.005;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Gap {
    pub source: String,
    pub from_mm: Point,
    pub to_mm: Point,
    pub size_mm: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct OpenContour {
    pub source: String,
    pub start_mm: Point,
    pub end_mm: Point,
    pub end_gap_mm: f64,
    /// None means the endpoints exceed the 1 mm automatic repair limit.
    pub suggested_close_gaps_mm: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct UnitReport {
    pub declared: bool,
    pub mm_per_unit: f64,
    pub largest_dimension_in_drawing_units: Option<f64>,
    pub possible_inches: bool,
    /// The scale the drawing more likely has when it declares none: inches for
    /// a small DXF, 72 units to the inch for an SVG from Adobe Illustrator.
    #[serde(default)]
    pub likely_mm_per_unit: Option<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ImportReport {
    /// One structured diagnostic for each import warning, in the same order.
    #[serde(default)]
    pub entries: Vec<ImportEntry>,
    pub silent_join_mm: f64,
    pub close_gaps_mm: Option<f64>,
    pub closed_gaps: Vec<Gap>,
    pub open_contours: Vec<OpenContour>,
    #[serde(default)]
    pub layers: Vec<Channel>,
    #[serde(default)]
    pub colors: Vec<Channel>,
    #[serde(default)]
    pub selection_mode: String,
    #[serde(default)]
    pub cleanup: Cleanup,
    #[serde(default)]
    pub units: Option<UnitReport>,
    /// Outlines that can be engraving, but were cut out of parts. A field, not
    /// one of `entries`: versions before it read a report that has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes_from_other_layers: Option<OtherLayerHoles>,
    /// Outlines that can be marking, but were cut out of parts and took what
    /// lies inside them along.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub splitting_colors: Vec<SplittingColor>,
    /// Outlines that took what lies inside them along as well, and that neither
    /// a colour nor a layer of their own tells apart from holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outlines_around_parts: Option<OutlinesAroundParts>,
    /// A name from a DXF before R2007 that names no code page: read as
    /// Windows-1252, it can have the wrong letters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guessed_name: Option<String>,
}

/// Closed outlines that an automatic DXF selection cut out of parts drawn on
/// another layer, where no layer name settles which lines are cut: holes, or
/// engraving and pockets that would spoil the part.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OtherLayerHoles {
    pub holes: usize,
    /// The layers of these outlines.
    pub layers: Vec<String>,
    /// Those of `layers` that parts are drawn on too: engraving all of such a
    /// layer would lose or open a part's outline. After twenty layers that need
    /// a full check, the others that do are listed unchecked.
    pub shared: Vec<String>,
}

/// A colour of closed outlines that a DXF import cut out of parts drawn in
/// another colour on the same layer, although further outlines lie inside them.
/// Those became parts of their own: a hole with parts in it, or marking that
/// only its colour tells apart, which broke the part up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SplittingColor {
    /// As in the report's `colors`, and its `#rrggbb`.
    pub color: String,
    pub rgb: String,
    /// The outlines of this colour that have others inside.
    pub outlines: usize,
    /// All other holes in this colour, those inside the outlines included:
    /// engraving it would keep them too.
    pub holes: usize,
    /// Whether engraving all of it could lose a part or open an outline that is
    /// drawn in it too. After twenty layers and colours that need a full check,
    /// the others that do are counted as such unchecked.
    pub shared: bool,
}

/// Closed outlines that an automatic DXF selection cut out of parts although
/// further outlines lie inside them, which became parts of their own: small parts
/// drawn in the waste of a large one, or one part that marking broke up. Only those
/// that no colour and no layer of their own tells apart: `splitting_colors` and
/// `holes_from_other_layers` name the others.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OutlinesAroundParts {
    pub outlines: usize,
    /// The ids of the parts inside them.
    pub parts: Vec<String>,
    /// All such outlines, those that a colour or layer tells apart included:
    /// `around-holes` engraves every one.
    pub taken: usize,
}

impl ImportReport {
    /// What the report's fields beside `entries` say to the person who imports.
    pub fn notes(&self) -> Vec<String> {
        let list = |layers: &[String]| {
            let names: Vec<String> = layers.iter().take(8).map(|l| format!("{l:?}")).collect();
            let more = match layers.len() - names.len() {
                0 => String::new(),
                n => format!(" and {n} more"),
            };
            let noun = if layers.len() == 1 { "layer" } else { "layers" };
            format!("{noun} {}{more}", names.join(", "))
        };
        let mut notes = vec![];
        if let Some(name) = &self.guessed_name {
            notes.push(format!(
                "the drawing names no code page, so names such as {name:?} may have the wrong letters. If they look wrong, save the drawing as DXF 2007 or later and import that"
            ));
        }
        if let Some(found) = &self.holes_from_other_layers {
            let (count, are) = match found.holes {
                1 => ("1 closed outline".to_owned(), "is"),
                n => (format!("{n} closed outlines"), "are"),
            };
            let way = if found.shared.is_empty() {
                "choose their layer for engraving (--engrave-layers, or engrave_layers in MCP)"
                    .to_owned()
            } else {
                format!(
                    "give them a layer of their own in the drawing, since parts are drawn on {} too",
                    list(&found.shared)
                )
            };
            notes.push(format!(
                "{count} on {} {are} cut out of parts drawn on another layer. No layer name settles which lines are cut, so every closed outline is. If these are engraving or pockets, {way}. If parts are drawn inside a frame, choose the layers to cut",
                list(&found.layers)
            ));
        }
        // What the last note says helps where a colour is shared.
        let splitting: Vec<_> = (self.splitting_colors.iter())
            .filter(|c| !c.shared || self.outlines_around_parts.is_none())
            .collect();
        for found in splitting.iter().take(8) {
            let color = &found.color;
            let (outlines, are, inside) = match found.outlines {
                1 => ("1 closed outline".to_owned(), "is", "it"),
                n => (format!("{n} closed outlines"), "are", "them"),
            };
            let way = if found.shared {
                format!(
                    "give it a layer of its own in the drawing: without all that is {color}, a part or a piece of an outline could be missing"
                )
            } else {
                let holes = match found.holes {
                    0 => String::new(),
                    1 => "; 1 other hole in that colour would not be cut either".to_owned(),
                    n => format!("; {n} other holes in that colour would not be cut either"),
                };
                format!(
                    "choose its colour for engraving (--engrave-layers, or engrave_layers in MCP){holes}"
                )
            };
            notes.push(format!(
                "{outlines} in colour {color} {are} cut out of a part drawn in another colour, and the shapes inside {inside} became separate parts. If this is marking or engraving, {way}. If parts are drawn inside a frame, choose the colours to cut"
            ));
        }
        if let Some(more @ 1..) = splitting.len().checked_sub(8) {
            let colours = if more == 1 { "colour" } else { "colours" };
            notes.push(format!(
                "closed outlines in {more} more {colours} are cut out of parts the same way"
            ));
        }
        if let Some(found) = &self.outlines_around_parts {
            let (count, outlines) = (found.parts.len(), found.outlines);
            let ids = found.parts.iter().take(8).cloned().collect::<Vec<_>>();
            let more = match count - ids.len() {
                0 => String::new(),
                n => format!(" and {n} more"),
            };
            let (shape, them, parts) = match count {
                1 => ("closed shape", "it", "a part of its own"),
                _ => ("closed shapes", "them", "parts of their own"),
            };
            let lie = match (count, outlines) {
                (1, _) => "lies inside a hole of another part",
                (_, 1) => "lie inside a hole of another part",
                _ => "lie inside holes of other parts",
            };
            let (outline, are) = match outlines {
                1 => ("outline", "is"),
                _ => ("outlines", "are"),
            };
            let all = match found.taken {
                0 | 1 => String::new(),
                n => format!(
                    ", which takes all {n} outlines of this kind in the drawing. If only some are marking, give the marking a layer or colour of its own"
                ),
            };
            notes.push(format!(
                "{count} {shape} ({}{more}) {lie} and became {parts}. If the {outline} around {them} {are} marking, engraving or a countersink, name \"around-holes\" for engraving (--engrave-layers, or engrave_layers in MCP){all}. If the parts are drawn inside one border, delete the border in the drawing or choose the layers or colours to cut",
                ids.join(", ")
            ));
        }
        notes
    }

    fn new(options: &Options) -> Result<Self> {
        ensure!(
            options.tolerance.is_finite() && options.tolerance > 0.0,
            "curve tolerance must be a finite positive number in mm"
        );
        ensure!(
            options.svg_user_unit.is_finite()
                && options.svg_user_unit > 0.0
                && options.dxf_unit.is_finite()
                && options.dxf_unit > 0.0,
            "drawing units must be a finite positive number of mm per unit"
        );
        if let Some(gap) = options.close_gaps_mm {
            ensure!(
                gap.is_finite() && (0.0..=1.0).contains(&gap),
                "Close gaps must be between 0 and 1 mm; repair larger gaps in the source drawing"
            );
        }
        engraving::check_options(options)?;
        Ok(Self {
            entries: Vec::new(),
            silent_join_mm: SILENT_JOIN_MM,
            close_gaps_mm: options.close_gaps_mm,
            closed_gaps: vec![],
            open_contours: vec![],
            layers: vec![],
            colors: vec![],
            selection_mode: String::new(),
            cleanup: Cleanup::default(),
            units: None,
            holes_from_other_layers: None,
            splitting_colors: vec![],
            outlines_around_parts: None,
            guessed_name: None,
        })
    }
}

/// An open run of segments, or a closed loop when `start == end`.
#[derive(Clone, Debug)]
struct Piece {
    start: Point,
    segments: Vec<Segment>,
    source: Origin,
}

impl Piece {
    fn end(&self) -> Point {
        self.segments.last().map_or(self.start, Segment::end)
    }
}

fn dist(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Reverse a run: the result traverses the same curve from its end.
fn reverse(start: Point, segments: &[Segment]) -> (Point, Vec<Segment>) {
    let mut points = vec![start];
    for s in segments {
        points.push(s.end());
    }
    let mut out = Vec::with_capacity(segments.len());
    for (i, s) in segments.iter().enumerate().rev() {
        let from = points[i];
        out.push(match s {
            Segment::Line { .. } => Segment::Line { to: from },
            Segment::Quad { control, .. } => Segment::Quad {
                control: *control,
                to: from,
            },
            Segment::Cubic { controls, .. } => Segment::Cubic {
                controls: [controls[1], controls[0]],
                to: from,
            },
            Segment::Arc {
                center,
                radii,
                rotation,
                start,
                sweep,
            } => Segment::Arc {
                center: *center,
                radii: *radii,
                rotation: *rotation,
                start: start + sweep,
                sweep: -sweep,
            },
        });
    }
    (*points.last().expect("start point"), out)
}

/// Arcs under a non-similarity map become cubic BÃ©ziers of at most 22.5Â°,
/// whose radial error is below 1e-7 of the radius; everything else maps exactly.
pub(crate) fn map_segments(
    start: Point,
    segments: &[Segment],
    a: &Affine,
) -> (Point, Vec<Segment>) {
    let similar = {
        let (c0, c1) = ([a.m[0][0], a.m[1][0]], [a.m[0][1], a.m[1][1]]);
        let (n0, n1) = (c0[0].hypot(c0[1]), c1[0].hypot(c1[1]));
        (c0[0] * c1[0] + c0[1] * c1[1]).abs() <= 1e-12 * n0 * n1 && (n0 - n1).abs() <= 1e-12 * n0
    };
    let mut out = vec![];
    for s in segments {
        match s {
            Segment::Arc {
                center,
                radii,
                rotation,
                start,
                sweep,
            } if !similar => {
                let pieces = (sweep.abs() / (PI / 8.0)).ceil().max(1.0) as usize;
                let step = sweep / pieces as f64;
                let k = 4.0 / 3.0 * (step / 4.0).tan();
                let (rs, rc) = rotation.sin_cos();
                let at = |t: f64| {
                    let (x, y) = (radii[0] * t.cos(), radii[1] * t.sin());
                    [center[0] + rc * x - rs * y, center[1] + rs * x + rc * y]
                };
                let tangent = |t: f64| {
                    let (x, y) = (-radii[0] * t.sin(), radii[1] * t.cos());
                    [rc * x - rs * y, rs * x + rc * y]
                };
                for i in 0..pieces {
                    let (t0, t1) = (start + step * i as f64, start + step * (i + 1) as f64);
                    let (p0, p3) = (at(t0), at(t1));
                    let (d0, d1) = (tangent(t0), tangent(t1));
                    let c1 = [p0[0] + k * d0[0], p0[1] + k * d0[1]];
                    let c2 = [p3[0] - k * d1[0], p3[1] - k * d1[1]];
                    out.push(Segment::Cubic {
                        controls: [a.apply(c1), a.apply(c2)],
                        to: a.apply(p3),
                    });
                }
            }
            s => out.push(s.transformed(a)),
        }
    }
    (a.apply(start), out)
}

/// Join pieces that follow each other in file order, as exporters write one
/// outline's entities, for as long as each starts where the chain ends. An
/// outline may pass through its own start point (a pinch) or carry relief loops
/// that close on themselves (boxes.py slot corners), so returning to the start
/// does not end it. Figures that really touch then nest together, which is
/// conservative.
fn sequential(pieces: Vec<Piece>, tolerance: f64) -> Vec<Piece> {
    let mut chains: Vec<Piece> = vec![];
    for piece in pieces.into_iter().filter(|p| !p.segments.is_empty()) {
        if let Some(current) = chains.last_mut()
            && dist(piece.start, current.end()) <= tolerance
        {
            current.segments.extend(piece.segments);
            continue;
        }
        chains.push(piece);
    }
    chains
}

fn chain(
    pieces: Vec<Piece>,
    tolerance: f64,
    report: &mut ImportReport,
) -> (Vec<Piece>, Vec<Piece>) {
    let (mut closed, mut open): (Vec<_>, Vec<_>) = sequential(pieces, SILENT_JOIN_MM)
        .into_iter()
        .partition(|p| dist(p.start, p.end()) <= SILENT_JOIN_MM);
    let mut left = vec![];
    while let Some(mut current) = open.pop() {
        loop {
            if dist(current.start, current.end()) <= tolerance {
                let start = current.start;
                bridge_gap(&mut current, start, report);
                closed.push(current);
                break;
            }
            let end = current.end();
            let next = open
                .iter()
                .enumerate()
                .map(|(i, p)| (i, dist(p.start, end).min(dist(p.end(), end))))
                .filter(|(_, gap)| *gap <= tolerance)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i);
            let Some(i) = next else {
                left.push(current);
                break;
            };
            let p = open.swap_remove(i);
            if dist(p.start, end) <= dist(p.end(), end) {
                bridge_gap(&mut current, p.start, report);
                current.segments.extend(p.segments);
            } else {
                let (start, reversed) = reverse(p.start, &p.segments);
                bridge_gap(&mut current, start, report);
                current.segments.extend(reversed);
            }
        }
    }
    (closed, left)
}

fn bridge_gap(piece: &mut Piece, to: Point, report: &mut ImportReport) {
    let from = piece.end();
    let size = dist(from, to);
    if size > SILENT_JOIN_MM {
        report.closed_gaps.push(Gap {
            source: piece.source.label.clone(),
            from_mm: from,
            to_mm: to,
            size_mm: size,
        });
        // Keep both original curve endpoints. An explicit straight bridge is
        // easier to review and does not distort a neighbouring Bezier or arc.
        piece.segments.push(Segment::Line { to });
    }
}

/// Snap a closed loop's last segment onto its start point.
fn close(mut piece: Piece) -> Contour {
    let start = piece.start;
    if let Some(last) = piece.segments.last_mut() {
        match last {
            Segment::Line { to } | Segment::Quad { to, .. } | Segment::Cubic { to, .. } => {
                *to = start
            }
            Segment::Arc { .. } => {
                if dist(last.end(), start) > 0.0 {
                    piece.segments.push(Segment::Line { to: start });
                }
            }
        }
    }
    Contour {
        start,
        segments: piece.segments,
    }
}

/// Clipper2 coordinates: nanometres, as the validator uses.
const NM: f64 = 1_000_000.0;

fn to_path(ring: &[Point]) -> clipper2_rust::Path64 {
    ring.iter()
        .map(|p| {
            clipper2_rust::Point64::new((p[0] * NM).round() as i64, (p[1] * NM).round() as i64)
        })
        .collect()
}

fn from_path(path: &clipper2_rust::Path64) -> Vec<Point> {
    path.iter()
        .map(|p| [p.x as f64 / NM, p.y as f64 / NM])
        .collect()
}

/// A conservative stand-in for an outline that touches or crosses itself, as
/// boxes.py relief loops at slot corners do: the nonzero union of its rings
/// (attached loops stay covered), then a morphological closing by `delta` that
/// fills slits and touching points narrower than `2 delta`. The result never
/// shrinks the outer outline or grows a hole; concave corners move by at most
/// `delta`. `None` if it splits into separate pieces.
fn closed_polygon(
    polygon: &nestbolt_validator::Polygon,
    delta: f64,
) -> Option<nestbolt_validator::Polygon> {
    use clipper2_rust::{ClipType, Clipper64, ClipperOffset, EndType, FillRule, JoinType, Paths64};
    let rings: Paths64 = std::iter::once(&polygon.outer)
        .chain(&polygon.holes)
        .map(|r| to_path(r))
        .collect();
    let mut union = Clipper64::new();
    union.add_subject(&rings);
    let mut merged = Paths64::new();
    if !union.execute(ClipType::Union, FillRule::NonZero, &mut merged, None) {
        return None;
    }
    let mut paths = merged;
    for (distance, join) in [(delta, JoinType::Round), (-delta, JoinType::Miter)] {
        let mut engine = ClipperOffset::new(2.0, delta * NM / 4.0, false, false);
        engine.add_paths(&paths, join, EndType::Polygon);
        let mut next = Paths64::new();
        engine.execute(distance * NM, &mut next);
        if engine.error_code() != 0 || next.is_empty() {
            return None;
        }
        paths = next;
    }
    let (outers, holes): (Vec<_>, Vec<_>) = paths
        .iter()
        .map(from_path)
        .partition(|r| signed_area(r) > 0.0);
    let [outer] = <[Vec<Point>; 1]>::try_from(outers).ok()?;
    // The validator normalises ring orientation.
    Some(nestbolt_validator::Polygon {
        outer: thin(outer),
        holes: holes.into_iter().map(thin).collect(),
    })
}

/// Drop vertices within 0.1 µm of the previous kept one, so offsets cannot
/// leave vertices that single-precision collision shapes would merge.
fn thin(ring: Vec<Point>) -> Vec<Point> {
    let mut kept: Vec<Point> = Vec::with_capacity(ring.len());
    for p in ring {
        if kept.last().is_none_or(|&q| dist(p, q) > 1e-4) {
            kept.push(p);
        }
    }
    while kept.len() > 3 && dist(kept[0], *kept.last().expect("non-empty")) <= 1e-4 {
        kept.pop();
    }
    kept
}

/// The area that a ring encloses. The lobes of an even bow tie or figure eight
/// cancel out in its signed area, so without any they are measured themselves.
fn enclosed_area(ring: &[Point]) -> f64 {
    let signed = signed_area(ring).abs();
    if signed > 0.0 {
        signed
    } else {
        lobes_area(ring)
    }
}

/// The area of a ring's lobes together, whichever way round each is drawn. A line
/// drawn there and back has none, however its corners fall: less than a micrometre
/// wide on average is rounding.
fn lobes_area(ring: &[Point]) -> f64 {
    use clipper2_rust::{ClipType, Clipper64, FillRule, Paths64};
    let edges = ring.iter().zip(ring.iter().cycle().skip(1));
    let length: f64 = edges.map(|(&a, &b)| dist(a, b)).sum();
    let mut union = Clipper64::new();
    union.add_subject(&Paths64::from([to_path(ring)]));
    let mut lobes = Paths64::new();
    if !union.execute(ClipType::Union, FillRule::NonZero, &mut lobes, None) {
        return 0.0;
    }
    let area: f64 = lobes.iter().map(|l| signed_area(&from_path(l))).sum();
    if area > 1e-3 * length { area } else { 0.0 }
}

/// Whether a ring lies on one straight line, to a micrometre.
fn on_a_line(ring: &[Point]) -> bool {
    let Some(&a) = ring.first() else {
        return true;
    };
    let away = |p: &&Point| dist(a, **p);
    let far = ring.iter().max_by(|p, q| away(p).total_cmp(&away(q)));
    let b = *far.unwrap_or(&a);
    ring.iter().all(|p| {
        let doubled = (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        doubled.abs() <= 1e-3 * dist(a, b)
    })
}

/// Collision shapes are single precision: distinct vertices must stay distinct.
fn simple_in_f32(ring: &[Point]) -> bool {
    touch_in_f32(ring).is_none()
}

/// Where a ring first meets itself once rounded to single precision: a vertex
/// it passes twice, or the point where two non-adjacent edges cross or touch.
fn touch_in_f32(ring: &[Point]) -> Option<Point> {
    let mut points: Vec<(u32, u32)> = ring
        .iter()
        .map(|p| ((p[0] as f32).to_bits(), (p[1] as f32).to_bits()))
        .collect();
    points.dedup();
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    let v: Vec<[f64; 2]> = points
        .iter()
        .map(|&(x, y)| [f64::from(f32::from_bits(x)), f64::from(f32::from_bits(y))])
        .collect();
    let mut seen = std::collections::HashSet::with_capacity(points.len());
    if let Some(twice) = points.iter().position(|&p| !seen.insert(p)) {
        return Some(v[twice]);
    }
    // No two non-adjacent edges may touch once rounded to single precision.
    let n = v.len();
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| {
        (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    };
    let on = |a: [f64; 2], b: [f64; 2], p: [f64; 2]| {
        a[0].min(b[0]) <= p[0]
            && p[0] <= a[0].max(b[0])
            && a[1].min(b[1]) <= p[1]
            && p[1] <= a[1].max(b[1])
    };
    let touch = |a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]| {
        let (d1, d2, d3, d4) = (
            cross(c, d, a),
            cross(c, d, b),
            cross(a, b, c),
            cross(a, b, d),
        );
        for (d, p, on) in [
            (d1, a, on(c, d, a)),
            (d2, b, on(c, d, b)),
            (d3, c, on(a, b, c)),
            (d4, d, on(a, b, d)),
        ] {
            if d == 0.0 && on {
                return Some(p);
            }
        }
        ((d1 > 0.0) != (d2 > 0.0)
            && (d3 > 0.0) != (d4 > 0.0)
            && d1 != 0.0
            && d2 != 0.0
            && d3 != 0.0
            && d4 != 0.0)
            .then(|| {
                let t = d1 / (d1 - d2);
                [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
            })
    };
    let mut edges: Vec<usize> = (0..n).collect();
    let min_x = |i: usize| v[i][0].min(v[(i + 1) % n][0]);
    edges.sort_by(|&a, &b| min_x(a).total_cmp(&min_x(b)));
    for (k, &i) in edges.iter().enumerate() {
        let (a, b) = (v[i], v[(i + 1) % n]);
        let max_x = a[0].max(b[0]);
        for &j in &edges[k + 1..] {
            if min_x(j) > max_x {
                break;
            }
            if j == (i + 1) % n || i == (j + 1) % n {
                continue;
            }
            if let Some(p) = touch(a, b, v[j], v[(j + 1) % n]) {
                return Some(p);
            }
        }
    }
    None
}

/// The nesting polygon checked as the validator will, repaired if needed.
fn checked_polygon(
    polygon: nestbolt_validator::Polygon,
    source: &Origin,
    tolerance: f64,
    warnings: &mut Diagnostics,
) -> Option<nestbolt_validator::Polygon> {
    let identity = nestbolt_validator::RigidTransform {
        translation: [0.0, 0.0],
        rotation_radians: 0.0,
        mirrored: false,
    };
    let valid = |p: &nestbolt_validator::Polygon| {
        simple_in_f32(&p.outer)
            && nestbolt_validator::Footprint::new(p, nestbolt_validator::Units::Mm, identity)
                .is_ok()
    };
    if valid(&polygon) {
        return Some(polygon);
    }
    // Independent of the flattening tolerance, so a re-import repairs alike;
    // larger closings stay conservative and are tried only when needed.
    let base = tolerance.max(0.005);
    for delta in [base, 2.0 * base, 4.0 * base, 8.0 * base] {
        if let Some(p) = closed_polygon(&polygon, delta).filter(|p| valid(p)) {
            warnings.push(
                ImportEntry::OutlineTouches {
                    source: source.location.clone(),
                    closed_under_mm: 2.0 * delta,
                },
                format!(
                    "{source}: outline touches itself (for example relief loops); the nesting \
                 outline closes gaps under {:.3} mm, exports keep the exact curves",
                    2.0 * delta
                ),
            );
            return Some(p);
        }
    }
    // Rounding can give a straight line drawn there and back an area. It is no part all the same.
    if on_a_line(&polygon.outer) {
        warnings.push(
            ImportEntry::DegenerateContour {
                source: source.location.clone(),
            },
            format!("{source}: degenerate contour skipped"),
        );
        return None;
    }
    // A ring that meets another ring instead has no place to name here.
    let at_mm = std::iter::once(&polygon.outer)
        .chain(&polygon.holes)
        .find_map(|ring| touch_in_f32(ring))
        .map(|p| p.map(|v| (v * 1000.0).round() / 1000.0));
    let place = at_mm.map_or_else(String::new, |[x, y]| format!(" at ({x:.3}, {y:.3}) mm"));
    warnings.push(
        ImportEntry::OutlineCrosses {
            source: source.location.clone(),
            at_mm,
        },
        format!("{source}: outline crosses or touches itself{place}; part skipped"),
    );
    None
}

/// For each closed loop (contour, flattened points, source), the smallest larger
/// loop containing its first point, the first on ties; None for an outermost
/// loop. `areas` holds each loop's absolute area.
fn parents(loops: &[(Contour, Vec<Point>, Origin)], areas: &[f64]) -> Vec<Option<usize>> {
    let entries: Vec<bounds_tree::Entry> = loops
        .iter()
        .enumerate()
        .map(|(index, l)| bounds_tree::Entry {
            index,
            bounds: contains_reach(bounds(&l.1)),
            key: areas[index],
        })
        .collect();
    let tree = bounds_tree::BoundsTree::new(&entries);
    (0..loops.len())
        .map(|i| {
            let probe = loops[i].1[0];
            // Larger loops come by area then index; the first containing the
            // point is the parent.
            tree.first_holding(probe, areas[i], |j| contains(&loops[j].1, probe))
        })
        .collect()
}

/// What the parts of a drawing are put together by.
#[derive(Default)]
struct Rules<'a> {
    /// Open runs lying on a part are artwork that moves with it, as in an SVG,
    /// rather than unfinished cuts.
    artwork: bool,
    /// The report names the layers of holes in parts of another one,
    other_layers: bool,
    /// and the colours of those that broke a part up.
    other_colors: bool,
    /// It counts the latter if no colour and no layer tells one of them apart.
    around_parts: bool,
    /// Takes the closed outlines in a part that have others inside, which are
    /// marking then and not holes.
    marks: Option<&'a mut Vec<ImportedPart>>,
}

/// Chain pieces into parts.
fn assemble(
    pieces: Vec<Piece>,
    options: &Options,
    warnings: &mut Diagnostics,
    report: &mut ImportReport,
    rules: Rules,
) -> Result<Vec<ImportedPart>> {
    let Rules {
        artwork,
        other_layers,
        other_colors,
        around_parts,
        marks,
    } = rules;
    let original = pieces.clone();
    let mut preserved = vec![];
    let pieces = cleanup::clean(pieces, &mut report.cleanup, &mut preserved);
    let (mut closed, mut open) = chain(pieces, SILENT_JOIN_MM, report);
    if !open.is_empty()
        && (report.cleanup.overlapping_segments_merged > 0
            || report.cleanup.duplicate_segments_removed > 0)
    {
        // DXF writes a closed outline as independent LINE/ARC/SPLINE entities.
        // If cleanup opens it, recover its existing connectivity before trying
        // cleanup again. This fallback may not heal any gap or accept a partial
        // drawing: both the original and cleaned candidate must close in full.
        let mut candidate_report = ImportReport::new(options)?;
        let (connected, remainder) = chain(original.clone(), SILENT_JOIN_MM, &mut candidate_report);
        if remainder.is_empty() {
            let mut candidate_preserved = vec![];
            let candidate = cleanup::clean(
                connected,
                &mut candidate_report.cleanup,
                &mut candidate_preserved,
            );
            let (candidate_closed, candidate_open) =
                chain(candidate, SILENT_JOIN_MM, &mut candidate_report);
            if candidate_open.is_empty() {
                closed = candidate_closed;
                open = candidate_open;
                report.cleanup = candidate_report.cleanup;
                preserved = candidate_preserved;
            }
        }
    }
    if report.cleanup != Cleanup::default() {
        warnings.push(ImportEntry::Cleanup, format!("cleanup removed {} exact duplicate segment(s), {} zero-length segment(s); merged {} overlapping collinear segment(s)",
            report.cleanup.duplicate_segments_removed, report.cleanup.zero_length_segments_removed, report.cleanup.overlapping_segments_merged));
    }
    if report.cleanup.closed_path_overlaps_preserved > 0 {
        warnings.push(ImportEntry::OverlapsKept { sources: preserved }, format!("retained {} overlapping segment pair(s) to keep closed paths connected and preserve their exact curves; repair retraced edges in the source drawing to remove them",
            report.cleanup.closed_path_overlaps_preserved));
    }
    if let Some(limit) = options.close_gaps_mm.filter(|v| *v > SILENT_JOIN_MM) {
        let (repaired, remaining) = chain(open, limit, report);
        closed.extend(repaired);
        open = remaining;
    }
    // For the check of layers and colours below: whose outlines close, and whose do not.
    let sources =
        |pieces: &[Piece]| -> Vec<Origin> { (pieces.iter().map(|p| p.source.clone())).collect() };
    let (closed_on, open_on) = (sources(&closed), sources(&open));
    for (index, gap) in report.closed_gaps.iter().enumerate() {
        warnings.push(ImportEntry::GapClosed { gap: index }, format!("{}: closed gap {:.6} mm from ({:.6}, {:.6}) to ({:.6}, {:.6}) with explicit Close gaps",
            gap.source,gap.size_mm,gap.from_mm[0],gap.from_mm[1],gap.to_mm[0],gap.to_mm[1]));
    }
    // Part warnings follow the open-path warnings, as before open runs on
    // parts could become artwork.
    let mut part_warnings = Diagnostics::default();
    let warnings_after_open = warnings;
    let warnings = &mut part_warnings;
    let (mut loops, mut areas) = (vec![], vec![]);
    for piece in closed {
        let source = piece.source.clone();
        let contour = close(piece);
        let points = contour.flatten(options.tolerance).unwrap_or_default();
        let area = enclosed_area(&points);
        if area > 0.0 {
            loops.push((contour, points, source));
            areas.push(area);
        } else {
            warnings.push(
                ImportEntry::DegenerateContour {
                    source: source.location.clone(),
                },
                format!("{source}: degenerate contour skipped"),
            );
        }
    }
    // Containment depth by the smallest containing loop; even depth is an outer.
    let mut parent = parents(&loops, &areas);
    if let Some(marks) = marks {
        // Whatever lies inside one of these becomes a hole of the part around it,
        // and one that lies inside another is marking too. A sheet is no part.
        // Once one is taken out, its double that crosses it has the others inside.
        loop {
            let sheet = |i: usize| selection::sheet_layer(options, &loops[i].2.location.layer);
            let around: BTreeSet<usize> = (parent.iter().flatten().copied())
                .filter(|&i| parent[i].is_some_and(|p| !sheet(p)))
                .collect();
            if around.is_empty() {
                break;
            }
            for &i in around.iter().rev() {
                let (outer, points, source) = loops.remove(i);
                marks.push(ImportedPart {
                    id: String::new(),
                    source: source.label,
                    label: None,
                    bounds: bounds(&points),
                    outer,
                    holes: vec![],
                    polygon: nestbolt_validator::Polygon {
                        outer: points,
                        holes: vec![],
                    },
                    area: areas.remove(i),
                    artwork: None,
                });
            }
            parent = parents(&loops, &areas);
        }
    }
    let mut children = vec![vec![]; loops.len()];
    for (j, p) in parent.iter().enumerate() {
        if let Some(p) = p {
            children[*p].push(j);
        }
    }
    // A parent is larger than its child, so by decreasing area each parent's
    // depth is known before its children's.
    let mut depth = vec![0_usize; loops.len()];
    let mut by_area: Vec<usize> = (0..loops.len()).collect();
    by_area.sort_by(|&a, &b| areas[b].total_cmp(&areas[a]));
    for &i in &by_area {
        depth[i] = parent[i].map_or(0, |p| depth[p] + 1);
    }
    let mut parts = vec![];
    // The part that each loop became.
    let mut became = BTreeMap::new();
    let mut cut_out = vec![];
    for i in (0..loops.len()).filter(|&i| depth[i] % 2 == 0) {
        let (outer, points, source) = &loops[i];
        let mut outer_points = points.clone();
        if signed_area(&outer_points) < 0.0 {
            outer_points.reverse();
        }
        let mut holes = vec![];
        let mut hole_points = vec![];
        for &j in &children[i] {
            let mut h = loops[j].1.clone();
            if signed_area(&h) > 0.0 {
                h.reverse();
            }
            holes.push(loops[j].0.clone());
            hole_points.push(h);
        }
        let polygon = nestbolt_validator::Polygon {
            outer: outer_points,
            holes: hole_points,
        };
        let Some(polygon) = checked_polygon(polygon, source, options.tolerance, warnings) else {
            continue;
        };
        let area =
            signed_area(&polygon.outer) + polygon.holes.iter().map(|h| signed_area(h)).sum::<f64>();
        cut_out.extend(children[i].iter().map(|&hole| (hole, i)));
        let id = format!("part-{}", parts.len() + 1);
        became.insert(i, id.clone());
        parts.push(ImportedPart {
            id,
            source: source.label.clone(),
            label: None,
            bounds: bounds(&polygon.outer),
            outer: outer.clone(),
            holes,
            polygon,
            area,
            artwork: None,
        });
    }
    if (other_layers || other_colors || around_parts) && !cut_out.is_empty() {
        let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
        let layer = |i: usize| loops[i].2.location.layer.as_str();
        // A full check chains the drawing once more. Hardly a drawing has this
        // many layers that need one; the rest are not offered for engraving.
        let mut checks = 20;
        // Whether engraving all that `own` names, a layer or a colour, would
        // take a part or a piece of its outline with it, and whether an outline
        // would still be cut, since something else draws it a second time.
        let mut engraving_all = |own: &dyn Fn(&Origin) -> bool| -> Result<(bool, bool)> {
            // An outline inside one of its own holes belongs to that
            // drawing, such as the inner line of a double frame.
            let draws_a_part = (0..loops.len()).any(|i| {
                depth[i] % 2 == 0
                    && own(&loops[i].2)
                    && !parent[i].is_some_and(|p| own(&loops[p].2))
            });
            // Without doubled edges, only loose lines and arcs can belong to an
            // outline that is of another one.
            let loose = |p: &Piece| dist(p.start, p.end()) > SILENT_JOIN_MM;
            let whole = report.cleanup == Cleanup::default()
                && !original.iter().any(|p| own(&p.source) && loose(p));
            if draws_a_part || whole {
                return Ok((draws_a_part, false));
            }
            if checks == 0 {
                return Ok((true, false));
            }
            checks -= 1;
            // Do the other outlines still close without these?
            let rest = (original.iter().filter(|p| !own(&p.source)).cloned()).collect();
            let mut scratch = ImportReport::new(options)?;
            let rest = cleanup::clean(rest, &mut scratch.cleanup, &mut vec![]);
            let (mut closed, mut open) = chain(rest, SILENT_JOIN_MM, &mut scratch);
            if let Some(limit) = options.close_gaps_mm.filter(|v| *v > SILENT_JOIN_MM) {
                let (repaired, remaining) = chain(open, limit, &mut scratch);
                closed.extend(repaired);
                open = remaining;
            }
            let others = |on: &[Origin]| on.iter().filter(|source| !own(source)).count();
            let (closed, before) = (closed.len(), others(&closed_on));
            Ok((
                closed < before || open.len() > others(&open_on),
                closed > before,
            ))
        };
        // The layers and the colours that somebody can name to have their outlines
        // engraved instead of cut.
        let mut own_layers = BTreeSet::new();
        let mut own_colors = BTreeSet::new();
        let from_other_layers = |counts: &dyn Fn(usize) -> bool| {
            let mut found = OtherLayerHoles::default();
            for &(hole, outline) in cut_out.iter().filter(|_| other_layers) {
                let name = layer(hole);
                if same(name, layer(outline))
                    || selection::hole_name(name)
                    || selection::sheet_layer(options, layer(outline))
                    || !counts(hole)
                {
                    continue;
                }
                found.holes += 1;
                if !found.layers.iter().any(|l| l == name) {
                    found.layers.push(name.to_owned());
                }
            }
            found.layers.sort();
            found
        };
        let mut found = from_other_layers(&|_| true);
        for name in &found.layers {
            match engraving_all(&|source| same(&source.location.layer, name))? {
                (true, _) => found.shared.push(name.clone()),
                (false, false) => drop(own_layers.insert(name.to_lowercase())),
                (false, true) => {}
            }
        }
        // Ordinary holes have colours of their own too. One with outlines inside is another matter.
        let color = |i: usize| loops[i].2.color.as_str();
        let mut splitting = BTreeMap::<&str, SplittingColor>::new();
        for &(hole, outline) in cut_out.iter().filter(|_| other_colors) {
            let Some(rgb) = artwork::hex_color(color(hole)) else {
                continue;
            };
            if children[hole].is_empty()
                || !same(layer(hole), layer(outline))
                || selection::sheet_layer(options, layer(outline))
                || artwork::hex_color(color(outline)).as_ref() == Some(&rgb)
            {
                continue;
            }
            let found = splitting
                .entry(color(hole))
                .or_insert_with(|| SplittingColor {
                    color: color(hole).to_owned(),
                    rgb,
                    outlines: 0,
                    holes: 0,
                    shared: false,
                });
            found.outlines += 1;
        }
        let colors: BTreeSet<&str> = match splitting.is_empty() {
            true => BTreeSet::new(),
            false => original.iter().map(|p| p.source.color.as_str()).collect(),
        };
        for (name, found) in &mut splitting {
            // All that engraving takes by this name: `#ff0000` is colour number 1 too.
            let numbers = colors.iter().filter(|key| {
                name.starts_with('#')
                    && key.starts_with("aci:")
                    && engraving::names_color(name, key)
            });
            let keys: Vec<&str> = numbers.chain([name]).copied().collect();
            let named = |key: &str| keys.contains(&key);
            // Shapes inside the outlines are holes too, once those are marking.
            let cuts = (0..loops.len()).filter(|&i| parent[i].is_some() && named(color(i)));
            let (around, holes): (Vec<_>, Vec<_>) = cuts.partition(|&i| !children[i].is_empty());
            found.holes = holes.len()
                + (around.iter().filter(|&&i| depth[i] % 2 == 1).count())
                    .saturating_sub(found.outlines);
            let (shared, still_cut) = engraving_all(&|source| named(&source.color))?;
            found.shared = shared;
            if !shared && !still_cut {
                own_colors.insert(*name);
            }
        }
        // Holes with something inside, and those of them that no colour and no layer could keep.
        let around = (cut_out.iter().copied()).filter(|&(hole, outline)| {
            around_parts
                && !children[hole].is_empty()
                && !selection::sheet_layer(options, layer(outline))
        });
        let own = |hole: usize, outline: usize| {
            if same(layer(hole), layer(outline)) {
                own_colors.contains(color(hole))
            } else {
                own_layers.contains(&layer(hole).to_lowercase())
            }
        };
        let untold: BTreeSet<usize> = (around.clone())
            .filter(|&(hole, outline)| !own(hole, outline))
            .map(|(hole, _)| hole)
            .collect();
        let inside = |&hole: &usize| children[hole].iter().filter_map(|i| became.get(i));
        let ids: Vec<String> = untold.iter().flat_map(inside).cloned().collect();
        if !ids.is_empty() {
            // Nobody is asked about one outline twice: what engraving a colour or layer
            // would not settle is no question about that colour or layer.
            splitting.retain(|name, c| c.shared || own_colors.contains(name));
            let rest = from_other_layers(&|hole| !untold.contains(&hole));
            found.shared.retain(|name| rest.layers.contains(name));
            found = OtherLayerHoles {
                shared: found.shared,
                ..rest
            };
            report.outlines_around_parts = Some(OutlinesAroundParts {
                outlines: untold.len(),
                parts: ids,
                taken: around.count(),
            });
        }
        let splitting = splitting.into_values().collect();
        report.holes_from_other_layers = (found.holes > 0).then_some(found);
        report.splitting_colors = splitting;
    }
    let warnings = warnings_after_open;
    let on_parts = if artwork && !open.is_empty() {
        let runs: Vec<&[Piece]> = open.iter().map(std::slice::from_ref).collect();
        artwork::on_parts(&parts, &runs, options.tolerance)
    } else {
        vec![false; open.len()]
    };
    // A run that almost returns to its start, within the Close gaps limit, is
    // an unfinished cut rather than a score line: it still fails the import,
    // so the gap is closed instead of the cut silently becoming artwork.
    let near_closed = |piece: &Piece| {
        let gap = dist(piece.start, piece.end());
        gap <= 1.0
            && artwork::polyline(piece.start, &piece.segments, options.tolerance).is_some_and(
                |points| points.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>() > 2.0 * gap,
            )
    };
    let mut kept = vec![];
    for (piece, on_part) in open.into_iter().zip(on_parts) {
        if on_part && !near_closed(&piece) {
            kept.push(piece.source.location);
            continue;
        }
        let gap = dist(piece.start, piece.end());
        let suggested = (gap <= 1.0).then_some((gap * 1_000_000.0).ceil() / 1_000_000.0);
        let fix = if let Some(size) = suggested {
            format!("enable Close gaps up to {size:.6} mm")
        } else {
            "join these endpoints in the source drawing (automatic repair is limited to 1 mm)"
                .into()
        };
        warnings.push(ImportEntry::OpenContour { contour: report.open_contours.len() }, format!("{}: open path from ({:.6}, {:.6}) to ({:.6}, {:.6}); end gap {:.6} mm; {fix}. This contour was not imported",
            piece.source,piece.start[0],piece.start[1],piece.end()[0],piece.end()[1],gap));
        report.open_contours.push(OpenContour {
            source: piece.source.label,
            start_mm: piece.start,
            end_mm: piece.segments.last().map_or(piece.start, Segment::end),
            end_gap_mm: gap,
            suggested_close_gaps_mm: suggested,
        });
    }
    if !kept.is_empty() {
        warnings.push(
            ImportEntry::OpenArtwork {
                sources: kept.clone(),
            },
            if engraving::engraves_open(options) {
                format!(
                    "{} open path(s) lying on part outlines are engraved, not cut. Close them, or enable Close gaps, if they should be cut",
                    kept.len()
                )
            } else {
                format!(
                    "kept {} open path(s) lying on part outlines as artwork that moves with the part in SVG exports; they are neither cut outlines nor holes. Name \"open\" for engraving to have them in DXF exports too; close them, or enable Close gaps, if they should be cut",
                    kept.len()
                )
            },
        );
    }
    warnings.messages.extend(part_warnings.messages);
    warnings.entries.extend(part_warnings.entries);
    Ok(parts)
}

// ---------------------------------------------------------------- SVG

fn svg_transform(value: Option<&str>) -> Result<Affine> {
    let Some(value) = value else {
        return Ok(Affine::IDENTITY);
    };
    let t: svgtypes::Transform = value
        .parse()
        .with_context(|| format!("invalid SVG transform {value:?}"))?;
    Ok(Affine {
        m: [[t.a, t.c], [t.b, t.d]],
        t: [t.e, t.f],
    })
}

/// SVG endpoint arc to centre form (SVG 1.1, appendix F.6.5).
fn svg_arc(
    from: Point,
    rx: f64,
    ry: f64,
    phi_deg: f64,
    large: bool,
    sweep: bool,
    to: Point,
) -> Segment {
    if dist(from, to) == 0.0 {
        return Segment::Line { to };
    }
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 {
        return Segment::Line { to };
    }
    let phi = phi_deg.to_radians();
    let (s, c) = phi.sin_cos();
    let dx = (from[0] - to[0]) / 2.0;
    let dy = (from[1] - to[1]) / 2.0;
    let x1 = c * dx + s * dy;
    let y1 = -s * dx + c * dy;
    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let mut coef = (num / den).max(0.0).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let cx1 = coef * rx * y1 / ry;
    let cy1 = -coef * ry * x1 / rx;
    let center = [
        c * cx1 - s * cy1 + (from[0] + to[0]) / 2.0,
        s * cx1 + c * cy1 + (from[1] + to[1]) / 2.0,
    ];
    let angle = |ux: f64, uy: f64, vx: f64, vy: f64| {
        let dot = ux * vx + uy * vy;
        let det = ux * vy - uy * vx;
        det.atan2(dot)
    };
    let start = angle(1.0, 0.0, (x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut delta = angle(
        (x1 - cx1) / rx,
        (y1 - cy1) / ry,
        (-x1 - cx1) / rx,
        (-y1 - cy1) / ry,
    );
    if !sweep && delta > 0.0 {
        delta -= TAU;
    } else if sweep && delta < 0.0 {
        delta += TAU;
    }
    Segment::Arc {
        center,
        radii: [rx, ry],
        rotation: phi,
        start,
        sweep: delta,
    }
}

fn svg_path(d: &str, source: &Origin) -> Result<Vec<Piece>> {
    use svgtypes::PathSegment as P;
    let mut pieces = vec![];
    let mut current: Option<Piece> = None;
    let mut point = [0.0, 0.0];
    let mut start = [0.0, 0.0];
    let mut last_cubic: Option<Point> = None;
    let mut last_quad: Option<Point> = None;
    let finish = |current: &mut Option<Piece>, pieces: &mut Vec<Piece>| {
        if let Some(p) = current.take()
            && !p.segments.is_empty()
        {
            pieces.push(p);
        }
    };
    for segment in svgtypes::PathParser::from(d) {
        let segment = segment.with_context(|| format!("{source}: invalid path data"))?;
        let rel = |abs: bool, x: f64, y: f64| {
            if abs {
                [x, y]
            } else {
                [point[0] + x, point[1] + y]
            }
        };
        let push = |current: &mut Option<Piece>, s: Segment| {
            current
                .get_or_insert_with(|| Piece {
                    start: point,
                    segments: vec![],
                    source: source.clone(),
                })
                .segments
                .push(s);
        };
        let (mut cubic, mut quad) = (None, None);
        match segment {
            P::MoveTo { abs, x, y } => {
                finish(&mut current, &mut pieces);
                point = rel(abs, x, y);
                start = point;
            }
            P::LineTo { abs, x, y } => {
                let to = rel(abs, x, y);
                push(&mut current, Segment::Line { to });
                point = to;
            }
            P::HorizontalLineTo { abs, x } => {
                let to = [if abs { x } else { point[0] + x }, point[1]];
                push(&mut current, Segment::Line { to });
                point = to;
            }
            P::VerticalLineTo { abs, y } => {
                let to = [point[0], if abs { y } else { point[1] + y }];
                push(&mut current, Segment::Line { to });
                point = to;
            }
            P::CurveTo {
                abs,
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => {
                let (c1, c2, to) = (rel(abs, x1, y1), rel(abs, x2, y2), rel(abs, x, y));
                push(
                    &mut current,
                    Segment::Cubic {
                        controls: [c1, c2],
                        to,
                    },
                );
                cubic = Some(c2);
                point = to;
            }
            P::SmoothCurveTo { abs, x2, y2, x, y } => {
                let c1 =
                    last_cubic.map_or(point, |c| [2.0 * point[0] - c[0], 2.0 * point[1] - c[1]]);
                let (c2, to) = (rel(abs, x2, y2), rel(abs, x, y));
                push(
                    &mut current,
                    Segment::Cubic {
                        controls: [c1, c2],
                        to,
                    },
                );
                cubic = Some(c2);
                point = to;
            }
            P::Quadratic { abs, x1, y1, x, y } => {
                let (control, to) = (rel(abs, x1, y1), rel(abs, x, y));
                push(&mut current, Segment::Quad { control, to });
                quad = Some(control);
                point = to;
            }
            P::SmoothQuadratic { abs, x, y } => {
                let control =
                    last_quad.map_or(point, |c| [2.0 * point[0] - c[0], 2.0 * point[1] - c[1]]);
                let to = rel(abs, x, y);
                push(&mut current, Segment::Quad { control, to });
                quad = Some(control);
                point = to;
            }
            P::EllipticalArc {
                abs,
                rx,
                ry,
                x_axis_rotation,
                large_arc,
                sweep,
                x,
                y,
            } => {
                let to = rel(abs, x, y);
                push(
                    &mut current,
                    svg_arc(point, rx, ry, x_axis_rotation, large_arc, sweep, to),
                );
                point = to;
            }
            P::ClosePath { .. } => {
                if dist(point, start) > 0.0 {
                    push(&mut current, Segment::Line { to: start });
                }
                point = start;
                finish(&mut current, &mut pieces);
            }
        }
        last_cubic = cubic;
        last_quad = quad;
    }
    finish(&mut current, &mut pieces);
    Ok(pieces)
}

fn svg_points(value: &str) -> Option<Vec<Point>> {
    let mut points = Vec::new();
    if value.trim_ascii().is_empty() {
        return Some(points);
    }
    let mut pending_x = None;
    for group in value.split(',') {
        if group.trim_ascii().is_empty() {
            return None;
        }
        for token in group.split_ascii_whitespace() {
            let mut numbers = svgtypes::NumberListParser::from(token);
            let first = numbers.next()?.ok()?;
            match (pending_x.take(), numbers.next()) {
                (Some(x), None) => points.push([x, first]),
                (None, None) => pending_x = Some(first),
                // SVG permits a negative y directly after its x, as in "10-20".
                (None, Some(Ok(y))) if y.is_sign_negative() && numbers.next().is_none() => {
                    points.push([first, y]);
                }
                _ => return None,
            }
        }
    }
    pending_x.is_none().then_some(points)
}

fn svg_shape(
    node: &roxmltree::Node,
    source: &Origin,
    page: &svg_viewport::Page,
) -> Result<Vec<Piece>> {
    let length = |name| page.length(*node, name);
    let piece = |start: Point, segments: Vec<Segment>| Piece {
        start,
        segments,
        source: source.clone(),
    };
    Ok(match node.tag_name().name() {
        "path" => svg_path(node.attribute("d").unwrap_or(""), source)?,
        "rect" => {
            let (x, y) = (length("x")?.unwrap_or(0.0), length("y")?.unwrap_or(0.0));
            let (w, h) = (
                length("width")?.unwrap_or(0.0),
                length("height")?.unwrap_or(0.0),
            );
            if w <= 0.0 || h <= 0.0 {
                return Ok(vec![]);
            }
            let (rx, ry) = (length("rx")?, length("ry")?);
            let (rx, ry) = (
                rx.or(ry).unwrap_or(0.0).clamp(0.0, w / 2.0),
                ry.or(rx).unwrap_or(0.0).clamp(0.0, h / 2.0),
            );
            if rx == 0.0 || ry == 0.0 {
                vec![piece(
                    [x, y],
                    vec![
                        Segment::Line { to: [x + w, y] },
                        Segment::Line { to: [x + w, y + h] },
                        Segment::Line { to: [x, y + h] },
                        Segment::Line { to: [x, y] },
                    ],
                )]
            } else {
                let arc = |cx: f64, cy: f64, a: f64| Segment::Arc {
                    center: [cx, cy],
                    radii: [rx, ry],
                    rotation: 0.0,
                    start: a,
                    sweep: PI / 2.0,
                };
                vec![piece(
                    [x + rx, y],
                    vec![
                        Segment::Line {
                            to: [x + w - rx, y],
                        },
                        arc(x + w - rx, y + ry, -PI / 2.0),
                        Segment::Line {
                            to: [x + w, y + h - ry],
                        },
                        arc(x + w - rx, y + h - ry, 0.0),
                        Segment::Line {
                            to: [x + rx, y + h],
                        },
                        arc(x + rx, y + h - ry, PI / 2.0),
                        Segment::Line { to: [x, y + ry] },
                        arc(x + rx, y + ry, PI),
                    ],
                )]
            }
        }
        "circle" | "ellipse" => {
            let (cx, cy) = (length("cx")?.unwrap_or(0.0), length("cy")?.unwrap_or(0.0));
            let (rx, ry) = if node.tag_name().name() == "circle" {
                let r = length("r")?.unwrap_or(0.0);
                (r, r)
            } else {
                let (rx, ry) = (length("rx")?, length("ry")?);
                (rx.or(ry).unwrap_or(0.0), ry.or(rx).unwrap_or(0.0))
            };
            if rx <= 0.0 || ry <= 0.0 {
                return Ok(vec![]);
            }
            vec![piece(
                [cx + rx, cy],
                vec![Segment::Arc {
                    center: [cx, cy],
                    radii: [rx, ry],
                    rotation: 0.0,
                    start: 0.0,
                    sweep: TAU,
                }],
            )]
        }
        "line" => {
            let a = [length("x1")?.unwrap_or(0.0), length("y1")?.unwrap_or(0.0)];
            let b = [length("x2")?.unwrap_or(0.0), length("y2")?.unwrap_or(0.0)];
            vec![piece(a, vec![Segment::Line { to: b }])]
        }
        "polygon" | "polyline" => {
            let points = svg_points(node.attribute("points").unwrap_or("")).with_context(|| {
                format!("invalid SVG points on <{}> {source}. Correct the coordinate pairs or convert the outline to a path", node.tag_name().name())
            })?;
            if points.len() < 2 {
                return Ok(vec![]);
            }
            let mut segments: Vec<_> = points[1..].iter().map(|&to| Segment::Line { to }).collect();
            if node.tag_name().name() == "polygon" {
                segments.push(Segment::Line { to: points[0] });
            }
            vec![piece(points[0], segments)]
        }
        _ => vec![],
    })
}

/// A message about a guessed scale with the option that settles it, as a
/// program calls it.
pub fn with_unit_options(warning: &str, svg: &str, dxf: &str) -> String {
    warning
        .replace(
            "set the SVG user unit to",
            &format!("import again with {svg}"),
        )
        .replace(" 0.352778 mm, or save", " 0.352778, or save")
        .replace(
            "Choose inches (25.4 mm per unit) if appropriate",
            &format!("If so, import again with {dxf} 25.4"),
        )
}

/// Import closed outlines from an SVG document. Text and images are ignored.
pub fn import_svg(text: &str, options: &Options) -> Result<Import> {
    read_svg(text, options, false)
}

/// Inventory the document without chaining or requiring a closed part.
pub fn inspect_svg(text: &str, options: &Options) -> Result<ImportReport> {
    Ok(read_svg(text, options, true)?.report)
}

fn read_svg(text: &str, options: &Options, inspect_only: bool) -> Result<Import> {
    let report = ImportReport::new(options)?;
    let document = roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            allow_dtd: true,
            nodes_limit: 1_000_000,
            entity_resolver: None,
        },
    )
    .context("invalid SVG/XML; save as plain SVG and check its XML syntax")?;
    let root = document.root_element();
    ensure!(
        root.tag_name().name() == "svg",
        "the document root is not <svg>"
    );
    let mut warnings = Diagnostics::default();
    let page = svg_viewport::page(root, options, &mut warnings)?;
    let ids: HashMap<&str, roxmltree::Node> = document
        .descendants()
        .filter_map(|n| n.attribute("id").map(|id| (id, n)))
        .collect();
    let rules = svg_style::stylesheet(&document)?;
    let mut drawing = Drawing::default();
    let mut items = vec![];
    let mut counter = 0;
    let mut stack = vec![(
        root,
        Ok(Affine::IDENTITY),
        0_u32,
        svg_style::Style::default(),
        None,
    )];
    while let Some((node, parent, depth, parent_style, mut group)) = stack.pop() {
        if !node.is_element() {
            continue;
        }
        // Meant for one program only, and drawn by no other: Illustrator puts an
        // empty placeholder for its private data beside the drawing.
        if (node.attribute("requiredExtensions")).is_some_and(|e| !e.trim().is_empty()) {
            continue;
        }
        let name = node.tag_name().name();
        ensure!(
            node == root || name != "svg",
            "nested SVG viewports are not supported; save as a plain SVG with a single page and apply nested viewport transforms to its paths"
        );
        if matches!(
            name,
            "defs"
                | "clipPath"
                | "mask"
                | "symbol"
                | "pattern"
                | "marker"
                | "metadata"
                | "title"
                | "desc"
                | "style"
        ) {
            continue;
        }
        let style = parent_style.at(node, &rules);
        if node.has_tag_name("g") {
            drawing.known_layers.push(style.layer.clone());
            group = drawing.svg_names.enter(group, node);
        }
        let local = svg_transform(node.attribute("transform"))?;
        let ctm = if node == root {
            Ok(Affine::IDENTITY)
        } else {
            parent.map(|p| local.then(p))
        };
        if name == "use" {
            ensure!(depth < 16, "SVG <use> nesting is too deep");
            let href = node
                .attribute(("http://www.w3.org/1999/xlink", "href"))
                .or(node.attribute("href"))
                .unwrap_or("");
            if let Some(target) = href.strip_prefix('#').and_then(|id| ids.get(id)) {
                let shift = ctm.and_then(|parent| {
                    page.use_translation(node)
                        .map(|offset| offset.then(parent))
                        .map_err(|e| e.to_string())
                });
                let group = drawing.svg_names.enter(group, node);
                stack.push((*target, shift, depth + 1, style, group));
            } else {
                warnings.push(
                    ImportEntry::UnresolvedUse {
                        source: ImportSource::new(&style.layer, name, node.attribute("id")),
                        href: href.into(),
                    },
                    format!("unresolved <use> reference {href:?}"),
                );
            }
            continue;
        }
        counter += 1;
        let id = node.attribute("id");
        let source = Origin {
            label: id.map_or_else(|| format!("{name}-{counter}"), str::to_owned),
            location: ImportSource::new(&style.layer, name, id),
            color: String::new(),
        };
        let shape = svg_shape(&node, &source, &page);
        let user_pieces: Vec<(Point, Vec<Segment>)> = match (&shape, inspect_only) {
            (Ok(pieces), false) => pieces
                .iter()
                .map(|p| (p.start, p.segments.clone()))
                .collect(),
            _ => vec![],
        };
        let pieces = shape.and_then(|mut pieces| {
            if pieces.is_empty() {
                return Ok(pieces);
            }
            let total = ctm
                .as_ref()
                .map_err(|error| anyhow::anyhow!("{error}"))?
                .then(page.transform);
            for piece in &mut pieces {
                (piece.start, piece.segments) = map_segments(piece.start, &piece.segments, &total);
            }
            Ok(pieces)
        });
        let has_geometry = !matches!(&pieces, Ok(pieces) if pieces.is_empty());
        if has_geometry || matches!(name, "text" | "image" | "foreignObject") {
            let mut item = (!inspect_only).then(|| {
                let total = ctm.as_ref().ok().map(|c| c.then(page.transform));
                artwork::Item::new(node, &style, &rules, &page, total, user_pieces)
            });
            // Engraved text becomes lines, which every laser program reads alike.
            let lettered = name == "text"
                && !style.hidden
                && !options.live_text
                && engraving::engraved(options, &style.layer, &style.color(), name).is_some()
                && item
                    .as_mut()
                    .is_none_or(|item| item.draw_text(node, &style, &rules, &page));
            let ignored = if style.hidden {
                Some((SkipReason::Hidden, "hidden SVG entity"))
            } else if lettered {
                None
            } else if matches!(name, "text" | "image" | "foreignObject") {
                Some((
                    SkipReason::NotCutGeometry,
                    "not a cut outline (kept as artwork when it lies on a part); convert text to paths or trace the image to cut it",
                ))
            } else if style.color() == "none" {
                Some((SkipReason::NoStrokeOrFill, "SVG has no stroke or fill"))
            } else {
                None
            };
            items.extend(item);
            drawing.svg_names.outline(&source.label, node, group);
            drawing.entities.push(DrawingEntity {
                layer: style.layer.clone(),
                color: style.color(),
                kind: name.into(),
                id: id.map(str::to_owned),
                ignored,
                has_geometry,
                pieces,
                texts: vec![],
            });
        }
        if matches!(name, "text" | "image" | "foreignObject") {
            continue;
        }
        for child in node.children().collect::<Vec<_>>().into_iter().rev() {
            stack.push((child, ctm.clone(), depth, style.clone(), group));
        }
    }
    if !inspect_only {
        drawing.artwork = Some(items);
        drawing.artwork_rule = artwork::ArtworkRule::Svg;
    }
    let mut import = drawing.finish(options, warnings, report, inspect_only)?;
    if !page.sized {
        svg_viewport::note_guessed_size(&mut import, text, options);
    }
    Ok(import)
}

impl Affine {
    pub fn translation(t: Point) -> Self {
        Self {
            m: [[1.0, 0.0], [0.0, 1.0]],
            t,
        }
    }
}

// ---------------------------------------------------------------- DXF

/// Pairs of (group code, value) from an ASCII DXF file.
fn dxf_pairs(text: &str) -> Result<Vec<(i32, &str)>> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    ensure!(
        lines.len().is_multiple_of(2) || lines.last() == Some(&""),
        "truncated DXF group pairs"
    );
    let mut pairs = Vec::with_capacity(lines.len() / 2);
    for chunk in lines.chunks(2) {
        if chunk.len() < 2 {
            break;
        }
        let code: i32 = chunk[0]
            .parse()
            .with_context(|| format!("invalid DXF group code {:?}", chunk[0]))?;
        pairs.push((code, chunk[1]));
    }
    Ok(pairs)
}

struct Entity<'a> {
    kind: &'a str,
    codes: Vec<(i32, &'a str)>,
    // Repeated hidden block instances share the source entity. Only the
    // presence of geometry is needed for each instance's layer/colour count.
    hidden_geometry: std::cell::OnceCell<bool>,
}

impl<'a> Entity<'a> {
    fn get(&self, code: i32) -> Option<f64> {
        self.codes
            .iter()
            .find(|c| c.0 == code)
            .and_then(|c| c.1.parse().ok())
    }
    fn text(&self, code: i32) -> Option<&'a str> {
        self.codes.iter().find(|c| c.0 == code).map(|c| c.1)
    }
    fn all(&self, code: i32) -> Vec<f64> {
        self.codes
            .iter()
            .filter(|c| c.0 == code)
            .filter_map(|c| c.1.parse().ok())
            .collect()
    }
    /// Whether the extrusion's Z is negative, as with (0, 0, -1).
    fn flipped(&self) -> bool {
        self.get(230).is_some_and(|z| z < 0.0)
    }
    /// Extrusion (0, 0, -1) mirrors object coordinates across Y.
    fn ocs(&self) -> Affine {
        if self.flipped() {
            Affine {
                m: [[-1.0, 0.0], [0.0, 1.0]],
                t: [0.0, 0.0],
            }
        } else {
            Affine::IDENTITY
        }
    }
}

fn bulge_segment(from: Point, to: Point, bulge: f64) -> Segment {
    if bulge.abs() < 1e-12 {
        return Segment::Line { to };
    }
    let theta = 4.0 * bulge.atan();
    let c = [to[0] - from[0], to[1] - from[1]];
    let d = c[0].hypot(c[1]);
    let h = d / (2.0 * (theta / 2.0).tan());
    let n = [-c[1] / d, c[0] / d];
    let center = [
        (from[0] + to[0]) / 2.0 + n[0] * h,
        (from[1] + to[1]) / 2.0 + n[1] * h,
    ];
    let radius = d / (2.0 * (theta / 2.0).sin().abs());
    Segment::Arc {
        center,
        radii: [radius, radius],
        rotation: 0.0,
        start: (from[1] - center[1]).atan2(from[0] - center[0]),
        sweep: theta,
    }
}

/// Exact Bézier pieces of a non-rational B-spline by Boehm knot insertion.
fn bspline(degree: usize, knots: &[f64], controls: &[Point]) -> Result<(Point, Vec<Segment>)> {
    let points = nurbs::bezier_points(degree, knots, controls)?;
    let mut segments = vec![];
    for chunk in 0..(points.len() - 1) / degree {
        let p = &points[chunk * degree..=chunk * degree + degree];
        segments.push(match degree {
            1 => Segment::Line { to: p[1] },
            2 => Segment::Quad {
                control: p[1],
                to: p[2],
            },
            _ => Segment::Cubic {
                controls: [p[1], p[2]],
                to: p[3],
            },
        });
    }
    Ok((points[0], segments))
}

/// Rational spline pieces without an exact segment are approximated within
/// this fraction of the curve tolerance, so flattening stays within it.
const RATIONAL_SPLINE_FRACTION: f64 = 0.01;

/// Largest factor by which `a` stretches a length (its largest singular value).
fn largest_stretch(a: &Affine) -> f64 {
    let [[p, q], [r, s]] = a.m;
    let sum = p * p + q * q + r * r + s * s;
    let det = p * s - q * r;
    ((sum + (sum * sum - 4.0 * det * det).max(0.0).sqrt()) / 2.0).sqrt()
}

/// Read one drawing entity. `stretch` is the largest scale from its drawing
/// units to millimetres, which sets the accuracy of approximated curves.
fn dxf_entity(
    e: &Entity,
    effective_layer: &str,
    tolerance_mm: f64,
    stretch: f64,
    warnings: &mut Diagnostics,
) -> Result<Vec<(Point, Vec<Segment>)>> {
    let layer = e.text(8).unwrap_or("0").to_owned();
    let source = Origin {
        label: format!("{layer}:{}", e.kind),
        location: ImportSource::new(effective_layer, e.kind, None),
        color: String::new(),
    };
    let point = |x: i32, y: i32| -> Option<Point> { Some([e.get(x)?, e.get(y)?]) };
    // LINE, ELLIPSE and SPLINE store world coordinates, which their extrusion
    // doesn't move; only object-coordinate entities mirror.
    let ocs = match e.kind {
        "LINE" | "ELLIPSE" | "SPLINE" => Affine::IDENTITY,
        _ => e.ocs(),
    };
    let map = |start: Point, segments: Vec<Segment>| map_segments(start, &segments, &ocs);
    Ok(match e.kind {
        "LINE" => {
            let (Some(a), Some(b)) = (point(10, 20), point(11, 21)) else {
                bail!("LINE without endpoints");
            };
            vec![map(a, vec![Segment::Line { to: b }])]
        }
        "CIRCLE" | "ARC" => {
            let (Some(c), Some(r)) = (point(10, 20), e.get(40)) else {
                bail!("{} without centre or radius", e.kind);
            };
            let (start, sweep) = if e.kind == "CIRCLE" {
                (0.0, TAU)
            } else {
                let a = e.get(50).unwrap_or(0.0).to_radians();
                let b = e.get(51).unwrap_or(360.0).to_radians();
                let mut sweep = (b - a).rem_euclid(TAU);
                if sweep == 0.0 {
                    sweep = TAU;
                }
                (a, sweep)
            };
            let arc = Segment::Arc {
                center: c,
                radii: [r, r],
                rotation: 0.0,
                start,
                sweep,
            };
            let begin = [c[0] + r * start.cos(), c[1] + r * start.sin()];
            vec![map(begin, vec![arc])]
        }
        "ELLIPSE" => {
            let (Some(c), Some(m), Some(ratio)) = (point(10, 20), point(11, 21), e.get(40)) else {
                bail!("ELLIPSE without centre, axis or ratio");
            };
            let start = e.get(41).unwrap_or(0.0);
            let mut sweep = (e.get(42).unwrap_or(TAU) - start).rem_euclid(TAU);
            if sweep < 1e-12 {
                sweep = TAU;
            }
            // Parameters run counter-clockwise about the extrusion, so
            // (0, 0, -1) traces the ellipse the other way round.
            let (start, sweep) = if e.flipped() {
                (-start, -sweep)
            } else {
                (start, sweep)
            };
            let rx = m[0].hypot(m[1]);
            let arc = Segment::Arc {
                center: c,
                radii: [rx, rx * ratio],
                rotation: m[1].atan2(m[0]),
                start,
                sweep,
            };
            let mut probe = vec![];
            let begin = {
                let s = Segment::Arc {
                    center: c,
                    radii: [rx, rx * ratio],
                    rotation: m[1].atan2(m[0]),
                    start,
                    sweep: 0.0,
                };
                s.end()
            };
            probe.push(arc);
            vec![map(begin, probe)]
        }
        "LWPOLYLINE" => {
            if polyline_has_width(e, &[40, 41, 43]) {
                warn_polyline_width(warnings, &source);
            }
            let closed = e.get(70).is_some_and(|f| (f as i64) & 1 == 1);
            // Vertices and optional bulges appear in order: 10, 20, [42].
            let mut vertices: Vec<(Point, f64)> = vec![];
            let mut x = None;
            for &(code, value) in &e.codes {
                match code {
                    10 => x = value.parse::<f64>().ok(),
                    20 => {
                        if let (Some(xv), Ok(y)) = (x.take(), value.parse::<f64>()) {
                            vertices.push(([xv, y], 0.0));
                        }
                    }
                    42 => {
                        if let (Some(last), Ok(b)) = (vertices.last_mut(), value.parse::<f64>()) {
                            last.1 = b;
                        }
                    }
                    _ => {}
                }
            }
            polyline(&vertices, closed).map_or(vec![], |(s, segs)| vec![map(s, segs)])
        }
        "SPLINE" => {
            let flags = e.get(70).unwrap_or(0.0) as i64;
            let degree = e.get(71).unwrap_or(3.0) as usize;
            let knots = e.all(40);
            let xs = e.all(10);
            let ys = e.all(20);
            let controls: Vec<Point> = xs.iter().zip(&ys).map(|(&x, &y)| [x, y]).collect();
            let weights = e.all(41);
            // Weights that are all 1 leave the curve non-rational.
            if flags & 4 != 0 && weights.iter().any(|w| (w - 1.0).abs() > 1e-12) {
                let problem = if weights.len() != controls.len() {
                    Some(format!(
                        "its weights ({}) don't match its control points ({})",
                        weights.len(),
                        controls.len()
                    ))
                } else if !weights.iter().all(|w| w.is_finite() && *w > 0.0) {
                    Some("its weights must be finite and positive".to_owned())
                } else {
                    None
                };
                if let Some(problem) = problem {
                    warnings.push(
                        ImportEntry::Skipped {
                            source: source.location.clone(),
                            reason: SkipReason::RationalSpline,
                            count: 1,
                        },
                        format!("{source}: rational spline skipped; {problem}"),
                    );
                    return Ok(vec![]);
                }
                let within_mm = tolerance_mm * RATIONAL_SPLINE_FRACTION;
                let within = within_mm / stretch;
                return Ok(
                    match nurbs::rational_bspline(degree, &knots, &controls, &weights, within) {
                        Ok((s, segs, approximated)) => {
                            if approximated {
                                warnings.push(
                                    ImportEntry::RationalSplineApproximated {
                                        source: source.location.clone(),
                                        within_mm,
                                    },
                                    format!(
                                        "{source}: rational spline imported with cubic Béziers within {within_mm} mm where it has no exact arc or Bézier"
                                    ),
                                );
                            }
                            vec![map(s, segs)]
                        }
                        Err(err) => {
                            warnings.push(
                                ImportEntry::Skipped {
                                    source: source.location.clone(),
                                    reason: SkipReason::InvalidSpline,
                                    count: 1,
                                },
                                format!("{source}: {err}"),
                            );
                            vec![]
                        }
                    },
                );
            }
            if controls.is_empty() {
                let fx = e.all(11);
                let fy = e.all(21);
                ensure!(
                    fx.len() == fy.len(),
                    "SPLINE fit points need paired X and Y coordinates"
                );
                let mut points = fx.into_iter().zip(fy).map(|(x, y)| [x, y]);
                let start = points
                    .next()
                    .context("SPLINE without control or fit points")?;
                warnings.push(
                    ImportEntry::FitPointSpline {
                        source: source.location.clone(),
                    },
                    format!("{source}: fit-point spline imported as a polyline"),
                );
                let segs = points.map(|to| Segment::Line { to }).collect();
                return Ok(vec![map(start, segs)]);
            }
            match bspline(degree, &knots, &controls) {
                Ok((s, segs)) => vec![map(s, segs)],
                Err(err) => {
                    warnings.push(
                        ImportEntry::Skipped {
                            source: source.location.clone(),
                            reason: SkipReason::InvalidSpline,
                            count: 1,
                        },
                        format!("{source}: {err}"),
                    );
                    vec![]
                }
            }
        }
        "POLYLINE" | "VERTEX" | "SEQEND" | "INSERT" => unreachable!("handled by the caller"),
        other => {
            if !matches!(other, "POINT" | "VIEWPORT") {
                warnings.push(
                    ImportEntry::Skipped {
                        source: source.location.clone(),
                        reason: SkipReason::Unsupported,
                        count: 1,
                    },
                    format!("{source}: unsupported entity skipped"),
                );
            }
            vec![]
        }
    })
}

fn polyline_has_width(e: &Entity, codes: &[i32]) -> bool {
    e.codes.iter().any(|(code, value)| {
        codes.contains(code) && value.parse::<f64>().is_ok_and(|width| width != 0.0)
    })
}

fn warn_polyline_width(warnings: &mut Diagnostics, source: &Origin) {
    warnings.push(ImportEntry::PolylineWidth { source: source.location.clone() }, format!("{source}: polyline widths ignored; importing the centreline. Convert widths to closed outline paths in the source drawing if their outer edges must be cut"));
}

fn polyline(vertices: &[(Point, f64)], closed: bool) -> Option<(Point, Vec<Segment>)> {
    if vertices.len() < 2 {
        return None;
    }
    let mut segments = vec![];
    for i in 0..vertices.len() - 1 {
        segments.push(bulge_segment(
            vertices[i].0,
            vertices[i + 1].0,
            vertices[i].1,
        ));
    }
    if closed {
        let last = vertices[vertices.len() - 1];
        segments.push(bulge_segment(last.0, vertices[0].0, last.1));
    }
    Some((vertices[0].0, segments))
}

fn dxf_entities<'a>(pairs: &[(i32, &'a str)]) -> Vec<Entity<'a>> {
    let mut entities = vec![];
    let mut current: Option<Entity> = None;
    for &(code, value) in pairs {
        if code == 0 {
            if let Some(e) = current.take() {
                entities.push(e);
            }
            current = Some(Entity {
                kind: value,
                codes: vec![],
                hidden_geometry: Default::default(),
            });
        } else if let Some(e) = current.as_mut() {
            e.codes.push((code, value));
        }
    }
    if let Some(e) = current {
        entities.push(e);
    }
    entities
}

struct Block<'a> {
    base: Point,
    entities: Vec<Entity<'a>>,
}

/// The blocks of a DXF. CAD programs take "Slot" and "SLOT" for one name, so an INSERT can write its block in other
/// capitals. A block of exactly that name comes first.
#[derive(Default)]
struct Blocks<'a> {
    named: HashMap<String, Block<'a>>,
    /// From the name in small letters to the written one; None when blocks differ in nothing but their capitals.
    any_case: HashMap<String, Option<String>>,
}

impl<'a> Blocks<'a> {
    fn insert(&mut self, name: String, block: Block<'a>) {
        self.any_case
            .entry(name.to_lowercase())
            .and_modify(|written| {
                written.take_if(|written| *written != name);
            })
            .or_insert_with(|| Some(name.clone()));
        self.named.insert(name, block);
    }

    fn get(&self, name: &str) -> Option<&Block<'a>> {
        let other = || {
            self.named
                .get(self.any_case.get(&name.to_lowercase())?.as_ref()?)
        };
        self.named.get(name).or_else(other)
    }
}

struct DxfStyle {
    layer: String,
    color: String,
    hidden: bool,
    /// A paper-space INSERT places its block in paper space too.
    paper_space: bool,
}

impl Default for DxfStyle {
    fn default() -> Self {
        Self {
            layer: "0".into(),
            color: "aci:7".into(),
            hidden: false,
            paper_space: false,
        }
    }
}

fn dxf_style(
    e: &Entity,
    parent: &DxfStyle,
    layers: &HashMap<String, DxfStyle>,
    options: &Options,
) -> DxfStyle {
    let own = e.text(8).unwrap_or("0");
    let layer = if own == "0" {
        parent.layer.clone()
    } else {
        own.to_owned()
    };
    let table = layers.get(&layer.to_lowercase());
    let color = if let Some(rgb) = e.get(420) {
        format!("#{:06x}", (rgb as u32) & 0xffffff)
    } else {
        match e.get(62).unwrap_or(256.0) as i32 {
            0 => parent.color.clone(),
            256 => table.map_or_else(|| "aci:7".into(), |s| s.color.clone()),
            n => format!("aci:{}", n.unsigned_abs()),
        }
    };
    // A negative colour means the entity's layer is off, which listing the
    // layer overrides as it does the layer table's. 60=1 hides the entity
    // itself.
    let layer_off = e.get(62).is_some_and(|c| c < 0.0)
        && !selection::listed_layer(options, &layer)
        && engraving::engraved(options, &layer, "", "").is_none();
    DxfStyle {
        layer,
        color,
        hidden: parent.hidden
            || table.is_some_and(|l| l.hidden)
            || e.get(60) == Some(1.0)
            || layer_off,
        paper_space: parent.paper_space || e.get(67) == Some(1.0),
    }
}

/// Charge raw block records before expanding their transformed copies.
fn charge_block_records(
    remaining: &mut usize,
    rows: usize,
    columns: usize,
    records: usize,
) -> Result<()> {
    let cost = rows
        .checked_mul(columns)
        .and_then(|n| n.checked_mul(records.max(1)));
    *remaining = cost.and_then(|n| remaining.checked_sub(n)).context(
        "DXF block expansion exceeds one million records; split the drawing into smaller jobs",
    )?;
    Ok(())
}

/// Whether what follows its vertices ends a POLYLINE as well as the SEQEND that is not there, which LightBurn leaves out
/// of many when it exports arcs as lines. Another word, or a vertex further on, means that corners are missing.
fn ends_without_seqend(rest: &[Entity]) -> bool {
    let known = [
        "ARC",
        "CIRCLE",
        "ELLIPSE",
        "INSERT",
        "LINE",
        "LWPOLYLINE",
        "POINT",
        "POLYLINE",
        "SPLINE",
        "TEXT",
    ];
    let next = rest
        .iter()
        .find(|e| matches!(e.kind, "POLYLINE" | "VERTEX"));
    rest.first().is_none_or(|e| known.contains(&e.kind))
        && next.is_none_or(|e| e.kind == "POLYLINE")
}

#[allow(clippy::too_many_arguments)]
fn dxf_pieces(
    entities: &[Entity],
    blocks: &Blocks,
    transform: Affine,
    depth: u32,
    warnings: &mut Diagnostics,
    parent_style: &DxfStyle,
    layers: &HashMap<String, DxfStyle>,
    options: &Options,
    drawing: &mut Drawing,
    remaining_expansion: &mut usize,
) -> Result<()> {
    ensure!(
        depth < 16,
        "DXF block nesting is too deep; explode nested blocks in the source drawing"
    );
    // Millimetres per entity unit, at most; a degenerate placement keeps 1.
    let stretch = Some(largest_stretch(&transform))
        .filter(|s| s.is_finite() && *s > 0.0)
        .unwrap_or(1.0);
    let mut i = 0;
    while i < entities.len() {
        let e = &entities[i];
        let style = dxf_style(e, parent_style, layers, options);
        let mut pieces = vec![];
        let mut hidden_geometry = false;
        let read = (matches!(e.kind, "TEXT" | "MTEXT") && !style.hidden && !style.paper_space)
            .then(|| engraving::texts(e, &transform, stretch));
        if let Some(Ok(lines)) = &read {
            drawing
                .labels
                .extend(lines.iter().map(engraving::Text::label));
        }
        let texts = read
            .filter(|_| engraving::engraved(options, &style.layer, &style.color, e.kind).is_some());
        let ignored = if style.paper_space {
            Some((
                SkipReason::PaperSpace,
                "paper-space entity; move cut outlines to model space",
            ))
        } else if style.hidden {
            Some((SkipReason::Hidden, "hidden DXF entity or layer"))
        } else if let Some(texts) = &texts {
            texts
                .as_ref()
                .err()
                .map(|why| (SkipReason::NotCutGeometry, *why))
        } else if matches!(
            e.kind,
            "TEXT"
                | "MTEXT"
                | "DIMENSION"
                | "HATCH"
                | "LEADER"
                | "MLEADER"
                | "SOLID"
                | "ATTDEF"
                | "ATTRIB"
                | "IMAGE"
        ) {
            Some((
                SkipReason::NotCutGeometry,
                "not a cut outline, and left out of the exported files; name its layer, its colour or \"text\" for engraving if it is engraved, or explode/convert it to closed paths in the source drawing if it must be cut",
            ))
        } else {
            None
        };
        match e.kind {
            "POLYLINE" if style.paper_space => {
                // Count the ignored outline without parsing layout-only vertices.
                while entities.get(i + 1).is_some_and(|e| e.kind == "VERTEX") {
                    i += 1;
                }
                if entities.get(i + 1).is_some_and(|e| e.kind == "SEQEND") {
                    i += 1;
                }
            }
            "POLYLINE" => {
                let flags = e.get(70).unwrap_or(0.0) as i64;
                let mut has_width = polyline_has_width(e, &[40, 41]);
                let mut vertices = vec![];
                while let Some(v) = entities.get(i + 1).filter(|e| e.kind == "VERTEX") {
                    has_width |= polyline_has_width(v, &[40, 41]);
                    if let (Some(x), Some(y)) = (v.get(10), v.get(20)) {
                        vertices.push(([x, y], v.get(42).unwrap_or(0.0)));
                    }
                    i += 1;
                }
                if entities.get(i + 1).is_some_and(|e| e.kind == "SEQEND") {
                    i += 1;
                } else {
                    ensure!(
                        vertices.len() > 1 && ends_without_seqend(&entities[i + 1..]),
                        "POLYLINE on layer {:?} is missing its SEQEND; repair or re-export this DXF with polylines intact",
                        style.layer
                    );
                }
                if has_width {
                    warn_polyline_width(warnings, &Origin::dxf(&style.layer, "POLYLINE"));
                }
                if style.hidden {
                    hidden_geometry = vertices.len() >= 2;
                } else if let Some((s, segs)) = polyline(&vertices, flags & 1 != 0) {
                    // 3D POLYLINE vertices already use the block's world axes.
                    let placement = if flags & 8 != 0 {
                        transform
                    } else {
                        e.ocs().then(transform)
                    };
                    let (s, segs) = map_segments(s, &segs, &placement);
                    pieces.push(Piece {
                        start: s,
                        segments: segs,
                        source: Origin::dxf(&style.layer, "POLYLINE"),
                    });
                }
            }
            "SEQEND" | "VERTEX" => {
                i += 1;
                continue;
            }
            // The block definition can also be used in model space. Its children
            // need not repeat the paper-space flag of this particular instance.
            "INSERT" => {
                let name = e.text(2).unwrap_or("");
                if let Some(block) = blocks.get(name) {
                    let (sx, sy) = (e.get(41).unwrap_or(1.0), e.get(42).unwrap_or(1.0));
                    let r = e.get(50).unwrap_or(0.0).to_radians();
                    let (s, c) = r.sin_cos();
                    let at = [e.get(10).unwrap_or(0.0), e.get(20).unwrap_or(0.0)];
                    // A MINSERT repeats the block on a grid that turns with the
                    // INSERT but isn't scaled. Like ezdxf, a count below 1 reads
                    // as 1, and a spacing of 0 keeps one copy instead of stacking
                    // them.
                    let grid = |count: i32, spacing: i32| {
                        let step = e.get(spacing).unwrap_or(0.0);
                        let copies = if step == 0.0 {
                            1
                        } else {
                            (e.get(count).unwrap_or(1.0) as i16).max(1)
                        };
                        (0..copies).map(move |k| f64::from(k) * step)
                    };
                    let rows = grid(71, 45);
                    let columns = grid(70, 44);
                    charge_block_records(
                        remaining_expansion,
                        rows.len(),
                        columns.len(),
                        block.entities.len(),
                    )?;
                    for dy in rows {
                        for dx in columns.clone() {
                            let local = Affine {
                                m: [[c * sx, -s * sy], [s * sx, c * sy]],
                                t: [at[0] + c * dx - s * dy, at[1] + s * dx + c * dy],
                            };
                            dxf_pieces(
                                &block.entities,
                                blocks,
                                Affine::translation([-block.base[0], -block.base[1]])
                                    .then(local)
                                    .then(e.ocs())
                                    .then(transform),
                                depth + 1,
                                warnings,
                                &style,
                                layers,
                                options,
                                drawing,
                                remaining_expansion,
                            )?;
                        }
                    }
                } else {
                    warnings.push(
                        ImportEntry::UnknownBlock {
                            source: ImportSource::new(&style.layer, e.kind, None),
                            block: name.into(),
                        },
                        format!("unknown block {name:?} skipped"),
                    );
                }
            }
            _ if texts.is_some() => {}
            _ if ignored.is_none() => {
                for (s, segs) in dxf_entity(e, &style.layer, options.tolerance, stretch, warnings)?
                {
                    let (s, segs) = map_segments(s, &segs, &transform);
                    pieces.push(Piece {
                        start: s,
                        segments: segs,
                        source: Origin::dxf(&style.layer, e.kind),
                    });
                }
            }
            _ if style.hidden && !style.paper_space => {
                // Unreadable geometry counts in the inventory too. A layer
                // selected on a later import is read with its own diagnostics.
                hidden_geometry = *e.hidden_geometry.get_or_init(|| {
                    !matches!(dxf_entity(e, &style.layer, options.tolerance, stretch, &mut Diagnostics::default()), Ok(p) if p.is_empty())
                });
            }
            _ => {}
        }
        drawing.entities.push(DrawingEntity {
            layer: style.layer,
            color: style.color,
            kind: e.kind.into(),
            id: None,
            ignored,
            has_geometry: hidden_geometry || !pieces.is_empty(),
            pieces: Ok(pieces),
            texts: texts.and_then(Result::ok).unwrap_or_default(),
        });
        i += 1;
    }
    Ok(())
}

/// Import closed outlines from an ASCII DXF drawing (model space only).
pub fn import_dxf(text: &str, options: &Options) -> Result<Import> {
    read_dxf(text, options, false)
}

pub fn inspect_dxf(text: &str, options: &Options) -> Result<ImportReport> {
    Ok(read_dxf(text, options, true)?.report)
}

fn read_dxf(text: &str, options: &Options, inspect_only: bool) -> Result<Import> {
    let mut report = ImportReport::new(options)?;
    let pairs = dxf_pairs(text)?;
    let mut warnings = Diagnostics::default();
    let mut unit = None;
    let mut sections: HashMap<&str, Vec<(i32, &str)>> = HashMap::new();
    let mut unfinished = "";
    let mut i = 0;
    while i + 1 < pairs.len() {
        if pairs[i] == (0, "SECTION") && pairs[i + 1].0 == 2 {
            let name = pairs[i + 1].1;
            let begin = i + 2;
            let end = (begin..pairs.len())
                .find(|&j| pairs[j] == (0, "ENDSEC"))
                .unwrap_or_else(|| {
                    unfinished = name;
                    pairs.len()
                });
            sections.insert(name, pairs[begin..end].to_vec());
            i = end + 1;
        } else {
            i += 1;
        }
    }
    if let Some(header) = sections.get("HEADER")
        && let Some(pos) = header.iter().position(|p| *p == (9, "$INSUNITS"))
        && let Some(&(70, v)) = header.get(pos + 1)
    {
        // Millimetres per unit, exact by definition: the international inch,
        // foot, yard and mile, the US survey foot (1200/3937 m), and the IAU
        // astronomical unit, Julian light year and parsec (648000/π au).
        const AU_MM: f64 = 149_597_870_700_000.0;
        unit = match v.trim() {
            "1" => Some(25.4),
            "2" => Some(304.8),
            "3" => Some(1_609_344.0),
            "4" => Some(1.0),
            "5" => Some(10.0),
            "6" => Some(1000.0),
            "7" => Some(1e6),
            "8" => Some(25.4e-6),
            "9" => Some(0.0254),
            "10" => Some(914.4),
            "11" => Some(1e-7),
            "12" => Some(1e-6),
            "13" => Some(1e-3),
            "14" => Some(100.0),
            "15" => Some(1e4),
            "16" => Some(1e5),
            "17" => Some(1e12),
            "18" => Some(AU_MM),
            "19" => Some(9_460_730_472_580_800_000.0),
            "20" => Some(648_000.0 / PI * AU_MM),
            "21" => Some(1_200_000.0 / 3937.0),
            "0" => None,
            other => {
                bail!(
                    "unsupported $INSUNITS {other}; set the source drawing to a length unit (codes 1 to 21, such as mm or inches) and re-export with its units declared"
                );
            }
        };
    }
    let scale = unit.unwrap_or_else(|| {
        warnings.push(
            ImportEntry::UnitsMissing,
            format!(
                "no drawing units; {} {} mm per unit",
                if options.dxf_unit == 1.0 {
                    "assuming"
                } else {
                    "using the chosen"
                },
                options.dxf_unit
            ),
        );
        options.dxf_unit
    });
    report.guessed_name = text::guessed_name(&sections);
    // The report of an import that finds no part keeps its units; the part
    // extent is filled in once parts exist.
    report.units = Some(UnitReport {
        declared: unit.is_some(),
        mm_per_unit: scale,
        largest_dimension_in_drawing_units: None,
        possible_inches: false,
        likely_mm_per_unit: None,
    });
    let mut blocks = Blocks::default();
    if let Some(section) = sections.get("BLOCKS") {
        let entities = dxf_entities(section);
        let mut name = None;
        let mut base = [0.0, 0.0];
        let mut body = vec![];
        for e in entities {
            match e.kind {
                "BLOCK" => {
                    name = e.text(2).map(str::to_owned);
                    base = [e.get(10).unwrap_or(0.0), e.get(20).unwrap_or(0.0)];
                    body.clear();
                }
                "ENDBLK" => {
                    if let Some(n) = name.take() {
                        blocks.insert(
                            n,
                            Block {
                                base,
                                entities: std::mem::take(&mut body),
                            },
                        );
                    }
                }
                _ => body.push(e),
            }
        }
    }
    let entities = dxf_entities(
        sections
            .get("ENTITIES")
            .context("DXF has no ENTITIES section")?,
    );
    if unfinished == "ENTITIES" {
        let mut after = entities.iter().filter(|e| e.kind != "VERTEX").skip(1);
        let has_end = entities
            .iter()
            .filter(|e| e.kind != "VERTEX")
            .all(|e| after.next().is_some_and(|e| e.kind == "SEQEND") || e.kind != "POLYLINE");
        // The file can have broken off anywhere, so nothing tells whether the last corners are there.
        ensure!(
            has_end,
            "the DXF breaks off before the end of its ENTITIES section, and a POLYLINE in it is missing its SEQEND; save or export it again"
        );
    }
    let mut drawing = Drawing {
        listed_layers_override_names: true,
        artwork_rule: if inspect_only {
            artwork::ArtworkRule::None
        } else {
            artwork::ArtworkRule::Dxf
        },
        ..Drawing::default()
    };
    let mut layers = HashMap::new();
    for e in dxf_entities(sections.get("TABLES").map_or(&[], Vec::as_slice)) {
        if e.kind != "LAYER" {
            continue;
        }
        let name = e.text(2).unwrap_or("0").to_owned();
        drawing.known_layers.push(name.clone());
        // A listed layer is read even when it is off or frozen. An entity
        // hidden on its own, or inside an INSERT that is hidden on its own or
        // by a layer that isn't listed, stays hidden.
        let hidden = (e.get(62).is_some_and(|c| c < 0.0)
            || e.get(70).is_some_and(|f| f as u32 & 1 != 0))
            && !selection::listed_layer(options, &name)
            && engraving::engraved(options, &name, "", "").is_none();
        layers.insert(
            name.to_lowercase(),
            DxfStyle {
                layer: name,
                color: e.get(420).map_or_else(
                    || format!("aci:{}", (e.get(62).unwrap_or(7.0) as i32).unsigned_abs()),
                    |rgb| format!("#{:06x}", (rgb as u32) & 0xffffff),
                ),
                hidden,
                paper_space: false,
            },
        );
    }
    // Diagnose original records before INSERT expansion: repeated references
    // to one block are not duplicate entity handles. HEADER's HANDSEED is not
    // an entity either. Layer 0 is the implicit default in minimal DXFs.
    let mut handles = BTreeMap::<String, usize>::new();
    let mut undefined_layers = BTreeMap::<String, usize>::new();
    for section in ["BLOCKS", "ENTITIES"] {
        for entity in dxf_entities(sections.get(section).map_or(&[], Vec::as_slice)) {
            if let Some(handle) = entity.text(5) {
                let handle = handle.trim_start_matches('0').to_ascii_uppercase();
                if !handle.is_empty() {
                    *handles.entry(handle).or_default() += 1;
                }
            }
            if let Some(layer) = entity.text(8)
                && layer != "0"
                && !layers.contains_key(&layer.to_lowercase())
            {
                *undefined_layers.entry(layer.to_owned()).or_default() += 1;
            }
        }
    }
    for (handle, count) in handles.into_iter().filter(|(_, count)| *count > 1) {
        warnings.push(ImportEntry::DuplicateHandle {handle:handle.clone(),count}, format!("duplicate entity handle {handle} occurs in {count} DXF records; records are read separately. Audit or re-export the drawing to restore unique handles"));
    }
    for (layer, count) in undefined_layers {
        warnings.push(ImportEntry::UndefinedLayer {layer:layer.clone(),count}, format!("undefined layer {layer:?} is referenced by {count} DXF record(s); default layer properties are assumed. Define the layer or re-export to preserve its colour and visibility"));
    }
    let mut remaining_expansion = 1_000_000;
    dxf_pieces(
        &entities,
        &blocks,
        Affine::scale(scale),
        0,
        &mut warnings,
        &DxfStyle::default(),
        &layers,
        options,
        &mut drawing,
        &mut remaining_expansion,
    )?;
    let mut imported = drawing.finish(options, warnings, report, inspect_only)?;
    let extent = imported.parts.iter().map(|p| p.bounds).reduce(|a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    });
    let largest = extent.map(|b| (b[2] - b[0]).max(b[3] - b[1]) / scale);
    let possible_inches = unit.is_none() && largest.is_some_and(|size| size < 60.0);
    // The warning is for the default: a caller who chose a unit has decided.
    if possible_inches && options.dxf_unit == 1.0 {
        imported.report.entries.push(ImportEntry::PossibleInches);
        imported.warnings.push(format!("drawing units are missing and the largest selected dimension is {:.6} units (under 60); this may be an inches drawing. Choose inches (25.4 mm per unit) if appropriate; current scale is {scale} mm per unit. No automatic rescaling was applied",largest.unwrap()));
    }
    imported.report.units = Some(UnitReport {
        declared: unit.is_some(),
        mm_per_unit: scale,
        largest_dimension_in_drawing_units: largest,
        possible_inches,
        likely_mm_per_unit: possible_inches.then_some(25.4),
    });
    Ok(imported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_block_copies_retain_only_the_geometry_count() {
        let circle = dxf_entities(&[(0, "CIRCLE"), (10, "0"), (20, "0"), (40, "2")]);
        let mut blocks = Blocks::default();
        let base = [0., 0.];
        let entities = circle;
        blocks.insert("A".into(), Block { base, entities });
        let inserts = dxf_entities(&[
            (0, "INSERT"),
            (2, "A"),
            (60, "1"),
            (70, "2"),
            (44, "10"),
            (0, "INSERT"),
            (2, "A"),
        ]);
        let mut drawing = Drawing::default();
        let mut remaining = 100;
        dxf_pieces(
            &inserts,
            &blocks,
            Affine::IDENTITY,
            0,
            &mut Diagnostics::default(),
            &DxfStyle::default(),
            &HashMap::new(),
            &Options::default(),
            &mut drawing,
            &mut remaining,
        )
        .unwrap();
        let circles: Vec<_> = drawing
            .entities
            .iter()
            .filter(|e| e.kind == "CIRCLE")
            .collect();
        assert_eq!(circles.len(), 3);
        assert!(circles.iter().all(|e| e.has_geometry));
        for entity in &circles[..2] {
            assert!(entity.ignored.is_some());
            assert!(entity.pieces.as_ref().unwrap().is_empty());
        }
        assert!(circles[2].ignored.is_none());
        assert_eq!(circles[2].pieces.as_ref().unwrap().len(), 1);
    }

    /// boxes.py draws burn-relief loops that start and end on a slot corner.
    /// The nesting outline covers them; exports keep the exact curves.
    #[test]
    fn self_touching_relief_loops_get_a_covering_nesting_outline() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm" viewBox="0 0 100 50">
            <path id="relief" d="M 0 0 H 20 C 19.9 0 20 0.1 20 0 V 20 H 0 Z M 5 5 V 15 H 15 V 5 H 10 C 10 4.9 10.1 5 10 5 Z"/>
            <path id="outward" d="M 40 0 H 60 C 60.1 0 60 -0.1 60 0 V 20 H 40 Z"/>
        </svg>"#;
        let import = import_svg(svg, &Options::default()).unwrap();
        assert_eq!(import.parts.len(), 2, "{:?}", import.warnings);
        let identity = nestbolt_validator::RigidTransform {
            translation: [0.0, 0.0],
            rotation_radians: 0.0,
            mirrored: false,
        };
        for part in &import.parts {
            nestbolt_validator::Footprint::new(
                &part.polygon,
                nestbolt_validator::Units::Mm,
                identity,
            )
            .unwrap();
            // The exact contours keep the loops for cutting.
            assert!(
                part.outer
                    .segments
                    .iter()
                    .any(|s| matches!(s, Segment::Cubic { .. }))
            );
        }
        let relief = &import.parts[0];
        assert_eq!((relief.source.as_str(), relief.holes.len()), ("relief", 1));
        assert!((relief.area - 300.0).abs() < 0.05, "{}", relief.area);
        // An outward loop is a cut outside the square: the outline covers it.
        let outward = &import.parts[1];
        assert!(outward.bounds[2] > 60.02, "{:?}", outward.bounds);
        assert_eq!(import.warnings.len(), 2);
        assert!(
            import
                .warnings
                .iter()
                .all(|w| w.contains("touches itself") && !w.contains("skipped"))
        );
    }

    /// Collision shapes are single precision: vertices or edges that only
    /// merge there must count as touching.
    #[test]
    fn rings_must_stay_simple_in_single_precision() {
        let square = [[0.0, 0.0], [300.0, 0.0], [300.0, 200.0], [0.0, 200.0]];
        assert!(simple_in_f32(&square));
        // Two distinct vertices 1e-6 mm apart (but not neighbours) merge in f32.
        let pinch = [
            [0.0, 0.0],
            [150.0, 100.0],
            [300.0, 0.0],
            [300.0, 200.0],
            [150.000_001, 100.0],
            [0.0, 200.0],
        ];
        assert_eq!(touch_in_f32(&pinch), Some([150.0, 100.0]));
        // A vertex 1e-6 mm from a non-adjacent edge touches it in f32 (whose
        // spacing near 150 is 1.5e-5).
        let near = [
            [0.0, 0.0],
            [300.0, 0.0],
            [300.0, 100.0],
            [150.0, 149.999_999],
            [100.0, 150.0],
            [300.0, 150.0],
            [300.0, 200.0],
            [0.0, 200.0],
        ];
        assert!(!simple_in_f32(&near));
        assert_eq!(
            thin(vec![[0.0, 0.0], [5e-5, 0.0], [10.0, 0.0], [10.0, 10.0]]).len(),
            3
        );
    }

    /// A part left out for a crossing names the place, or its owner cannot find it.
    #[test]
    fn a_crossing_outline_is_left_out_with_its_position() {
        let plate = |d: &str| {
            format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm" viewBox="0 0 100 50"><g fill="none" stroke="#000"><rect x="60" width="20" height="20"/><path id="end" d="{d}"/></g></svg>"##
            )
        };
        for (drawing, at, text) in [
            // Edges that cross, and a corner on another edge.
            (
                "M0 3L20 3L17 0L17 20L0 20Z",
                [17.0, -3.0],
                "(17.000, -3.000)",
            ),
            ("M0 0L40 0L40 30L10 0L0 30Z", [10.0, 0.0], "(10.000, 0.000)"),
        ] {
            let import = import_svg(&plate(drawing), &Options::default()).unwrap();
            assert_eq!(import.parts.len(), 1, "{drawing}");
            assert_eq!(
                import.warnings,
                [format!(
                    "end: outline crosses or touches itself at {text} mm; part skipped"
                )]
            );
            let [ImportEntry::OutlineCrosses { source, at_mm }] = &import.report.entries[..] else {
                panic!("{:?}", import.report.entries);
            };
            assert_eq!(source.id.as_deref(), Some("end"));
            assert_eq!(*at_mm, Some(at));
        }
    }

    /// The lobes of an even bow tie cancel out, so its signed area is nothing. It is no
    /// empty outline all the same: like an uneven one it is closed, or skipped by name.
    #[test]
    fn an_even_bow_tie_is_no_empty_outline() {
        let read = |path: &str| {
            let svg = format!(
                r##"<svg width="200mm" height="100mm" viewBox="0 0 200 100"><g fill="none" stroke="#000"><rect id="plate" width="80" height="60"/><path id="bow" d="{path}"/></g></svg>"##
            );
            let import = import_svg(&svg, &Options::default()).unwrap();
            let entries = import.report.entries.iter();
            let empty = |e: &&ImportEntry| matches!(e, ImportEntry::DegenerateContour { .. });
            let crossed = entries
                .clone()
                .any(|e| matches!(e, ImportEntry::OutlineCrosses { .. }));
            let parts: Vec<_> = (import.parts.iter())
                .map(|p| (p.holes.len(), p.area.round()))
                .collect();
            (parts, crossed, entries.filter(empty).count())
        };
        // This one cannot be closed: no part, and the message for a crossing outline.
        assert_eq!(
            read("M100 0L140 30V0L100 30Z"),
            (vec![(0, 4800.0)], true, 0)
        );
        // These can: a part, and as a cutout they stay in their plate.
        let part = |right: &str| read(&format!("M120 20L140 30V10L120 20L100 {right}V10Z"));
        assert_eq!(part("30"), (vec![(0, 4800.0), (0, 400.0)], false, 0));
        assert_eq!(part("32"), (vec![(0, 4800.0), (0, 420.0)], false, 0));
        let cutout = |left: &str| read(&format!("M20 10L60 40V10L20 {left}Z"));
        assert_eq!(cutout("40"), (vec![(1, 4500.0)], false, 0));
        assert_eq!(cutout("41"), (vec![(1, 4485.0)], false, 0));
        // What lies in a lobe is a hole of the part, or a part in the cutout.
        let eight = "M100 0L140 40V0L100 40ZM105 15H107V25H105ZM133 15H135V25H133Z";
        assert_eq!(read(eight).0.len(), 2);
        assert_eq!(read(eight).0[1].0, 2);
        let nested = "M20 10L60 40V10L20 40ZM24 22H27V25H24Z";
        assert_eq!(read(nested).0, [(1, 4500.0), (0, 9.0)]);
        // A line drawn there and back encloses nothing, whatever its corners. Rounding gives
        // some of them an area, and they are no crossing outlines for that.
        for line in [
            "M100 10H150Z",
            "M100 10L150 35Z",
            "M100 10L140 10L140 40L140 10Z",
            "M100 10L140 50L120 30Z",
            "M100 10L119 53L103.8 18.6Z",
            "M100 10H140V40V25V10H120Z",
        ] {
            assert_eq!(read(line), (vec![(0, 4800.0)], false, 1), "{line}");
        }
        // A shape drawn round and back again is one that the import cannot read, not nothing.
        let both = "M100 10.1L140.3 13L137 50.7L103 47L137 50.7L140.3 13Z";
        assert_eq!(read(both), (vec![(0, 4800.0)], true, 0));
        // One inside a plate is a slit, which rounding keeps apart from nothing: it is cut.
        let slit = read("M20 30A25 25 0 0 1 60 30A25 25 0 0 0 20 30Z");
        assert_eq!(slit, (vec![(1, 4800.0)], false, 0));
    }

    /// Exported DXF writes each segment as an entity: the relief SPLINE that
    /// closes on a corner must stay in its outline, not become a tiny part.
    #[test]
    fn dxf_relief_loops_in_file_order_stay_in_their_outline() {
        let line = |a: [f64; 2], b: [f64; 2]| {
            format!(
                "0\nLINE\n8\nCUT\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
                a[0], a[1], b[0], b[1]
            )
        };
        let relief = "0\nSPLINE\n8\nCUT\n70\n8\n71\n3\n72\n8\n73\n4\n40\n0\n40\n0\n40\n0\n40\n0\n40\n1\n40\n1\n40\n1\n40\n1\n\
            10\n20\n20\n0\n10\n19.9\n20\n0\n10\n20\n20\n0.1\n10\n20\n20\n0\n";
        let dxf = format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}{}{}{}{}{}0\nENDSEC\n0\nEOF\n",
            line([0.0, 0.0], [20.0, 0.0]),
            relief,
            line([20.0, 0.0], [20.0, 20.0]),
            line([20.0, 20.0], [0.0, 20.0]),
            line([0.0, 20.0], [0.0, 0.0]),
            line([40.0, 0.0], [50.0, 0.0]),
        );
        let import = import_dxf(&dxf, &Options::default()).unwrap();
        assert_eq!(import.parts.len(), 1, "{:?}", import.warnings);
        assert!((import.parts[0].area - 400.0).abs() < 0.05);
        assert!(
            import.parts[0]
                .outer
                .segments
                .iter()
                .any(|s| matches!(s, Segment::Cubic { .. }))
        );
        assert!(import.warnings.iter().any(|w| w.contains("touches itself")));
    }

    #[test]
    fn svg_frame_with_hole_and_rounded_rectangle() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="50mm" viewBox="0 0 100 50">
            <path id="frame" d="M 0 0 H 60 V 40 H 0 Z M 10 10 V 30 H 50 V 10 Z"/>
            <rect id="tab" x="70" y="5" width="20" height="10" rx="2"/>
            <circle cx="80" cy="35" r="5" transform="translate(1,1)"/>
            <g transform="scale(2)"><line x1="0" y1="0" x2="5" y2="5"/></g>
        </svg>"#;
        let import = import_svg(svg, &Options::default()).unwrap();
        assert_eq!(import.parts.len(), 3);
        let frame = import.parts.iter().find(|p| p.source == "frame").unwrap();
        assert_eq!(frame.holes.len(), 1);
        assert!((frame.area - (2400.0 - 800.0)).abs() < 1e-6);
        let circle = import
            .parts
            .iter()
            .find(|p| p.holes.is_empty() && p.source != "tab")
            .unwrap();
        assert!((circle.area - PI * 25.0).abs() < 0.15);
        // Y-up: the circle centre (81, 36) in SVG maps to y = -36; polygon
        // vertices lie on the circle, so the bounds are within the tolerance.
        assert!((circle.bounds[1] + 41.0).abs() < 0.01 && (circle.bounds[0] - 76.0).abs() < 0.01);
        assert!(
            import.warnings.iter().any(|w| w.contains("open path")),
            "{:?}",
            import.warnings
        );
    }

    #[test]
    fn svg_arcs_match_the_endpoint_definition() {
        for (large, sweep) in [(false, false), (false, true), (true, false), (true, true)] {
            let s = svg_arc([0.0, 0.0], 10.0, 6.0, 30.0, large, sweep, [8.0, 3.0]);
            assert!(dist(s.end(), [8.0, 3.0]) < 1e-9);
            if let Segment::Arc { sweep: d, .. } = s {
                assert_eq!(d > 0.0, sweep);
                assert_eq!(d.abs() > PI, large);
            }
        }
    }

    #[test]
    fn dxf_lines_arcs_bulges_and_splines_close_into_parts() {
        let dxf = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
            0\nLINE\n8\nCUT\n10\n0\n20\n0\n11\n2\n21\n0\n\
            0\nARC\n8\nCUT\n10\n2\n20\n1\n40\n1\n50\n270\n51\n90\n\
            0\nLINE\n8\nCUT\n10\n2\n20\n2\n11\n0\n21\n2\n\
            0\nLINE\n8\nCUT\n10\n0\n20\n2\n11\n0\n21\n0\n\
            0\nLWPOLYLINE\n8\nCUT\n90\n2\n70\n1\n10\n10\n20\n0\n42\n1\n10\n12\n20\n0\n42\n1\n\
            0\nSPLINE\n8\nCUT\n70\n8\n71\n3\n72\n8\n73\n4\n40\n0\n40\n0\n40\n0\n40\n0\n40\n1\n40\n1\n40\n1\n40\n1\n\
            10\n20\n20\n0\n10\n20\n20\n2\n10\n22\n20\n2\n10\n22\n20\n0\n\
            0\nLINE\n8\nCUT\n10\n22\n20\n0\n11\n20\n21\n0\n\
            0\nENDSEC\n0\nEOF\n";
        let import = import_dxf(dxf, &Options::default()).unwrap();
        assert_eq!(import.parts.len(), 3, "{:?}", import.warnings);
        // Inches to millimetres.
        let stadium = import.parts.iter().find(|p| p.bounds[0] < 1.0).unwrap();
        let expected = (4.0 + PI / 2.0) * 25.4 * 25.4;
        assert!((stadium.area - expected).abs() / expected < 1e-4);
        let disc = import
            .parts
            .iter()
            .find(|p| (p.bounds[0] - 254.0).abs() < 1e-6)
            .unwrap();
        // Chords sit inside the arc by at most the 0.005 mm tolerance.
        assert!((disc.area - PI * 25.4 * 25.4).abs() / (PI * 645.16) < 1e-3);
    }

    const MM_HEADER: &str =
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n";
    const DOWN: &str = "210\n0\n220\n0\n230\n-1\n";

    /// LINE and SPLINE keep world coordinates under extrusion (0, 0, -1);
    /// CIRCLE is in object coordinates, whose X axis then points left.
    #[test]
    fn negative_extrusion_mirrors_only_object_coordinate_entities() {
        let dxf = format!(
            "{MM_HEADER}\
            0\nLINE\n8\nCUT\n10\n100\n20\n0\n11\n150\n21\n0\n{DOWN}\
            0\nLINE\n8\nCUT\n10\n150\n20\n0\n11\n150\n21\n50\n{DOWN}\
            0\nLINE\n8\nCUT\n10\n150\n20\n50\n11\n100\n21\n50\n{DOWN}\
            0\nSPLINE\n8\nCUT\n70\n8\n71\n1\n72\n4\n73\n2\n40\n0\n40\n0\n40\n1\n40\n1\n\
            10\n100\n20\n50\n10\n100\n20\n0\n{DOWN}\
            0\nCIRCLE\n8\nCUT\n10\n300\n20\n0\n40\n10\n{DOWN}\
            0\nENDSEC\n0\nEOF\n"
        );
        let import = import_dxf(&dxf, &Options::default()).unwrap();
        assert_eq!(import.parts.len(), 2, "{:?}", import.warnings);
        let square = import.parts.iter().find(|p| p.bounds[0] > 0.0).unwrap();
        assert!(
            (square.bounds[0] - 100.0).abs() < 1e-9 && (square.bounds[2] - 150.0).abs() < 1e-9,
            "{:?}",
            square.bounds
        );
        let circle = import.parts.iter().find(|p| p.bounds[0] < 0.0).unwrap();
        assert!(
            (circle.bounds[0] + 310.0).abs() < 0.01 && (circle.bounds[2] + 290.0).abs() < 0.01,
            "{:?}",
            circle.bounds
        );
    }

    /// An ELLIPSE's parameters run counter-clockwise about its extrusion, so
    /// under (0, 0, -1) the half from 0 to pi passes below the centre.
    #[test]
    fn negative_extrusion_reverses_ellipse_parameters() {
        let dxf = format!(
            "{MM_HEADER}\
            0\nELLIPSE\n8\nCUT\n10\n125\n20\n50\n11\n25\n21\n0\n40\n0.4\n41\n0\n42\n{PI}\n{DOWN}\
            0\nLINE\n8\nCUT\n10\n100\n20\n50\n11\n150\n21\n50\n{DOWN}\
            0\nENDSEC\n0\nEOF\n"
        );
        let import = import_dxf(&dxf, &Options::default()).unwrap();
        assert_eq!(import.parts.len(), 1, "{:?}", import.warnings);
        let b = import.parts[0].bounds;
        assert!(
            (b[0] - 100.0).abs() < 0.01 && (b[2] - 150.0).abs() < 0.01,
            "{b:?}"
        );
        assert!(
            (b[1] - 40.0).abs() < 0.01 && (b[3] - 50.0).abs() < 0.01,
            "{b:?}"
        );
    }

    #[test]
    fn nested_array_expansion_shares_one_record_budget() {
        let mut remaining = 10;
        charge_block_records(&mut remaining, 2, 2, 2).unwrap();
        assert_eq!(remaining, 2);
        assert!(charge_block_records(&mut remaining, 1, 2, 2).is_err());
        assert_eq!(remaining, 2);
        charge_block_records(&mut remaining, 1, 2, 0).unwrap();
        assert_eq!(remaining, 0);
    }

    #[test]
    fn paper_space_block_does_not_add_model_cut_paths() {
        let dxf = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
            0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nBOLT\n\
            0\nLWPOLYLINE\n8\nCUT\n90\n4\n70\n1\n\
            10\n0\n20\n0\n10\n10\n20\n0\n10\n10\n20\n8\n10\n0\n20\n8\n0\nENDBLK\n\
            0\nBLOCK\n2\nDETAIL\n0\nINSERT\n2\nBOLT\n10\n2\n20\n4\n0\nENDBLK\n0\nENDSEC\n\
            0\nSECTION\n2\nENTITIES\n0\nINSERT\n2\nDETAIL\n10\n20\n20\n30\n\
            0\nINSERT\n8\nTITLE\n67\n1\n2\nDETAIL\n10\n100\n20\n120\n0\nENDSEC\n0\nEOF\n";
        let import = import_dxf(dxf, &Options::default()).unwrap();
        assert_eq!(import.parts.len(), 1);
        assert_eq!(import.parts[0].bounds, [22.0, 34.0, 32.0, 42.0]);
        let title = import
            .report
            .layers
            .iter()
            .find(|l| l.name == "TITLE")
            .unwrap();
        // Both the outer instance and its layer-0 nested INSERT inherit TITLE.
        assert_eq!(title.entities, 2);
        assert_eq!(title.selected_entities, 0);
    }

    #[test]
    fn a_block_is_found_whatever_the_capitals_of_its_name() {
        // A plate, and a round hole in it from a block; each block's hole has a radius of its own.
        let holes = |blocks: &[&str], placed: &str| {
            let blocks = (blocks.iter().zip(3..))
                .map(|(name, r)| {
                    format!(
                        "0\nBLOCK\n2\n{name}\n0\nCIRCLE\n8\nCUT\n10\n0\n20\n0\n40\n{r}\n0\nENDBLK\n"
                    )
                })
                .collect::<String>();
            let dxf = format!(
                "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nBLOCKS\n{blocks}0\nENDSEC\n\
                 0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nCUT\n90\n4\n70\n1\n10\n0\n20\n0\n10\n80\n20\n0\n10\n80\n20\n40\n\
                 10\n0\n20\n40\n0\nINSERT\n8\nCUT\n2\n{placed}\n10\n30\n20\n20\n0\nENDSEC\n0\nEOF\n"
            );
            let import = import_dxf(&dxf, &Options::default()).unwrap();
            assert_eq!(import.parts.len(), 1);
            let radii = (import.parts[0].holes.iter())
                .map(|hole| (hole.length() / std::f64::consts::TAU).round() as u32)
                .collect::<Vec<_>>();
            let told =
                (import.warnings.iter()).any(|w| w.contains(&format!("unknown block {placed:?}")));
            (radii, told)
        };
        assert_eq!(holes(&["SLOT"], "Slot"), (vec![3], false));
        assert_eq!(holes(&["NÚT 1"], "Nút 1"), (vec![3], false));
        // A program that takes them for two names means the one that it wrote.
        assert_eq!(holes(&["SLOT", "slot"], "slot"), (vec![4], false));
        assert_eq!(holes(&["SLOT", "slot"], "SLOT"), (vec![3], false));
        // Nobody can say which of the two this is.
        assert_eq!(holes(&["SLOT", "slot"], "Slot"), (vec![], true));
        assert_eq!(holes(&["SLOT"], "Slots"), (vec![], true));
    }

    #[test]
    fn legacy_polyline_uses_world_vertices_only_in_3d_mode() {
        // The same off-origin outline appears twice. Its 2D vertices are in
        // object coordinates and its 3D vertices are in block coordinates.
        let mut entities = String::new();
        for (flags, vertex_flags) in [(1, 0), (9, 32)] {
            entities.push_str(&format!("0\nPOLYLINE\n70\n{flags}\n{DOWN}"));
            for (x, y) in [(10, 2), (15, 2), (10, 8)] {
                entities.push_str(&format!(
                    "0\nVERTEX\n70\n{vertex_flags}\n10\n{x}\n20\n{y}\n30\n0\n"
                ));
            }
            entities.push_str("0\nSEQEND\n");
        }
        let dxf = format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
             0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nPAIR\n10\n0\n20\n0\n\
             {entities}0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
             0\nINSERT\n2\nPAIR\n10\n100\n20\n50\n0\nENDSEC\n0\nEOF\n"
        );
        let import = import_dxf(&dxf, &Options::default()).unwrap();
        let mut bounds: Vec<_> = import.parts.iter().map(|part| part.bounds).collect();
        bounds.sort_by(|a, b| a[0].total_cmp(&b[0]));
        assert_eq!(
            bounds,
            [[85.0, 52.0, 90.0, 58.0], [110.0, 52.0, 115.0, 58.0]]
        );
    }

    #[test]
    fn bspline_knot_insertion_reproduces_the_curve() {
        // A clamped cubic with one interior knot: compare against de Boor.
        let knots = [0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0];
        let controls = [[0.0, 0.0], [1.0, 3.0], [3.0, 4.0], [5.0, 1.0], [6.0, 0.0]];
        let (start, segments) = bspline(3, &knots, &controls).unwrap();
        assert_eq!(segments.len(), 2);
        let de_boor = |u: f64| {
            let k = if u >= 0.5 { 4 } else { 3 };
            let mut d: Vec<Point> = (0..=3).map(|j| controls[j + k - 3]).collect();
            for r in 1..=3 {
                for j in (r..=3).rev() {
                    let i = j + k - 3;
                    let a = (u - knots[i]) / (knots[i + 4 - r] - knots[i]);
                    d[j] = [
                        (1.0 - a) * d[j - 1][0] + a * d[j][0],
                        (1.0 - a) * d[j - 1][1] + a * d[j][1],
                    ];
                }
            }
            d[3]
        };
        let bezier = |p: [Point; 4], t: f64| {
            let s = 1.0 - t;
            let w = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
            [
                (0..4).map(|i| w[i] * p[i][0]).sum::<f64>(),
                (0..4).map(|i| w[i] * p[i][1]).sum::<f64>(),
            ]
        };
        let mut from = start;
        for (i, s) in segments.iter().enumerate() {
            let Segment::Cubic { controls: c, to } = s else {
                panic!("cubic")
            };
            for step in 0..=10 {
                let t = f64::from(step) / 10.0;
                let u = 0.5 * (i as f64 + t);
                let expected = de_boor(u.min(0.999_999_999));
                assert!(dist(bezier([from, c[0], c[1], *to], t), expected) < 1e-6);
            }
            from = *to;
        }
    }
}

#[cfg(test)]
mod fuzz {
    use super::*;
    use proptest::prelude::*;

    /// Each loop's parent by testing every other loop.
    fn full_scan_parents(
        loops: &[(Contour, Vec<Point>, Origin)],
        areas: &[f64],
    ) -> Vec<Option<usize>> {
        (0..loops.len())
            .map(|i| {
                let probe = loops[i].1[0];
                (0..loops.len())
                    .filter(|&j| j != i && areas[j] > areas[i] && contains(&loops[j].1, probe))
                    .min_by(|&a, &b| areas[a].total_cmp(&areas[b]))
            })
            .collect()
    }

    fn closed_loop(points: Vec<Point>) -> (Contour, Vec<Point>, Origin) {
        let contour = Contour {
            start: points[0],
            segments: vec![],
        };
        (contour, points, Origin::dxf("0", "LWPOLYLINE"))
    }

    #[test]
    fn a_parent_holding_a_point_a_rounding_error_outside_its_bounds_is_found() {
        // The even-odd test puts the small loop's first point, one ulp left of
        // the triangle's bounds, inside the triangle. Squares around them make
        // a lookup structure split exactly at the triangle's left edge.
        let mut loops = vec![
            closed_loop(vec![[8.0, 0.98], [19.85, 4.29], [14.4, 5.37]]),
            closed_loop(vec![[7.999999999999998, 0.98], [7.5, 0.5], [7.5, 1.5]]),
        ];
        for k in 0..14 {
            let x = 4.0 + f64::from(k) * 2.4;
            loops.push(closed_loop(vec![
                [x, -1.0],
                [x + 0.5, -1.0],
                [x + 0.5, -0.5],
                [x, -0.5],
            ]));
            loops.push(closed_loop(vec![
                [x, 6.5],
                [x + 0.5, 6.5],
                [x + 0.5, 7.0],
                [x, 7.0],
            ]));
        }
        let areas: Vec<f64> = loops.iter().map(|l| signed_area(&l.1).abs()).collect();
        let expected = full_scan_parents(&loops, &areas);
        assert_eq!(expected[1], Some(0));
        assert_eq!(parents(&loops, &areas), expected);
    }

    #[test]
    fn a_parent_holding_a_point_past_an_edge_a_few_subnormals_tall_is_found() {
        // The even-odd test rounds the crossing of the edge from (0.3, 1.5e-323)
        // to (0, 0) well past its end, putting a point 0.01 mm right of the
        // triangle's bounds inside it.
        let loops = vec![
            closed_loop(vec![[0.3, 1.5e-323], [0.0, 0.0], [-1.0, 1.0]]),
            closed_loop(vec![[0.31, 1e-323], [0.5, 0.5], [0.31, 0.5]]),
        ];
        let areas: Vec<f64> = loops.iter().map(|l| signed_area(&l.1).abs()).collect();
        let expected = full_scan_parents(&loops, &areas);
        assert_eq!(parents(&loops, &areas), expected);
    }

    const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20"><path d="M 0 0 L 10 0 A 5 5 0 0 1 10 10 Z"/><circle cx="30" cy="10" r="4"/></svg>"#;
    const DXF: &str = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\n0\n90\n3\n70\n1\n10\n0\n20\n0\n10\n5\n20\n0\n42\n0.5\n10\n5\n20\n5\n0\nENDSEC\n0\nEOF\n";

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]
        /// Arbitrary text must give an error or parts, never a panic.
        #[test]
        fn arbitrary_text_never_panics(text in ".{0,400}") {
            let _ = import_svg(&text, &Options::default());
            let _ = import_dxf(&text, &Options::default());
        }

        /// Truncated or byte-damaged valid files must not panic either.
        #[test]
        fn damaged_files_never_panic(cut in 0usize..400, at in 0usize..400, byte in 32u8..127) {
            for source in [SVG, DXF] {
                let mut bytes = source.as_bytes().to_vec();
                bytes.truncate(cut.min(bytes.len()));
                if !bytes.is_empty() {
                    let i = at % bytes.len();
                    bytes[i] = byte;
                }
                let text = String::from_utf8_lossy(&bytes);
                let _ = import_svg(&text, &Options::default());
                let _ = import_dxf(&text, &Options::default());
            }
        }

        /// The tree search finds the same parent as testing every loop: the
        /// smallest larger loop holding the first point, the first on ties.
        /// Few sizes and centres give nesting, touching and duplicate loops.
        #[test]
        fn loop_parents_match_a_full_scan(shapes in proptest::collection::vec(
            (0u8..4, 0u8..4, 1u8..6, 3usize..9, 0u8..3), 1..40,
        )) {
            let loops: Vec<(Contour, Vec<Point>, Origin)> = shapes
                .iter()
                .map(|&(cx, cy, r, sides, turn)| {
                    let (cx, cy, r) = (f64::from(cx) * 3.0, f64::from(cy) * 3.0, f64::from(r) * 2.0);
                    let points: Vec<Point> = (0..sides)
                        .map(|k| {
                            let a = TAU * k as f64 / sides as f64 + f64::from(turn) * 0.3;
                            [cx + r * a.cos(), cy + r * a.sin()]
                        })
                        .collect();
                    closed_loop(points)
                })
                .collect();
            let areas: Vec<f64> = loops.iter().map(|l| signed_area(&l.1).abs()).collect();
            prop_assert_eq!(parents(&loops, &areas), full_scan_parents(&loops, &areas));
        }

        /// Random path data stays finite and bounded when it imports.
        #[test]
        fn random_paths_import_finite_parts(points in proptest::collection::vec((-50.0..50.0f64, -50.0..50.0f64), 3..12)) {
            let d: String = points.iter().enumerate().map(|(i, (x, y))| {
                format!("{} {x:.3} {y:.3} ", if i == 0 { "M" } else { "L" })
            }).collect::<String>() + "Z";
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-60 -60 120 120" width="120mm"><path d="{d}"/></svg>"#);
            if let Ok(import) = import_svg(&svg, &Options::default()) {
                for p in import.parts {
                    prop_assert!(p.area.is_finite() && p.area >= 0.0);
                    prop_assert!(p.bounds.iter().all(|v| v.is_finite() && v.abs() <= 200.0));
                }
            }
        }
    }
}
