//! Artwork that moves with SVG parts. Closed contours of the selected colours
//! set each part's collision outline and holes; the reader remembers the colour
//! of the elements that drew them. Other visible elements lying on a part
//! (score lines, engraved fills, text and embedded images) are kept, sanitised,
//! in the part's frame, so an SVG export can move them with the part. This
//! follows the LightBurn reader, which moves artwork inside a cutting outline
//! with that outline.
use clipper2_rust::{ClipType, Clipper64, ClipperOffset, EndType, FillRule, JoinType, Paths64};
use roxmltree::Node;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::svg_style::{Rule, Style, safe_value};
use super::svg_viewport::Page;
use super::{
    Affine, Diagnostics, ImportEntry, ImportedPart, NM, Piece, Point, Segment, from_path,
    map_segments, signed_area, to_path,
};
use crate::curves::{Contour, bounds, contains};

/// SVG artwork kept with one imported part, in the part's frame (mm, Y up).
///
/// A library can be edited by hand or come from someone else, so loading one
/// checks its artwork again: each element must be one `path`, `text` (with
/// `tspan` children) or embedded raster `image` carrying only the attributes
/// and values the SVG reader writes. Anything else refuses the library.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PartArtwork {
    /// Colour of the outer contour, then of each hole in order, taken from the
    /// SVG element that drew it (its stroke, or the fill of a fill-only shape),
    /// as lowercase `#rrggbb`.
    pub contour_colors: Vec<String>,
    /// Other source elements on the part, in document order: score lines and
    /// other open paths, engraved fills, text and embedded images.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub elements: Vec<ArtworkElement>,
}

/// One sanitised source element. Geometry is written as a `<path>` in the
/// element's own user units; text keeps its characters and `<tspan>` layout;
/// images keep only embedded `data:image/...` content. Every presentation
/// property the element inherited is resolved onto it. Scripts, event
/// handlers, links, external references, `foreignObject` and `url(...)`
/// paint are never kept.
#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ArtworkElement {
    pub svg: String,
    /// SVG `matrix(a b c d e f)` from the element's user units to the part
    /// frame in mm, Y up.
    pub transform: [f64; 6],
}

impl PartArtwork {
    /// Whether the export needs anything beyond black cut outlines.
    pub fn is_plain(&self) -> bool {
        self.elements.is_empty() && self.contour_colors.iter().all(|c| c == "#000000")
    }

    /// The artwork checked as a loaded library's is, with each element
    /// written again from its parsed tree.
    pub fn checked(&self) -> Result<Self, String> {
        StoredArtwork {
            contour_colors: self.contour_colors.clone(),
            elements: self
                .elements
                .iter()
                .map(|e| StoredElement {
                    svg: e.svg.clone(),
                    transform: e.transform,
                })
                .collect(),
        }
        .check()
    }
}

/// Artwork as stored in a library, before it is checked.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredArtwork {
    contour_colors: Vec<String>,
    #[serde(default)]
    elements: Vec<StoredElement>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredElement {
    svg: String,
    transform: [f64; 6],
}

