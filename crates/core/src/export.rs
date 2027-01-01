//! Per-sheet SVG and DXF export of placed parts. Each placement applies its
//! rigid transform to the part's original contours, so lines, arcs, Béziers
//! and splines are written as curves, never re-polygonised. Ordered DXF starts
//! use bounded cubic spans for non-circular arcs (see `ordered`). Parts without
//! source curves (polygon jobs) are written as straight segments.
//!
//! An SVG part that kept artwork (`Outline::artwork`) is written as one group
//! per placement, whose transform carries the placement: its contours in their
//! source colours and its sanitised artwork elements. DXF exports write the
//! cut contours only.
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};
use std::fmt::Write as _;

use anyhow::{Context, Result, ensure};
use nestbolt_validator::job::{Job, Layout};

use crate::curves::{Affine, Contour, Segment};
use crate::import::engraving::{Engraved, Mark, layer_colors, layer_names, mark};

/// Exact outlines of one part type: an outer contour and its holes.
#[derive(Clone, Debug)]
pub struct Outline {
    pub outer: Contour,
    pub holes: Vec<Contour>,
    /// SVG source colours and elements that move with each placement in SVG
    /// exports. None writes the contours on CUT.
    pub artwork: Option<crate::import::PartArtwork>,
}

impl Outline {
    /// Straight-segment outline of a polygon part.
    pub fn from_polygon(polygon: &nestbolt_validator::Polygon) -> Self {
        let ring = |points: &[[f64; 2]]| Contour {
            start: points[0],
            segments: points[1..]
                .iter()
                .chain(std::iter::once(&points[0]))
                .map(|&to| Segment::Line { to })
                .collect(),
        };
        Self {
            outer: ring(&polygon.outer),
            holes: polygon.holes.iter().map(|h| ring(h)).collect(),
            artwork: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Draw the sheet boundary in its own group or layer, SHEET, and its damaged
    /// areas on DEFECT.
    pub sheet_outline: bool,
    /// Write splines and elliptical arcs in DXF files as circular arcs and
    /// lines, within 0.01 mm.
    pub dxf_arcs: bool,
    /// Write DXF files in inches, as `$INSUNITS` then says, not in millimetres.
    pub dxf_inches: bool,
}

/// Locally verified LightBurn 2.1.01 operation colours (docs/LBRN2.md).
#[derive(Clone, Copy)]
enum Layer {
    Cut,
    Common,
    Leadin,
    Sheet,
}

impl Layer {
    const ALL: [Self; 4] = [Self::Cut, Self::Common, Self::Leadin, Self::Sheet];
    fn name(self) -> &'static str {
        match self {
            Self::Cut => "CUT",
            Self::Common => "COMMON",
            Self::Leadin => "LEADIN",
            Self::Sheet => "SHEET",
        }
    }
    fn rgb(self) -> u32 {
        match self {
            Self::Cut => 0x000000,
            Self::Common => 0x0000ff,
            Self::Leadin => 0xff0000,
            Self::Sheet => 0xf36926,
        }
    }
    fn aci(self) -> u8 {
        match self {
            Self::Cut => 7,
            Self::Common => 5,
            Self::Leadin => 1,
            Self::Sheet => 30,
        }
    }
}

/// Damaged areas, in the colour of LightBurn's tool layer T2, which has no output.
/// Only drawings that show one have this layer.
const DEFECT: (&str, u8, u32) = ("DEFECT", 150, 0x0c96d9);
/// The offcut line, in LightBurn's C10, which engraving never gets. Only drawings with
/// such a line have this layer.
const OFFCUT: (&str, u8, u32) = ("OFFCUT", 12, 0xa00000);
/// Cuts that break up the skeleton, in LightBurn's C09, which engraving never gets either;
/// its C05 and C13 can take a SHEET outline (docs/LBRN2.md). Only drawings with such cuts
/// have this layer.
const SKELETON: (&str, u8, u32) = ("SKELETON", 172, 0x0000a0);

/// Optional toolpaths in sheet coordinates, in millimetres, computed by the
/// caller: the exporter never generates compensation, leads or cut order.
/// Open paths stay open. Part outlines remain on CUT, as drawn or as given by
/// `original_cuts`.
#[derive(Default)]
pub struct ReviewPaths {
    pub common: Vec<Contour>,
    pub leadin: Vec<Contour>,
    /// Cuts that break up the scrap between the parts, on SKELETON.
    pub skeleton: Vec<Contour>,
    /// The cut that separates the sheet's leftover, on OFFCUT.
    pub offcut: Vec<Contour>,
    /// Exact start overrides in contour order (outer, then holes), keyed by
    /// `part_id#copy_index`. None retains that contour's original start.
    /// Overrides for placements on other sheets are ignored.
    pub starts: HashMap<String, Vec<Option<ContourStart>>>,
    /// Cutting paths in world mm that replace each placed copy's contours on
    /// CUT, keyed like `starts`: originals reconstructed from the retained
    /// source document, or tool-path outlines without their shared stretches.
    /// Non-cutting artwork never belongs in this map.
    pub original_cuts: CutPaths,
    /// Keep every part's contours on CUT, as common-line and lead workflows
    /// expect; SVG artwork elements still move with each placement.
    pub outlines_on_cut: bool,
}

/// Each placed copy's cutting paths, keyed by `part_id#copy_index`.
pub type CutPaths = HashMap<String, Vec<CutPath>>;

#[derive(Clone, Debug)]
pub struct CutPath {
    pub curve: Contour,
    pub closed: bool,
}

mod ordered;

#[derive(Clone, Copy, Debug, serde::Serialize, schemars::JsonSchema)]
pub struct ContourStart {
    pub segment: usize,
    pub parameter: f64,
}

fn apply_starts(parts: &mut [(String, Vec<Contour>)], review: &ReviewPaths) -> Result<()> {
    for (id, contours) in parts {
        if let Some(starts) = review.starts.get(id) {
            ensure!(
                starts.len() == contours.len(),
                "contour start count differs for {id}"
            );
            for (index, (contour, start)) in contours.iter_mut().zip(starts).enumerate() {
                if let Some(start) = start {
                    ensure!(
                        review.original_cuts.get(id).is_none_or(|p| p[index].closed),
                        "open cut cannot receive a closed contour start"
                    );
                    *contour = contour.restarted(start.segment, start.parameter)?;
                }
            }
        }
    }
    Ok(())
}

fn outlines<'a>(
    job: &'a Job,
    curves: &'a HashMap<String, Outline>,
) -> Result<HashMap<&'a str, Vec<std::borrow::Cow<'a, Outline>>>> {
    let mut map = HashMap::new();
    for part in &job.parts {
        let outline = match curves.get(&part.id) {
            Some(o) => vec![std::borrow::Cow::Borrowed(o)],
            None => {
                ensure!(
                    part.geometry
                        .iter()
                        .all(|p| p.outer.len() >= 3 && p.holes.iter().all(|h| h.len() >= 3)),
                    "part {} has an invalid source ring",
                    part.id
                );
                part.geometry
                    .iter()
                    .map(|p| std::borrow::Cow::Owned(Outline::from_polygon(p)))
                    .collect()
            }
        };
        map.insert(part.id.as_str(), outline);
    }
    Ok(map)
}