impl StoredArtwork {
    pub(crate) fn check(self) -> Result<PartArtwork, String> {
        let contour_colors = self
            .contour_colors
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let lower = c.to_ascii_lowercase();
                if is_hex(&lower) {
                    Ok(lower)
                } else {
                    Err(format!(
                        "contour colour {} is {}, not #rrggbb",
                        i + 1,
                        quoted(&c)
                    ))
                }
            })
            .collect::<Result<_, _>>()?;
        let elements = self
            .elements
            .into_iter()
            .enumerate()
            .map(|(i, e)| {
                if !e.transform.iter().all(|v| v.is_finite()) {
                    return Err(format!(
                        "artwork element {}: its transform is not finite",
                        i + 1
                    ));
                }
                let svg =
                    clean(&e.svg).map_err(|why| format!("artwork element {}: {why}", i + 1))?;
                Ok(ArtworkElement {
                    svg,
                    transform: e.transform,
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(PartArtwork {
            contour_colors,
            elements,
        })
    }
}

impl<'de> Deserialize<'de> for PartArtwork {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        StoredArtwork::deserialize(deserializer)?
            .check()
            .map_err(serde::de::Error::custom)
    }
}

/// A short, quoted copy of untrusted text for an error message.
fn quoted(s: &str) -> String {
    let short: String = s.chars().take(40).collect();
    let more = if short.len() < s.len() { "..." } else { "" };
    format!("{:?}{more}", short)
}

const PAINT: [&str; 4] = ["fill", "stroke", "color", "opacity"];
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// One stored artwork element, accepted only if it is a single `path`, `text`
/// or `image` element with the attributes and values the SVG reader writes,
/// and written again from its parsed tree. A stored string can never carry
/// scripts, event handlers, links to other resources, other elements, or
/// markup that closes the export's group.
pub(crate) fn clean(svg: &str) -> Result<String, String> {
    let wrapped = format!("<svg xmlns=\"{SVG_NS}\" xmlns:xlink=\"{XLINK_NS}\">{svg}</svg>");
    let doc = roxmltree::Document::parse(&wrapped)
        .map_err(|e| format!("not one well-formed SVG element ({e})"))?;
    let mut children = doc.root_element().children();
    let (Some(node), None) = (children.next(), children.next()) else {
        return Err("must hold exactly one SVG element".into());
    };
    if !node.is_element()
        || node.tag_name().namespace() != Some(SVG_NS)
        || !["path", "text", "image"].contains(&node.tag_name().name())
    {
        return Err(format!(
            "{} is not artwork the SVG reader keeps (path, text or image)",
            describe(node)
        ));
    }
    let mut out = String::new();
    write_clean(node, &mut out)?;
    Ok(out)
}

fn describe(node: Node) -> String {
    if node.is_element() {
        format!("<{}>", node.tag_name().name())
    } else if node.is_text() {
        "text outside an element".into()
    } else {
        "a comment or processing instruction".into()
    }
}

fn write_clean(node: Node, out: &mut String) -> Result<(), String> {
    let name = node.tag_name().name();
    out.push('<');
    out.push_str(name);
    if name == "image" {
        out.push_str(&format!(" xmlns:xlink=\"{XLINK_NS}\""));
    }
    for attr in node.attributes() {
        let (key, value) = (attr.name(), attr.value());
        let number = |positive: bool| {
            value
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && (!positive || *v > 0.0))
                .map(|_| value.trim())
        };
        let written = match (attr.namespace(), name, key) {
            (None, _, k) if PAINT.contains(&k) || super::svg_style::CARRIED.contains(&k) => {
                safe_value(value).map(|v| (k, v))
            }
            (None, "path", "d") => {
                let mut segments = svgtypes::PathParser::from(value).peekable();
                (segments.peek().is_some() && segments.all(|s| s.is_ok())).then_some(("d", value))
            }
            // Stored positions are resolved against the source page, so a
            // percentage would resolve against the destination sheet.
            (None, "text" | "tspan", k) if TEXT_POSITION.contains(&k) => safe_value(value)
                .filter(|v| !(TEXT_LENGTHS.contains(&k) && v.contains('%')))
                .map(|v| (k, v)),
            (Some(XML_NS), "text" | "tspan", "space") => {
                (value == "preserve").then_some(("xml:space", value))
            }
            (None, "image", "x" | "y") => number(false).map(|v| (key, v)),
            (None, "image", "width" | "height") => number(true).map(|v| (key, v)),
            (None, "image", "preserveAspectRatio") => value
                .parse::<svgtypes::AspectRatio>()
                .is_ok()
                .then_some((key, value.trim())),
            (Some(XLINK_NS), "image", "href") => {
                raster_href(value).then(|| ("xlink:href", value.trim()))
            }
            _ => {
                return Err(format!(
                    "attribute {} is not allowed on <{name}>",
                    quoted(key)
                ));
            }
        };
        let Some((key, value)) = written else {
            return Err(format!(
                "attribute {key} on <{name}> has a value the SVG reader would not write: {}",
                quoted(value)
            ));
        };
        out.push_str(&format!(" {key}=\"{}\"", escape(value)));
    }
    let mut children = node.children().peekable();
    if children.peek().is_none() {
        out.push_str("/>");
        return Ok(());
    }
    out.push('>');
    for child in children {
        if child.is_text() && name != "path" && name != "image" {
            out.push_str(&escape(child.text().unwrap_or("")));
        } else if child.is_element()
            && child.tag_name().namespace() == Some(SVG_NS)
            && child.tag_name().name() == "tspan"
            && name != "path"
            && name != "image"
        {
            write_clean(child, out)?;
        } else {
            return Err(format!("<{name}> cannot hold {}", describe(child)));
        }
    }
    out.push_str(&format!("</{name}>"));
    Ok(())
}

/// An embedded raster image: `data:image/...` of a common raster type, with
/// only the characters of base64 or percent-encoded data.
fn raster_href(href: &str) -> bool {
    let href = href.trim();
    let lower = href.to_ascii_lowercase();
    let raster = ["png", "jpeg", "jpg", "gif", "webp", "bmp"]
        .iter()
        .any(|kind| lower.starts_with(&format!("data:image/{kind}")));
    raster
        && href.chars().all(|c| {
            c.is_ascii_alphanumeric() || "+/=;,:-._%".contains(c) || c.is_ascii_whitespace()
        })
}

pub(crate) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

const SVG_NS: &str = "http://www.w3.org/2000/svg";
const XLINK_NS: &str = "http://www.w3.org/1999/xlink";

fn svg_element(node: Node) -> bool {
    node.is_element() && node.tag_name().namespace().is_none_or(|ns| ns == SVG_NS)
}

enum Probe {
    /// The element's own geometry.
    Pieces,
    /// The start of the text baseline.
    Point(Point),
    /// An image's placed rectangle.
    Ring(Vec<Point>),
}

/// What the SVG reader keeps of one drawing entity, parallel to
/// `Drawing::entities`.
pub(super) struct Item {
    /// The element's user units to mm, Y up. None when it cannot be resolved.
    transform: Option<Affine>,
    attributes: String,
    /// Geometry in the element's user units.
    pieces: Vec<(Point, Vec<Segment>)>,
    /// Sanitised text or image markup.
    markup: Option<String>,
    probe: Probe,
    pub fill_only: bool,
}

/// How the cut selection treated an entity.
pub(super) struct Role {
    pub selected: bool,
    /// Visible artwork that may follow a part.
    pub eligible: bool,
    pub color: String,
}

impl Item {
    pub fn new(
        node: Node,
        style: &Style,
        rules: &[Rule],
        page: &Page,
        transform: Option<Affine>,
        pieces: Vec<(Point, Vec<Segment>)>,
    ) -> Self {
        let transform = transform.filter(|a| {
            a.m.iter().flatten().chain(&a.t).all(|v| v.is_finite()) && a.determinant() != 0.0
        });
        let mut item = Self {
            transform,
            attributes: style.attributes(),
            pieces,
            markup: None,
            probe: Probe::Pieces,
            fill_only: style.fill_only(),
        };
        let Some(transform) = transform else {
            return item;
        };
        match node.tag_name().name() {
            "text" if svg_element(node) => {
                item.markup = text(node, style, rules, page);
                item.probe = Probe::Point(transform.apply(anchor(node, page)));
            }
            "image" if svg_element(node) => {
                if let Some((markup, [x, y, w, h])) = image(node, style, page) {
                    item.markup = Some(markup);
                    item.probe = Probe::Ring(
                        [[x, y], [x + w, y], [x + w, y + h], [x, y + h], [x, y]]
                            .map(|p| transform.apply(p))
                            .to_vec(),
                    );
                }
            }
            _ => {}
        }
        item
    }