/// Placed contours per placement, with the sheet's width and height in mm.
type Placed = (Vec<(String, Vec<Contour>)>, f64, f64);

/// A remnant's own edges in mm (Y up), holes included, so that no export shows
/// material that isn't there. Empty for a whole rectangular sheet.
fn remnant_edges(job: &Job, layout: &Layout, sheet_id: &str) -> Vec<Contour> {
    let sheet = layout.sheets.iter().find(|s| s.id == sheet_id);
    let scale = Affine::scale(job.units.to_mm());
    job.stocks
        .iter()
        .filter(|stock| sheet.is_some_and(|s| s.stock_id == stock.id))
        .flat_map(|stock| &stock.outline)
        .flat_map(|polygon| {
            let outline = Outline::from_polygon(polygon);
            std::iter::once(outline.outer).chain(outline.holes)
        })
        .map(|contour| contour.transformed(&scale))
        .collect()
}

/// The sheet's damaged areas in mm (Y up), as the request gives them.
fn defect_edges(job: &Job, layout: &Layout, sheet_id: &str) -> Vec<Contour> {
    let sheet = layout.sheets.iter().find(|s| s.id == sheet_id);
    let scale = Affine::scale(job.units.to_mm());
    (job.stocks.iter())
        .filter(|stock| sheet.is_some_and(|s| s.stock_id == stock.id))
        .flat_map(|stock| &stock.defects)
        .map(|defect| Outline::from_polygon(defect).outer.transformed(&scale))
        .collect()
}

/// Put parts that lie inside another part's hole before it, the innermost
/// first: cutting the hole lets its scrap drop, with anything still uncut in
/// it. Other parts keep their order.
fn inner_parts_first(parts: &mut [(String, Vec<Contour>)]) {
    // Lines and specks have no outline to flatten, and hold nothing.
    let rings: Vec<Vec<_>> = parts
        .iter()
        .map(|(_, contours)| {
            contours
                .iter()
                .filter_map(|c| c.flatten(0.1).ok())
                .map(|p| (crate::curves::bounds(&p), p))
                .collect()
        })
        .collect();
    // Placed parts never overlap, so one inside another's contour is in a hole of it.
    let within = |inner: usize, outer: usize| {
        let Some((a, points)) = rings[inner].first() else {
            return false;
        };
        inner != outer
            && rings[outer].iter().any(|(b, ring)| {
                (b[0] < a[0] && b[1] < a[1] && b[2] > a[2] && b[3] > a[3])
                    && crate::curves::contains(ring, points[0])
            })
    };
    let holders: Vec<_> = (0..parts.len()).filter(|&i| rings[i].len() > 1).collect();
    let depths: HashMap<_, _> = (0..parts.len())
        .map(|i| {
            let depth = holders.iter().filter(|&&host| within(i, host)).count();
            (parts[i].0.clone(), depth)
        })
        .collect();
    parts.sort_by_key(|(id, _)| std::cmp::Reverse(depths[id]));
}

/// Placed contours of one sheet in sheet coordinates (Y up), with the stock.
pub(crate) fn placed(
    job: &Job,
    layout: &Layout,
    sheet_id: &str,
    curves: &HashMap<String, Outline>,
) -> Result<Placed> {
    let sheet = layout
        .sheets
        .iter()
        .find(|s| s.id == sheet_id)
        .with_context(|| format!("unknown sheet {sheet_id}"))?;
    let stock = job
        .stocks
        .iter()
        .find(|s| s.id == sheet.stock_id)
        .with_context(|| format!("unknown stock {}", sheet.stock_id))?;
    let outlines = outlines(job, curves)?;
    let scale = job.units.to_mm();
    let mut out = vec![];
    for p in layout.placements.iter().filter(|p| p.sheet_id == sheet_id) {
        let outline = outlines
            .get(p.part_id.as_str())
            .with_context(|| format!("unknown part {}", p.part_id))?;
        let a = Affine::placement(&p.transform).then(Affine::scale(scale));
        let contours = outline
            .iter()
            .flat_map(|o| std::iter::once(&o.outer).chain(&o.holes))
            .map(|c| c.transformed(&a))
            .collect();
        out.push((format!("{}#{}", p.part_id, p.copy_index), contours));
    }
    Ok((out, stock.width * scale, stock.height * scale))
}

fn placed_with_review(
    job: &Job,
    layout: &Layout,
    sheet_id: &str,
    curves: &HashMap<String, Outline>,
    review: &ReviewPaths,
) -> Result<Placed> {
    let (mut parts, width, height) = placed(job, layout, sheet_id, curves)?;
    if !review.original_cuts.is_empty() {
        for (id, contours) in &mut parts {
            let paths = review
                .original_cuts
                .get(id)
                .context("missing cutting paths for placed copy")?;
            *contours = paths.iter().map(|p| p.curve.clone()).collect();
        }
    }
    apply_starts(&mut parts, review)?;
    Ok((parts, width, height))
}