    /// The element as a library stores it: written again by `clean`, so a
    /// saved library loads back unchanged.
    fn element(&self, svg: String) -> Option<ArtworkElement> {
        let a = self.transform?;
        Some(ArtworkElement {
            svg: clean(&svg).ok()?,
            transform: [a.m[0][0], a.m[1][0], a.m[0][1], a.m[1][1], a.t[0], a.t[1]],
        })
    }

    fn path(&self, pieces: &[usize]) -> Option<ArtworkElement> {
        let mut d = String::new();
        for &i in pieces {
            let (start, segments) = &self.pieces[i];
            let contour = Contour {
                start: *start,
                segments: segments.clone(),
            };
            let end = contour.end();
            let closed = (end[0] - start[0]).hypot(end[1] - start[1])
                <= 1e-9 * start[0].abs().max(start[1].abs()).max(1.0);
            crate::export::svg_path(&contour, &mut d, closed);
        }
        self.element(format!("<path d=\"{}\"{}/>", d.trim_end(), self.attributes))
    }

    /// Each piece in mm as a polyline.
    fn polylines(&self, tolerance: f64) -> Option<Vec<Vec<Point>>> {
        let a = self.transform?;
        self.pieces
            .iter()
            .map(|(start, segments)| {
                let (start, segments) = map_segments(*start, segments, &a);
                polyline(start, &segments, tolerance)
            })
            .collect()
    }
}

/// An open or closed run as a polyline within `tolerance`.
pub(super) fn polyline(start: Point, segments: &[Segment], tolerance: f64) -> Option<Vec<Point>> {
    let mut points = vec![start];
    let mut from = start;
    for s in segments {
        s.flatten(from, tolerance, &mut points).ok()?;
        from = s.end();
    }
    points.dedup();
    (points.len() >= 2 && points.iter().flatten().all(|v| v.is_finite())).then_some(points)
}

/// The first `x`/`y` of a text element or its first positioned descendant, in
/// user units, as the kept markup writes it. The glyphs' extent is unknown
/// without the font, so the start of the baseline decides which part the text
/// belongs to.
fn anchor(node: Node, page: &Page) -> Point {
    let first = |name: &str| {
        node.descendants()
            .filter(|n| svg_element(*n))
            .find_map(|n| position(n, name, page))
            .and_then(|v| v.split(' ').next().map(str::to_owned))
            .and_then(|t| t.parse::<svgtypes::Length>().ok())
            .map_or(0.0, |l| l.number)
    };
    [first("x"), first("y")]
}

const TEXT_POSITION: [&str; 7] = ["x", "y", "dx", "dy", "rotate", "textLength", "lengthAdjust"];
/// Text position attributes holding lengths, one or a list.
const TEXT_LENGTHS: [&str; 5] = ["x", "y", "dx", "dy", "textLength"];

/// A text position attribute as kept. Each length in a list is resolved
/// against the source page into user units: percentages would otherwise
/// resolve against the sheet the part is exported onto. Font-relative lengths
/// stay as written, since the font size moves with the element. None leaves
/// the attribute out: unreadable, or a percentage without a page size.
fn position(node: Node, key: &str, page: &Page) -> Option<String> {
    let value = node.attribute(key)?;
    if !TEXT_LENGTHS.contains(&key) {
        return safe_value(value).map(str::to_owned);
    }
    use crate::export::num;
    use svgtypes::LengthUnit as U;
    let mut out = vec![];
    for token in value
        .split([' ', ',', '\t', '\n', '\r'])
        .filter(|t| !t.is_empty())
    {
        let len = token.parse::<svgtypes::Length>().ok()?;
        out.push(match len.unit {
            U::Em if len.number != 0.0 => format!("{}em", num(len.number)),
            U::Ex if len.number != 0.0 => format!("{}ex", num(len.number)),
            _ => num(page.user_units(len, key)?),
        });
    }
    (!out.is_empty()).then(|| out.join(" "))
}

fn text_attributes(node: Node, page: &Page, out: &mut String) {
    for key in TEXT_POSITION {
        if let Some(value) = position(node, key, page) {
            out.push_str(&format!(" {key}=\"{}\"", escape(&value)));
        }
    }
    if node.attribute(("http://www.w3.org/XML/1998/namespace", "space")) == Some("preserve") {
        out.push_str(" xml:space=\"preserve\"");
    }
}

fn text(node: Node, style: &Style, rules: &[Rule], page: &Page) -> Option<String> {
    fn children(
        node: Node,
        style: &Style,
        rules: &[Rule],
        page: &Page,
        out: &mut String,
        chars: &mut usize,
    ) {
        for child in node.children() {
            if child.is_text() {
                let text = child.text().unwrap_or("");
                *chars += text.trim().len();
                out.push_str(&escape(text));
            } else if svg_element(child) {
                let inner = style.at(child, rules);
                if inner.hidden {
                    continue;
                }
                match child.tag_name().name() {
                    "tspan" => {
                        out.push_str("<tspan");
                        text_attributes(child, page, out);
                        out.push_str(&inner.attributes_except(Some(style)));
                        out.push('>');
                        children(child, &inner, rules, page, out, chars);
                        out.push_str("</tspan>");
                    }
                    // Links and text on a path keep only their characters.
                    "a" | "textPath" => children(child, &inner, rules, page, out, chars),
                    _ => {}
                }
            }
        }
    }
    let mut out = String::from("<text");
    text_attributes(node, page, &mut out);
    out.push_str(&style.attributes());
    out.push('>');
    let mut chars = 0;
    children(node, style, rules, page, &mut out, &mut chars);
    out.push_str("</text>");
    (chars > 0).then_some(out)
}

/// An embedded raster image and its rectangle in user units. Linked files and
/// SVG data are left out.
fn image(node: Node, style: &Style, page: &Page) -> Option<(String, [f64; 4])> {
    let href = node
        .attribute((XLINK_NS, "href"))
        .or(node.attribute("href"))?
        .trim();
    if !raster_href(href) {
        return None;
    }
    let length = |name| page.length(node, name).ok().flatten();
    let (x, y) = (length("x").unwrap_or(0.0), length("y").unwrap_or(0.0));
    let (w, h) = (length("width")?, length("height")?);
    if !(w > 0.0 && h > 0.0 && x.is_finite() && y.is_finite()) {
        return None;
    }
    let aspect = node
        .attribute("preserveAspectRatio")
        .filter(|v| v.parse::<svgtypes::AspectRatio>().is_ok())
        .map_or_else(String::new, |v| {
            format!(" preserveAspectRatio=\"{}\"", escape(v.trim()))
        });
    use crate::export::num;
    Some((
        format!(
            "<image xmlns:xlink=\"{XLINK_NS}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"{aspect}{} xlink:href=\"{}\"/>",
            num(x),
            num(y),
            num(w),
            num(h),
            style.attributes(),
            href.split_whitespace().collect::<String>()
        ),
        [x, y, w, h],
    ))
}

/// Distance within which artwork counts as lying on a part's contour.
fn edge(tolerance: f64) -> f64 {
    (2.0 * tolerance).max(0.01)
}

/// One part's material grown by the edge distance, and a band around each of
/// its exact contours (outer first, then holes).
struct Region {
    material: Paths64,
    bands: Vec<Paths64>,
    outer: Vec<Point>,
    holes: Vec<Vec<Point>>,
    bounds: [f64; 4],
    area: f64,
}

fn offset(paths: &Paths64, delta: f64, end: EndType) -> Option<Paths64> {
    let mut engine = ClipperOffset::new(2.0, delta * NM / 8.0, false, false);
    engine.add_paths(paths, JoinType::Round, end);
    let mut out = Paths64::new();
    engine.execute(delta * NM, &mut out);
    (engine.error_code() == 0 && !out.is_empty()).then_some(out)
}