pub(crate) fn num(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

/// Whether two points are the same once `num` writes them. An imported loop
/// that ends on an arc closes with a line across its rounding gap; that line
/// has no length in a DXF and must become neither a LINE nor a span.
fn same_as_written(a: [f64; 2], b: [f64; 2]) -> bool {
    num(a[0]) == num(b[0]) && num(a[1]) == num(b[1])
}

pub(crate) fn svg_path(contour: &Contour, d: &mut String, closed: bool) {
    let p = |q: [f64; 2]| format!("{} {}", num(q[0]), num(q[1]));
    write!(d, "M {} ", p(contour.start)).expect("string write");
    for s in &contour.segments {
        match s {
            Segment::Line { to } => write!(d, "L {} ", p(*to)),
            Segment::Quad { control, to } => write!(d, "Q {} {} ", p(*control), p(*to)),
            Segment::Cubic { controls, to } => {
                write!(d, "C {} {} {} ", p(controls[0]), p(controls[1]), p(*to))
            }
            Segment::Arc {
                center,
                radii,
                rotation,
                start,
                sweep,
            } => {
                // One SVG arc cannot close on itself: split near-full turns.
                let pieces = if sweep.abs() > PI * 1.5 { 2 } else { 1 };
                for i in 0..pieces {
                    let part = Segment::Arc {
                        center: *center,
                        radii: *radii,
                        rotation: *rotation,
                        start: start + sweep * i as f64 / pieces as f64,
                        sweep: sweep / pieces as f64,
                    };
                    let large = (sweep / pieces as f64).abs() > PI;
                    write!(
                        d,
                        "A {} {} {} {} {} {} ",
                        num(radii[0]),
                        num(radii[1]),
                        num(rotation.to_degrees()),
                        u8::from(large),
                        u8::from(*sweep > 0.0),
                        p(part.end())
                    )
                    .expect("string write");
                }
                Ok(())
            }
        }
        .expect("string write");
    }
    if closed {
        d.push_str("Z ");
    }
}

/// One sheet as SVG in millimetres; Y is flipped to SVG's downward axis.
pub fn svg(
    job: &Job,
    layout: &Layout,
    sheet_id: &str,
    curves: &HashMap<String, Outline>,
    options: Options,
) -> Result<String> {
    svg_with_review_paths(
        job,
        layout,
        sheet_id,
        curves,
        options,
        &ReviewPaths::default(),
    )
}

/// Export exact outlines and already-computed review toolpaths on separate colours.
pub fn svg_with_review_paths(
    job: &Job,
    layout: &Layout,
    sheet_id: &str,
    curves: &HashMap<String, Outline>,
    options: Options,
    review: &ReviewPaths,
) -> Result<String> {
    let (parts, width, height) = placed_with_review(job, layout, sheet_id, curves, review)?;
    let flip = Affine {
        m: [[1.0, 0.0], [0.0, -1.0]],
        t: [0.0, height],
    };
    let mut out = String::new();
    writeln!(
        out,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}">
<title>{name}: {sheet}</title>"#,
        w = num(width),
        h = num(height),
        name = xml_escape(&job.name),
        sheet = xml_escape(sheet_id)
    )?;
    if options.sheet_outline {
        let edges = remnant_edges(job, layout, sheet_id);
        let shape = if edges.is_empty() {
            format!(
                r#"<rect id="sheet" x="0" y="0" width="{}" height="{}"/>"#,
                num(width),
                num(height)
            )
        } else {
            let mut d = String::new();
            for edge in &edges {
                svg_path(&edge.transformed(&flip), &mut d, true);
            }
            format!(
                r#"<path id="sheet" fill-rule="evenodd" d="{}"/>"#,
                d.trim_end()
            )
        };
        writeln!(
            out,
            r##"<g id="SHEET" fill="none" stroke="#{:06x}" stroke-width="0.2">{shape}</g>"##,
            Layer::Sheet.rgb(),
        )?;
        let mut d = String::new();
        for edge in defect_edges(job, layout, sheet_id) {
            svg_path(&edge.transformed(&flip), &mut d, true);
        }
        if !d.is_empty() {
            writeln!(
                out,
                r##"<g id="{}" fill="none" stroke="#{:06x}" stroke-width="0.2"><path d="{}"/></g>"##,
                DEFECT.0,
                DEFECT.2,
                d.trim_end()
            )?;
        }
    }
    writeln!(
        out,
        r##"<g id="CUT" fill="none" stroke="#{:06x}" stroke-width="0.1">"##,
        Layer::Cut.rgb(),
    )?;
    // Placements whose part kept SVG artwork, in layout order. Artwork is
    // checked once per part and written from its checked form, whoever built
    // the outline.
    let mut groups = vec![];
    let mut checked: HashMap<&str, crate::import::PartArtwork> = HashMap::new();
    let placements = layout.placements.iter().filter(|p| p.sheet_id == sheet_id);
    for ((id, contours), placement) in parts.into_iter().zip(placements) {
        let artwork = curves
            .get(&placement.part_id)
            .and_then(|o| o.artwork.as_ref());
        if let Some(artwork) = artwork {
            if !checked.contains_key(placement.part_id.as_str()) {
                let artwork = artwork.checked().map_err(|why| {
                    anyhow::anyhow!(
                        "part {:?}: unsafe or invalid SVG artwork: {why}",
                        placement.part_id
                    )
                })?;
                checked.insert(&placement.part_id, artwork);
            }
            let a = Affine::placement(&placement.transform)
                .then(Affine::scale(job.units.to_mm()))
                .then(flip);
            let outline = &curves[&placement.part_id];
            // Chosen starts and reconstructed cuts exist only on CUT.
            let on_cut = review.outlines_on_cut
                || review.starts.contains_key(&id)
                || review.original_cuts.contains_key(&id);
            groups.push((id.clone(), a, outline, placement.part_id.as_str(), !on_cut));
            if !on_cut {
                continue;
            }
        }
        if contours.is_empty() {
            continue;
        }
        let mut d = String::new();
        for (index, c) in contours.iter().enumerate() {
            let closed = review
                .original_cuts
                .get(&id)
                .is_none_or(|paths| paths[index].closed);
            svg_path(&c.transformed(&flip), &mut d, closed);
        }
        writeln!(
            out,
            r#"<path id="{}" fill-rule="evenodd" d="{}"/>"#,
            xml_escape(&id),
            d.trim_end()
        )?;
    }
    out.push_str("</g>\n");
    for (id, a, outline, part_id, contours) in groups {
        write_part_group(&mut out, &id, &a, outline, &checked[part_id], contours)?;
    }
    let named = |layer: Layer| (layer.name(), layer.rgb());
    for ((name, rgb), paths) in [
        (named(Layer::Common), &review.common),
        (named(Layer::Leadin), &review.leadin),
        ((SKELETON.0, SKELETON.2), &review.skeleton),
        ((OFFCUT.0, OFFCUT.2), &review.offcut),
    ] {
        if paths.is_empty() {
            continue;
        }
        writeln!(
            out,
            r##"<g id="{name}" fill="none" stroke="#{rgb:06x}" stroke-width="0.1">"##,
        )?;
        for (i, path) in paths.iter().enumerate() {
            let mut d = String::new();
            svg_path(&path.transformed(&flip), &mut d, false);
            writeln!(out, r#"<path id="{name}-{}" d="{}"/>"#, i + 1, d.trim_end())?;
        }
        out.push_str("</g>\n");
    }
    out.push_str("</svg>\n");
    Ok(out)
}

/// SVG `matrix(...)` of an affine map, with enough digits for rotations.
fn matrix(a: &Affine) -> String {
    let c = |v: f64| {
        let s = format!("{v:.12}");
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" {
            "0".to_owned()
        } else {
            s.to_owned()
        }
    };
    format!(
        "matrix({} {} {} {} {} {})",
        c(a.m[0][0]),
        c(a.m[1][0]),
        c(a.m[0][1]),
        c(a.m[1][1]),
        c(a.t[0]),
        c(a.t[1])
    )
}