impl Region {
    fn new(part: &ImportedPart, tolerance: f64) -> Option<Self> {
        let eps = edge(tolerance);
        let mut outer = part.outer.flatten(tolerance).ok()?;
        if signed_area(&outer) < 0.0 {
            outer.reverse();
        }
        let mut holes = vec![];
        for hole in &part.holes {
            let mut ring = hole.flatten(tolerance).ok()?;
            if signed_area(&ring) > 0.0 {
                ring.reverse();
            }
            holes.push(ring);
        }
        let rings: Paths64 = std::iter::once(&outer)
            .chain(&holes)
            .map(|r| to_path(r))
            .collect();
        let mut union = Clipper64::new();
        union.add_subject(&rings);
        let mut merged = Paths64::new();
        if !union.execute(ClipType::Union, FillRule::NonZero, &mut merged, None) {
            return None;
        }
        let material = offset(&merged, eps, EndType::Polygon)?;
        let bands = rings
            .iter()
            .map(|r| offset(&vec![r.clone()], eps, EndType::Joined))
            .collect::<Option<Vec<_>>>()?;
        let [x0, y0, x1, y1] = bounds(&outer);
        Some(Self {
            bounds: [x0 - eps, y0 - eps, x1 + eps, y1 + eps],
            area: part.area,
            material,
            bands,
            outer,
            holes,
        })
    }

    fn may_hold(&self, points: &[Point]) -> bool {
        let [x0, y0, x1, y1] = bounds(points);
        x0 >= self.bounds[0] && y0 >= self.bounds[1] && x1 <= self.bounds[2] && y1 <= self.bounds[3]
    }

    /// Whether the polyline lies on the part's material, its contours included.
    fn holds(&self, points: &[Point]) -> bool {
        self.may_hold(points) && covered(&self.material, points)
    }

    /// The contour (0 is the outer, then holes) the polyline runs along.
    fn ring_along(&self, points: &[Point]) -> Option<usize> {
        if !self.may_hold(points) {
            return None;
        }
        self.bands.iter().position(|band| covered(band, points))
    }

    fn holds_point(&self, p: Point) -> bool {
        contains(&self.outer, p) && !self.holes.iter().any(|h| contains(h, p))
    }
}

/// Whether no stretch of the polyline lies outside the closed region.
fn covered(region: &Paths64, points: &[Point]) -> bool {
    let mut clipper = Clipper64::new();
    clipper.add_open_subject(&vec![to_path(points)]);
    clipper.add_clip(region);
    let (mut closed, mut open) = (Paths64::new(), Paths64::new());
    if !clipper.execute(
        ClipType::Difference,
        FillRule::NonZero,
        &mut closed,
        Some(&mut open),
    ) {
        return false;
    }
    let outside: f64 = open
        .iter()
        .map(|path| {
            from_path(path)
                .windows(2)
                .map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))
                .sum::<f64>()
        })
        .sum();
    outside <= 1e-6
}

/// The smallest part whose material holds every polyline.
fn holder(regions: &[Option<Region>], test: impl Fn(&Region) -> bool) -> Option<usize> {
    regions
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.as_ref().filter(|r| test(r)).map(|r| (i, r.area)))
        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
        .map(|(i, _)| i)
}

/// For each shape (its runs in mm), whether one part holds all of it. An open
/// run left after chaining that lies on a part is artwork that moves with the
/// part rather than an unfinished cut; so is a fill-only shape on a part.
pub(super) fn on_parts(parts: &[ImportedPart], shapes: &[&[Piece]], tolerance: f64) -> Vec<bool> {
    let regions: Vec<_> = parts.iter().map(|p| Region::new(p, tolerance)).collect();
    shapes
        .iter()
        .map(|pieces| {
            let lines: Option<Vec<_>> = pieces
                .iter()
                .map(|p| polyline(p.start, &p.segments, tolerance))
                .collect();
            lines.is_some_and(|lines| {
                !lines.is_empty()
                    && holder(&regions, |r| lines.iter().all(|l| r.holds(l))).is_some()
            })
        })
        .collect()
}