/// One placement of a part with SVG artwork: a group whose transform places
/// the part frame (mm, Y up) on the sheet, holding the artwork elements and,
/// unless they stay on CUT, the holes and then the outer contour in their
/// source colours.
fn write_part_group(
    out: &mut String,
    id: &str,
    placement: &Affine,
    outline: &Outline,
    artwork: &crate::import::PartArtwork,
    contours: bool,
) -> Result<()> {
    if !contours && artwork.elements.is_empty() {
        return Ok(());
    }
    // The CUT path already uses the placement's id.
    let id = if contours {
        id.to_owned()
    } else {
        format!("{id}-artwork")
    };
    writeln!(
        out,
        r#"<g id="{}" transform="{}">"#,
        xml_escape(&id),
        matrix(placement)
    )?;
    // Inkscape layer labels name what each inner group holds, so a default
    // re-import selects the contours as cut geometry, like those on CUT, and
    // keeps the elements as artwork, whatever the part's id says.
    const INKSCAPE: &str = r#"xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape""#;
    if !artwork.elements.is_empty() {
        writeln!(out, r#"<g {INKSCAPE} inkscape:label="ARTWORK">"#)?;
    }
    for element in &artwork.elements {
        let [a, b, c, d, e, f] = element.transform;
        let local = Affine {
            m: [[a, c], [b, d]],
            t: [e, f],
        };
        writeln!(
            out,
            r#"<g transform="{}">{}</g>"#,
            matrix(&local),
            element.svg
        )?;
    }
    if !artwork.elements.is_empty() {
        out.push_str("</g>\n");
    }
    if contours {
        writeln!(out, r#"<g {INKSCAPE} inkscape:label="CUT">"#)?;
        let color = |i: usize| {
            artwork
                .contour_colors
                .get(i)
                .map_or("#000000", String::as_str)
        };
        for (i, hole) in outline.holes.iter().enumerate() {
            let mut d = String::new();
            svg_path(hole, &mut d, true);
            writeln!(
                out,
                r#"<path data-contour="hole" fill="none" stroke="{}" stroke-width="0.1" d="{}"/>"#,
                xml_escape(color(i + 1)),
                d.trim_end()
            )?;
        }
        let mut d = String::new();
        svg_path(&outline.outer, &mut d, true);
        writeln!(
            out,
            r#"<path data-contour="outer" fill="none" stroke="{}" stroke-width="0.1" d="{}"/>"#,
            xml_escape(color(0)),
            d.trim_end()
        )?;
        out.push_str("</g>\n");
    }
    out.push_str("</g>\n");
    Ok(())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[derive(Default)]
struct Dxf {
    /// Only lines and circular arcs: see `Options::dxf_arcs`.
    arcs: bool,
    /// Lengths in inches: see `Options::dxf_inches`.
    inches: bool,
    text: String,
    handle: u32,
}

impl Dxf {
    fn layer(&mut self, name: &str, aci: u8, rgb: u32) {
        self.pair(0, "LAYER");
        self.handle += 1;
        self.pair(5, format!("{:X}", self.handle));
        self.pair(330, "100");
        self.pair(100, "AcDbSymbolTableRecord");
        self.pair(100, "AcDbLayerTableRecord");
        self.pair(2, name);
        self.pair(70, 0);
        self.pair(62, aci);
        self.pair(420, rgb);
        self.pair(6, "CONTINUOUS");
        // Default lineweight, and the template's Normal plot style and Global material.
        for (code, value) in [(370, "-3"), (390, "18"), (347, "20")] {
            self.pair(code, value);
        }
    }
    /// A mark of the part placed by `a`, on its engraving layer.
    fn engraving(&mut self, mark: &Mark, layer: &str, a: &Affine) -> Result<()> {
        match mark {
            Mark::Lines(paths) => {
                for path in paths {
                    let path = path.transformed(a);
                    let last = path.segments.last().map_or(path.start, Segment::end);
                    let closed = same_as_written(path.start, last);
                    self.path(layer, &path, closed)?;
                }
            }
            Mark::Text {
                line,
                at,
                height,
                across,
                axes,
            } => {
                let turn = |[x, y]: [f64; 2]| {
                    [a.m[0][0] * x + a.m[0][1] * y, a.m[1][0] * x + a.m[1][1] * y]
                };
                let (height, rotation, width, lean, backward) =
                    crate::import::engraving::text_shape(*height, axes.map(turn));
                let at = a.apply(*at);
                self.entity("TEXT", layer);
                self.pair(100, "AcDbText");
                self.point(10, at);
                self.pair(40, self.length(height));
                self.pair(1, crate::import::engraving::dxf_characters(line));
                self.pair(50, num(rotation));
                self.pair(41, num(width));
                self.pair(51, num(lean));
                self.pair(71, if backward { 2 } else { 0 });
                self.pair(72, across);
                if *across != 0 {
                    self.point(11, at);
                }
                self.pair(100, "AcDbText");
            }
        }
        Ok(())
    }
    /// A length given in mm, in the file's unit. Inches have three more digits,
    /// so that points apart in one unit are apart in the other.
    fn length(&self, mm: f64) -> String {
        if !self.inches {
            return num(mm);
        }
        let s = format!("{:.9}", mm / nestbolt_validator::Units::Inch.to_mm());
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" { "0".into() } else { s.into() }
    }
    /// The whole drawing: the template with this one's layers and entities.
    fn finish(self, layer_count: usize, layers: &str) -> String {
        const MM: &str = "$INSUNITS\n 70\n4\n";
        let unit = if self.inches {
            MM.replace("\n4\n", "\n1\n")
        } else {
            MM.into()
        };
        AC1021_TEMPLATE
            .replacen(MM, &unit, 1)
            .replacen("{handseed}", &format!("{:X}", self.handle + 1), 1)
            .replacen("{layer_count}", &layer_count.to_string(), 1)
            .replacen("{layers}\n", layers, 1)
            .replacen("{entities}\n", &self.text, 1)
    }
    fn pair(&mut self, code: i32, value: impl std::fmt::Display) {
        writeln!(self.text, "{code}\n{value}").expect("string write");
    }
    fn entity(&mut self, kind: &str, layer: &str) {
        self.pair(0, kind);
        self.handle += 1;
        let handle = format!("{:X}", self.handle);
        self.pair(5, handle);
        self.pair(100, "AcDbEntity");
        self.pair(8, layer);
        // Explicit BYLAYER is required for LightBurn's true-colour tool-layer
        // import; an explicit ACI 30 entity is instead mapped to cutting C05.
        self.pair(62, 256);
    }
    fn point(&mut self, code: i32, p: [f64; 2]) {
        self.pair(code, self.length(p[0]));
        self.pair(code + 10, self.length(p[1]));
        self.pair(code + 20, 0);
    }
    fn spline(&mut self, layer: &str, degree: usize, points: &[[f64; 2]]) {
        self.entity("SPLINE", layer);
        self.pair(100, "AcDbSpline");
        self.pair(70, 8);
        self.pair(71, degree);
        self.pair(72, 2 * (degree + 1));
        self.pair(73, points.len());
        for k in 0..2 * (degree + 1) {
            self.pair(40, if k <= degree { 0 } else { 1 });
        }
        for &p in points {
            self.point(10, p);
        }
    }
    fn segment(&mut self, layer: &str, from: [f64; 2], s: &Segment) {
        match s {
            Segment::Line { to } => {
                if same_as_written(from, *to) {
                    return;
                }
                self.entity("LINE", layer);
                self.pair(100, "AcDbLine");
                self.point(10, from);
                self.point(11, *to);
            }
            Segment::Quad { control, to } => self.spline(layer, 2, &[from, *control, *to]),
            Segment::Cubic { controls, to } => {
                self.spline(layer, 3, &[from, controls[0], controls[1], *to])
            }
            Segment::Arc {
                center,
                radii,
                rotation,
                start,
                sweep,
            } => {
                // DXF arcs run counter-clockwise: reverse clockwise sweeps.
                let (a0, a1) = if *sweep >= 0.0 {
                    (*start, start + sweep)
                } else {
                    (start + sweep, *start)
                };
                if (radii[0] - radii[1]).abs() <= 1e-9 * radii[0].max(radii[1]) {
                    let r = radii[0];
                    if sweep.abs() >= TAU - 1e-12 {
                        self.entity("CIRCLE", layer);
                        self.pair(100, "AcDbCircle");
                        self.point(10, *center);
                        self.pair(40, self.length(r));
                    } else {
                        self.entity("ARC", layer);
                        self.pair(100, "AcDbCircle");
                        self.point(10, *center);
                        self.pair(40, self.length(r));
                        self.pair(100, "AcDbArc");
                        self.pair(50, num((a0 + rotation).to_degrees().rem_euclid(360.0)));
                        self.pair(51, num((a1 + rotation).to_degrees().rem_euclid(360.0)));
                    }
                } else {
                    // DXF ellipses need the major axis; swap axes if needed.
                    let (major, ratio, rot, shift) = if radii[0] >= radii[1] {
                        (radii[0], radii[1] / radii[0], *rotation, 0.0)
                    } else {
                        (
                            radii[1],
                            radii[0] / radii[1],
                            rotation + PI / 2.0,
                            -PI / 2.0,
                        )
                    };
                    self.entity("ELLIPSE", layer);
                    self.pair(100, "AcDbEllipse");
                    self.point(10, *center);
                    self.point(11, [major * rot.cos(), major * rot.sin()]);
                    self.pair(40, num(ratio));
                    let (p0, p1) = if sweep.abs() >= TAU - 1e-12 {
                        (0.0, TAU)
                    } else {
                        (a0 + shift, a1 + shift)
                    };
                    self.pair(41, num(p0));
                    self.pair(42, num(p1));
                }
            }
        }
    }
}

/// The AC1021 drawing around Nestbolt's layers and entities: the HEADER,
/// CLASSES, TABLES, BLOCKS and OBJECTS that ezdxf 1.4.3 writes for a new R2007
/// document, without ezdxf's APPID and metadata dictionary. AutoCAD 2025 hangs
/// on the minimal R13+ structure but opens this one; its `AUDIT` also needs
/// layer 0 first and `$HANDSEED` above every handle. The template's handles
/// stay below its LAYER table's, 0x100, after which Nestbolt's follow.
/// `dxf_with_review_paths` fills in the `{handseed}`, `{layer_count}`,
/// `{layers}` and `{entities}` lines.
const AC1021_TEMPLATE: &str = include_str!("export/ac1021_template.dxf");
/// The template's own layers and `Layer::ALL`.
const LAYER_RECORDS: usize = 6;

/// One sheet as an AutoCAD 2007 (AC1021) DXF with true-colour layers, in
/// millimetres unless `Options::dxf_inches` is set.
pub fn dxf(
    job: &Job,
    layout: &Layout,
    sheet_id: &str,
    curves: &HashMap<String, Outline>,
    options: Options,
) -> Result<String> {
    dxf_with_review_paths(
        job,
        layout,
        sheet_id,
        curves,
        options,
        &ReviewPaths::default(),
    )
}

/// Export exact outlines and already-computed review toolpaths on separate colours.
pub fn dxf_with_review_paths(
    job: &Job,
    layout: &Layout,
    sheet_id: &str,
    curves: &HashMap<String, Outline>,
    options: Options,
    review: &ReviewPaths,
) -> Result<String> {
    let (mut parts, width, height) = placed_with_review(job, layout, sheet_id, curves, review)?;
    // What each part on this sheet has on engraving layers, and those layers by
    // their lowercase names: DXF ignores case.
    let mut engraved = HashMap::<&str, Vec<Engraved>>::new();
    let mut engraving_layers = std::collections::BTreeMap::<String, (String, (&str, u8))>::new();
    // From every part, so that a layer has one colour on all sheets.
    let colors = layer_colors(curves.values().filter_map(|o| o.artwork.as_ref()));
    let names = layer_names(curves.values().filter_map(|o| o.artwork.as_ref()));
    for p in layout.placements.iter().filter(|p| p.sheet_id == sheet_id) {
        if engraved.contains_key(p.part_id.as_str()) {
            continue;
        }
        let elements = curves
            .get(&p.part_id)
            .and_then(|o| o.artwork.as_ref())
            .map_or(&[][..], |a| &a.elements);
        let mut marks = vec![];
        for element in elements {
            let mark = mark(element)
                .map_err(|why| anyhow::anyhow!("part {:?}: invalid engraving: {why}", p.part_id))?;
            marks.extend(mark);
        }
        for m in &marks {
            let key = m.layer.to_lowercase();
            let named = (names[&key].clone(), colors[&key]);
            engraving_layers.entry(key).or_insert(named);
        }
        engraved.insert(&p.part_id, marks);
    }
    let defects = if options.sheet_outline {
        defect_edges(job, layout, sheet_id)
    } else {
        vec![]
    };
    // An engraving layer of that name has its own record.
    let defect_layer = !defects.is_empty() && !engraving_layers.contains_key("defect");
    ensure!(
        review.offcut.is_empty() || !engraving_layers.contains_key("offcut"),
        "exports write the offcut line on layer OFFCUT; rename the engraving layer of that name"
    );
    ensure!(
        review.skeleton.is_empty() || !engraving_layers.contains_key("skeleton"),
        "exports write skeleton cuts on layer SKELETON; rename the engraving layer of that name"
    );
    let layer_count = LAYER_RECORDS
        + engraving_layers.len()
        + usize::from(defect_layer)
        + usize::from(!review.skeleton.is_empty())
        + usize::from(!review.offcut.is_empty());
    let mut w = Dxf {
        arcs: options.dxf_arcs,
        inches: options.dxf_inches,
        handle: 0x100,
        ..Default::default()
    };
    for layer in Layer::ALL {
        w.layer(layer.name(), layer.aci(), layer.rgb());
    }
    for (name, engraved) in engraving_layers.values() {
        let rgb = u32::from_str_radix(&engraved.0[1..], 16).expect("palette colour");
        w.layer(name, engraved.1, rgb);
    }
    if defect_layer {
        w.layer(DEFECT.0, DEFECT.1, DEFECT.2);
    }
    if !review.skeleton.is_empty() {
        w.layer(SKELETON.0, SKELETON.1, SKELETON.2);
    }
    if !review.offcut.is_empty() {
        w.layer(OFFCUT.0, OFFCUT.1, OFFCUT.2);
    }
    let layers = std::mem::take(&mut w.text);
    for (code, value) in [(0, "SECTION"), (2, "ENTITIES")] {
        w.pair(code, value);
    }
    if options.sheet_outline {
        let mut edges = remnant_edges(job, layout, sheet_id);
        if edges.is_empty() {
            let whole = nestbolt_validator::job::rectangle(0.0, 0.0, width, height);
            edges.push(Outline::from_polygon(&whole).outer);
        }
        for edge in &edges {
            w.path("SHEET", edge, true)?;
        }
    }
    for edge in &defects {
        w.path(DEFECT.0, edge, true)?;
    }
    // Engraving comes first: a part can move once it is cut out.
    for p in layout.placements.iter().filter(|p| p.sheet_id == sheet_id) {
        let a = Affine::placement(&p.transform).then(Affine::scale(job.units.to_mm()));
        for m in &engraved[p.part_id.as_str()] {
            w.engraving(&m.mark, &engraving_layers[&m.layer.to_lowercase()].0, &a)?;
        }
    }
    inner_parts_first(&mut parts);
    for (id, contours) in parts {
        // Holes before the outer contour: a part can move once it is cut out.
        // Kept cutting paths have an order of their own.
        let last = usize::from(review.original_cuts.is_empty() && !contours.is_empty());
        let holes_first = contours.iter().enumerate();
        for (index, c) in holes_first.clone().skip(last).chain(holes_first.take(last)) {
            if review.starts.get(&id).is_some_and(|s| s[index].is_some()) {
                w.ordered_contour("CUT", c)?;
                continue;
            }
            // A kept cutting path can be open.
            let cuts = review.original_cuts.get(&id);
            w.path("CUT", c, cuts.is_none_or(|p| p[index].closed))?;
        }
    }
    for (layer, paths) in [
        (Layer::Common, &review.common),
        (Layer::Leadin, &review.leadin),
    ] {
        for path in paths {
            let mut from = path.start;
            for segment in &path.segments {
                w.segment(layer.name(), from, segment);
                from = segment.end();
            }
        }
    }
    // After the parts, which would move with the piece of skeleton round them.
    for path in &review.skeleton {
        w.path(SKELETON.0, path, false)?;
    }
    // Last, since it lets the sheet move, and in one piece, to be cut in one go.
    for path in &review.offcut {
        w.path(OFFCUT.0, path, false)?;
    }
    w.pair(0, "ENDSEC");
    Ok(w.finish(layer_count, &layers))
}

/// Export one or more closed remnant polygons (outer + holes, in mm, Y-up) on
/// the SHEET layer so Nestbolt's own remnant importer reads them back directly.
pub fn remnant_svg(
    name: &str,
    width_mm: f64,
    height_mm: f64,
    polygons: &[nestbolt_validator::Polygon],
) -> Result<String> {
    ensure!(
        width_mm.is_finite() && width_mm > 0.0 && height_mm.is_finite() && height_mm > 0.0,
        "remnant dimensions must be positive"
    );
    ensure!(!polygons.is_empty(), "remnant needs at least one polygon");
    let flip = Affine {
        m: [[1.0, 0.0], [0.0, -1.0]],
        t: [0.0, height_mm],
    };
    let mut out = String::new();
    writeln!(
        out,
        r##"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}">
<title>{name}</title>
<g id="SHEET" fill="none" stroke="#{rgb:06x}" stroke-width="0.2">"##,
        w = num(width_mm),
        h = num(height_mm),
        name = xml_escape(name),
        rgb = Layer::Sheet.rgb(),
    )?;
    for (idx, poly) in polygons.iter().enumerate() {
        let outline = Outline::from_polygon(poly);
        let mut d = String::new();
        for c in std::iter::once(&outline.outer).chain(&outline.holes) {
            svg_path(&c.transformed(&flip), &mut d, true);
        }
        writeln!(
            out,
            r#"<path id="remnant-{}" fill-rule="evenodd" d="{}"/>"#,
            idx + 1,
            d.trim_end()
        )?;
    }
    out.push_str("</g>\n</svg>\n");
    Ok(out)
}

/// Export one or more closed remnant polygons (in mm, Y-up) as an AC1021 DXF on
/// the SHEET layer (ACI 30 / LightBurn T1 true-colour `#f36926`). `inches` is
/// the file's unit: see `Options::dxf_inches`.
pub fn remnant_dxf(polygons: &[nestbolt_validator::Polygon], inches: bool) -> Result<String> {
    ensure!(!polygons.is_empty(), "remnant needs at least one polygon");
    let mut w = Dxf {
        inches,
        handle: 0x100,
        ..Default::default()
    };
    for layer in Layer::ALL {
        w.layer(layer.name(), layer.aci(), layer.rgb());
    }
    let layers = std::mem::take(&mut w.text);
    for (code, value) in [(0, "SECTION"), (2, "ENTITIES")] {
        w.pair(code, value);
    }
    for poly in polygons {
        let outline = Outline::from_polygon(poly);
        for contour in std::iter::once(&outline.outer).chain(&outline.holes) {
            w.path("SHEET", contour, true)?;
        }
    }
    w.pair(0, "ENDSEC");
    Ok(w.finish(LAYER_RECORDS, &layers))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves::hausdorff;
    use crate::import::{Options as ImportOptions, import_dxf, import_svg};
    use nestbolt_validator::{
        RigidTransform, Units,
        job::{Margins, Mode, Part, Placement, Rotations, Sheet, Stock},
    };

    const SOURCE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="120mm" height="80mm" viewBox="0 0 120 80">
        <path id="bracket" d="M 0 0 L 40 0 A 10 10 0 0 1 50 10 L 50 30 C 50 40 40 45 30 40 Q 10 35 0 30 Z M 15 10 A 5 3 20 1 0 25 12 A 5 3 20 1 0 15 10 Z"/>
        <circle id="washer" cx="80" cy="20" r="8"/>
    </svg>"#;

    #[test]
    fn exploded_dxf_retraces_keep_closed_curves_after_cleanup() {
        let imported = import_svg(
            include_str!("../tests/fixtures/closed-retrace.svg"),
            &ImportOptions::default(),
        )
        .unwrap();
        for (mirrored, rotation_radians) in [(false, 0.0), (true, 0.0), (false, 0.37), (true, 0.37)]
        {
            let transform = Affine::placement(&RigidTransform {
                translation: [120.0, 100.0],
                rotation_radians,
                mirrored,
            });
            let original = &imported.parts[0];
            let contours: Vec<_> = std::iter::once(&original.outer)
                .chain(&original.holes)
                .map(|c| c.transformed(&transform))
                .collect();
            let mut w = Dxf { text: "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n".into(), handle: 0x100, arcs: false, inches: false };
            for contour in &contours {
                let mut from = contour.start;
                for segment in &contour.segments {
                    w.segment("CUT", from, segment);
                    from = segment.end();
                }
            }
            w.text.push_str("0\nENDSEC\n0\nEOF\n");
            let got = import_dxf(&w.text, &ImportOptions::default()).unwrap();
            assert!(got.report.open_contours.is_empty());
            assert_eq!(got.parts.len(), 1);
            assert_eq!(got.parts[0].holes.len(), 1);
            assert_eq!(got.report.cleanup.overlapping_segments_merged, 0);
            if rotation_radians == 0.0 {
                assert_eq!(got.report.cleanup.closed_path_overlaps_preserved, 2);
            }
            for (expected, actual) in contours
                .iter()
                .zip(std::iter::once(&got.parts[0].outer).chain(&got.parts[0].holes))
            {
                assert!(
                    hausdorff(
                        &expected.flatten(0.0005).unwrap(),
                        &actual.flatten(0.0005).unwrap()
                    ) <= 0.001
                );
            }
        }
    }

    /// A loop closed by a line across its arc's rounding gap, as the importer
    /// builds them, gets no LINE, polyline span or spline span for that line;
    /// a line of one written unit still becomes a LINE.
    #[test]
    fn lines_shorter_than_the_written_precision_are_not_exported() {
        let closed = |radii: [f64; 2]| Contour {
            start: [12.5 + radii[0], 7.25],
            segments: vec![
                Segment::Arc {
                    center: [12.5, 7.25],
                    radii,
                    rotation: 0.0,
                    start: 0.0,
                    sweep: TAU,
                },
                Segment::Line {
                    to: [12.5 + radii[0], 7.25 + 1e-9],
                },
            ],
        };
        let mut w = Dxf {
            handle: 0x100,
            ..Default::default()
        };
        for contour in [closed([3.3, 3.3]), closed([3.3, 1.65])] {
            let mut from = contour.start;
            for segment in &contour.segments {
                w.segment("CUT", from, segment);
                from = segment.end();
            }
            w.ordered_contour("CUT", &contour).unwrap();
        }
        let mut entities: Vec<(&str, Vec<[&str; 2]>)> = vec![];
        for pair in w.text.lines().collect::<Vec<_>>().chunks(2) {
            match pair[0] {
                "0" => entities.push((pair[1], vec![])),
                "10" => entities.last_mut().unwrap().1.push([pair[1], ""]),
                "20" => entities.last_mut().unwrap().1.last_mut().unwrap()[1] = pair[1],
                _ => {}
            }
        }
        let kinds: Vec<_> = entities.iter().map(|e| e.0).collect();
        assert_eq!(kinds, ["CIRCLE", "LWPOLYLINE", "ELLIPSE", "SPLINE"]);
        let polyline = &entities[1].1;
        let mut ring = polyline.iter().zip(polyline.iter().cycle().skip(1));
        assert!(ring.all(|(a, b)| a != b), "{}", w.text);
        assert!(entities[3].1.windows(2).all(|p| p[0] != p[1]), "{}", w.text);

        let mut w = Dxf {
            handle: 0x100,
            ..Default::default()
        };
        w.segment("CUT", [0.0, 0.0], &Segment::Line { to: [1e-6, 0.0] });
        assert!(w.text.starts_with("0\nLINE\n"), "{}", w.text);
    }

    #[test]
    fn palette_separates_review_paths_and_keeps_them_open() {
        let (job, layout, curves) = placed_job();
        let review = ReviewPaths {
            common: vec![Contour {
                start: [10.0, 10.0],
                segments: vec![Segment::Line { to: [30.0, 10.0] }],
            }],
            leadin: vec![Contour {
                start: [50.0, 10.0],
                segments: vec![Segment::Line { to: [50.0, 20.0] }],
            }],
            ..Default::default()
        };
        let opts = Options {
            sheet_outline: true,
            ..Default::default()
        };
        let svg = svg_with_review_paths(&job, &layout, "sheet-0", &curves, opts, &review).unwrap();
        let dxf = dxf_with_review_paths(&job, &layout, "sheet-0", &curves, opts, &review).unwrap();
        let doc = roxmltree::Document::parse(&svg).unwrap();
        for (name, rgb, aci) in [
            ("CUT", "#000000", 7),
            ("COMMON", "#0000ff", 5),
            ("LEADIN", "#ff0000", 1),
            ("SHEET", "#f36926", 30),
        ] {
            let g = doc
                .descendants()
                .find(|n| n.attribute("id") == Some(name))
                .unwrap();
            assert_eq!(g.attribute("stroke"), Some(rgb));
            let packed = u32::from_str_radix(&rgb[1..], 16).unwrap();
            assert!(dxf.contains(&format!(
                "2\n{name}\n70\n0\n62\n{aci}\n420\n{packed}\n6\nCONTINUOUS\n"
            )));
        }
        for name in ["COMMON", "LEADIN"] {
            let path = doc
                .descendants()
                .find(|n| n.attribute("id") == Some(&format!("{name}-1")))
                .unwrap();
            assert!(!path.attribute("d").unwrap().contains('Z'));
            let selected = ImportOptions {
                layers: Some(vec![name.into()]),
                ..ImportOptions::default()
            };
            for error in [
                import_svg(&svg, &selected).unwrap_err(),
                import_dxf(&dxf, &selected).unwrap_err(),
            ] {
                assert!(error.to_string().contains("open path"));
            }
        }
        let entities = dxf.split("2\nENTITIES\n").nth(1).unwrap();
        assert!(!entities.contains("\n420\n"));
        assert!(entities.contains("\n8\nSHEET\n62\n256\n"));
        for imported in [
            import_svg(&svg, &ImportOptions::default()),
            import_dxf(&dxf, &ImportOptions::default()),
        ] {
            let imported = imported.unwrap();
            assert_eq!(imported.parts.len(), 2);
            assert!(imported.report.open_contours.is_empty());
            assert_eq!(imported.report.selection_mode, "named_cut_layers");
        }
    }

    #[test]
    fn dxf_is_a_complete_ac1021_drawing() {
        let (job, layout, curves) = placed_job();
        let options = Options {
            sheet_outline: true,
            ..Default::default()
        };
        let dxf = dxf(&job, &layout, "sheet-0", &curves, options).unwrap();
        let lines: Vec<_> = dxf.lines().collect();
        let pairs: Vec<(u32, &str)> = lines
            .chunks(2)
            .map(|p| (p[0].trim().parse().unwrap(), p[1]))
            .collect();
        let after = |pair| pairs.iter().position(|&p| p == pair).map(|i| pairs[i + 1]);
        let sections: Vec<_> = pairs
            .windows(2)
            .filter(|w| w[0] == (0, "SECTION"))
            .map(|w| w[1].1)
            .collect();
        assert_eq!(
            sections,
            [
                "HEADER", "CLASSES", "TABLES", "BLOCKS", "ENTITIES", "OBJECTS"
            ]
        );
        assert_eq!(pairs.last(), Some(&(0, "EOF")));
        assert_eq!(after((9, "$ACADVER")), Some((1, "AC1021")));
        assert_eq!(after((9, "$INSUNITS")), Some((70, "4")));

        // Unique handles below $HANDSEED, and no pointer to a missing object.
        let hex = |v: &str| u32::from_str_radix(v, 16).unwrap();
        let header_end = pairs.iter().position(|&p| p == (0, "ENDSEC")).unwrap();
        let handles: Vec<_> = pairs[header_end..]
            .iter()
            .filter(|(code, _)| matches!(code, 5 | 105))
            .map(|&(_, v)| hex(v))
            .collect();
        let unique: std::collections::HashSet<_> = handles.iter().copied().collect();
        assert_eq!(unique.len(), handles.len());
        let seed = hex(after((9, "$HANDSEED")).unwrap().1);
        assert!(handles.iter().all(|&h| h < seed));
        for &(code, value) in &pairs {
            if matches!(code, 330 | 340 | 347 | 348 | 350 | 360 | 390) && value != "0" {
                assert!(unique.contains(&hex(value)), "{code} {value}");
            }
        }

        // Each table counts its records, and layer 0 comes first.
        for i in (0..pairs.len()).filter(|&i| pairs[i] == (0, "TABLE")) {
            let name = pairs[i + 1].1;
            let end = i + pairs[i..].iter().position(|&p| p == (0, "ENDTAB")).unwrap();
            let records = pairs[i..end].iter().filter(|&&p| p == (0, name)).count();
            let count = pairs[i..end].iter().find(|(code, _)| *code == 70).unwrap();
            assert_eq!(count.1.parse::<usize>().unwrap(), records, "{name}");
        }
        let first_layer = pairs.iter().position(|&p| p == (0, "LAYER")).unwrap();
        let name = pairs[first_layer..].iter().find(|(code, _)| *code == 2);
        assert_eq!(name, Some(&(2, "0")));
        assert!(!dxf.to_ascii_uppercase().contains("EZDXF"));
    }

    fn placed_job() -> (Job, Layout, HashMap<String, Outline>) {
        let import = import_svg(SOURCE, &ImportOptions::default()).unwrap();
        let mut curves = HashMap::new();
        let parts = import
            .parts
            .iter()
            .map(|p| {
                curves.insert(
                    p.source.clone(),
                    Outline {
                        outer: p.outer.clone(),
                        holes: p.holes.clone(),
                        artwork: None,
                    },
                );
                Part {
                    id: p.source.clone(),
                    quantity: 1,
                    geometry: vec![p.polygon.clone()],
                    rotations: Rotations::Free,
                    allow_mirror: true,
                    priority: 1.0,
                }
            })
            .collect();
        let job = Job {
            version: 1,
            name: "export".into(),
            units: Units::Mm,
            parts,
            stocks: vec![Stock {
                id: "s".into(),
                width: 300.0,
                height: 200.0,
                count: None,
                margins: Margins::default(),
                outline: vec![],
                defects: vec![],
            }],
            clearance: 0.0,
            edge_clearance: 0.0,
            mode: Mode::All,
        };
        let layout = Layout {
            version: 1,
            units: Units::Mm,
            sheets: vec![Sheet {
                id: "sheet-0".into(),
                stock_id: "s".into(),
            }],
            placements: vec![
                Placement {
                    part_id: "bracket".into(),
                    copy_index: 0,
                    sheet_id: "sheet-0".into(),
                    transform: RigidTransform {
                        translation: [120.0, 150.0],
                        rotation_radians: 2.3,
                        mirrored: true,
                    },
                },
                Placement {
                    part_id: "washer".into(),
                    copy_index: 0,
                    sheet_id: "sheet-0".into(),
                    transform: RigidTransform {
                        translation: [150.0, 80.0],
                        rotation_radians: 0.4,
                        mirrored: false,
                    },
                },
            ],
        };
        (job, layout, curves)
    }

    /// Re-imported exports must match the transformed source within 0.01 mm.
    #[test]
    fn exported_sheets_round_trip_within_hundredth_of_a_millimetre() {
        let (job, layout, curves) = placed_job();
        let options = ImportOptions {
            tolerance: 0.0005,
            ..ImportOptions::default()
        };
        let mut expected: Vec<Vec<[f64; 2]>> = vec![];
        for p in &layout.placements {
            let o = &curves[&p.part_id];
            let a = Affine::placement(&p.transform);
            for c in std::iter::once(&o.outer).chain(&o.holes) {
                expected.push(c.transformed(&a).flatten(0.0005).unwrap());
            }
        }
        let svg = svg(
            &job,
            &layout,
            "sheet-0",
            &curves,
            Options {
                sheet_outline: false,
                ..Default::default()
            },
        )
        .unwrap();
        let dxf = dxf(
            &job,
            &layout,
            "sheet-0",
            &curves,
            Options {
                sheet_outline: false,
                ..Default::default()
            },
        )
        .unwrap();
        for (format, import) in [
            ("svg", import_svg(&svg, &options)),
            ("dxf", import_dxf(&dxf, &options)),
        ] {
            let import = import.unwrap();
            let mut got: Vec<Vec<[f64; 2]>> = vec![];
            for p in &import.parts {
                got.push(p.polygon.outer.clone());
                got.extend(p.polygon.holes.iter().cloned());
            }
            // SVG export flips Y; map the re-import back into the sheet frame.
            if format == "svg" {
                for ring in &mut got {
                    for q in ring.iter_mut() {
                        q[1] += 200.0;
                    }
                }
            }
            assert_eq!(got.len(), expected.len(), "{format}");
            for e in &expected {
                let best = got
                    .iter()
                    .map(|g| hausdorff(e, g))
                    .fold(f64::INFINITY, f64::min);
                assert!(best < 0.01, "{format}: Hausdorff {best}");
            }
        }
        assert!(svg.contains(" A ") && svg.contains(" C ") && svg.contains(" Q "));
        assert!(
            dxf.contains("ARC")
                && dxf.contains("ELLIPSE")
                && dxf.contains("SPLINE")
                && dxf.contains("CIRCLE")
        );
    }

    #[test]
    fn chosen_starts_preserve_holes_and_mirrored_curves_in_both_formats() {
        let (job, layout, curves) = placed_job();
        let (placed, _, height) = placed(&job, &layout, "sheet-0", &curves).unwrap();
        let mut review = ReviewPaths::default();
        for (id, contours) in &placed {
            review.starts.insert(
                id.clone(),
                vec![
                    Some(ContourStart {
                        segment: 0,
                        parameter: 0.37,
                    });
                    contours.len()
                ],
            );
        }
        let options = Options {
            sheet_outline: false,
            ..Default::default()
        };
        let svg =
            svg_with_review_paths(&job, &layout, "sheet-0", &curves, options, &review).unwrap();
        let dxf =
            dxf_with_review_paths(&job, &layout, "sheet-0", &curves, options, &review).unwrap();
        let import_options = ImportOptions {
            tolerance: 0.0001,
            ..Default::default()
        };
        for (format, imported) in [
            ("svg", import_svg(&svg, &import_options)),
            ("dxf", import_dxf(&dxf, &import_options)),
        ] {
            let imported = imported.unwrap();
            assert_eq!(imported.parts.len(), job.parts.len());
            let mut rings: Vec<_> = imported
                .parts
                .iter()
                .flat_map(|p| {
                    std::iter::once(p.polygon.outer.clone()).chain(p.polygon.holes.iter().cloned())
                })
                .collect();
            if format == "svg" {
                for ring in &mut rings {
                    for p in ring {
                        p[1] += height;
                    }
                }
            }
            assert_eq!(
                rings.len(),
                placed.iter().map(|(_, c)| c.len()).sum::<usize>()
            );
            for (_, contours) in &placed {
                for contour in contours {
                    let source = contour.flatten(0.0001).unwrap();
                    let best = rings
                        .iter()
                        .map(|r| hausdorff(&source, r))
                        .fold(f64::INFINITY, f64::min);
                    assert!(
                        best < 0.01,
                        "{format} changed contour geometry by {best} mm"
                    );
                }
            }
        }
        let first = placed[0].0.clone();
        review.starts.insert(first, vec![]);
        assert!(
            svg_with_review_paths(&job, &layout, "sheet-0", &curves, options, &review).is_err()
        );
        assert!(
            dxf_with_review_paths(&job, &layout, "sheet-0", &curves, options, &review).is_err()
        );
    }
}