/// Give each part the colours of its contours and the artwork lying on it.
pub(super) fn attach(
    parts: &mut [ImportedPart],
    items: &[Item],
    roles: &[Role],
    tolerance: f64,
    warnings: &mut Diagnostics,
) {
    let regions: Vec<_> = parts.iter().map(|p| Region::new(p, tolerance)).collect();
    let mut colors: Vec<Vec<Option<String>>> = parts
        .iter()
        .map(|p| vec![None; 1 + p.holes.len()])
        .collect();
    let mut elements: Vec<Vec<ArtworkElement>> = vec![vec![]; parts.len()];
    let (mut kept, mut left_out) = (0, 0);
    for (item, role) in items.iter().zip(roles) {
        if !role.eligible {
            continue;
        }
        match &item.probe {
            Probe::Pieces if role.selected => {
                let Some(lines) = item.polylines(tolerance) else {
                    continue;
                };
                // Pieces along a contour drew that cut; others on a part are
                // its artwork. Runs elsewhere were reported as open paths.
                let mut on_part: Vec<Vec<usize>> = vec![vec![]; parts.len()];
                for (k, points) in lines.iter().enumerate() {
                    let along = regions
                        .iter()
                        .enumerate()
                        .find_map(|(i, r)| r.as_ref()?.ring_along(points).map(|ring| (i, ring)));
                    if let Some((part, ring)) = along {
                        colors[part][ring].get_or_insert_with(|| role.color.clone());
                    } else if let Some(part) = holder(&regions, |r| r.holds(points)) {
                        on_part[part].push(k);
                    }
                }
                for (part, pieces) in on_part.iter().enumerate() {
                    if let Some(element) = (!pieces.is_empty()).then(|| item.path(pieces)).flatten()
                    {
                        elements[part].push(element);
                        kept += 1;
                    }
                }
            }
            Probe::Pieces => {
                let lines = item.polylines(tolerance).unwrap_or_default();
                let part = (!lines.is_empty())
                    .then(|| holder(&regions, |r| lines.iter().all(|l| r.holds(l))))
                    .flatten();
                let all: Vec<usize> = (0..item.pieces.len()).collect();
                match part.and_then(|part| Some((part, item.path(&all)?))) {
                    Some((part, element)) => {
                        elements[part].push(element);
                        kept += 1;
                    }
                    None => left_out += 1,
                }
            }
            Probe::Point(p) => {
                let part = holder(&regions, |r| r.holds_point(*p));
                match part.zip(item.markup.clone().and_then(|m| item.element(m))) {
                    Some((part, element)) => {
                        elements[part].push(element);
                        kept += 1;
                    }
                    None => left_out += 1,
                }
            }
            Probe::Ring(ring) => {
                let part = holder(&regions, |r| r.holds(ring));
                match part.zip(item.markup.clone().and_then(|m| item.element(m))) {
                    Some((part, element)) => {
                        elements[part].push(element);
                        kept += 1;
                    }
                    None => left_out += 1,
                }
            }
        }
    }
    let mut with_artwork = 0;
    for ((part, colors), elements) in parts.iter_mut().zip(colors).zip(elements) {
        let artwork = PartArtwork {
            contour_colors: colors
                .into_iter()
                .map(|c| c.filter(|c| is_hex(c)).unwrap_or_else(|| "#000000".into()))
                .collect(),
            elements,
        };
        with_artwork += usize::from(!artwork.elements.is_empty());
        if !artwork.is_plain() {
            part.artwork = Some(artwork);
        }
    }
    if kept + left_out > 0 {
        let mut message = format!(
            "{kept} SVG element(s) on {with_artwork} part(s) move with their part in SVG exports"
        );
        if left_out > 0 {
            message.push_str(&format!(
                "; {left_out} element(s) outside every part outline, or images linked rather than embedded, are left out of exports"
            ));
        }
        warnings.push(
            ImportEntry::Artwork {
                kept,
                parts: with_artwork,
                left_out,
            },
            message,
        );
    }
}

fn is_hex(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|c| c.is_ascii_hexdigit())
}
