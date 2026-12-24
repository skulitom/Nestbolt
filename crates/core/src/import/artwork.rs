//! Artwork that moves with SVG parts. Closed contours of the selected colours
//! set each part's collision outline and holes; the reader remembers the colour
//! of the elements that drew them. Other visible elements lying on a part
//! (score lines, engraved fills, text and embedded images) are kept, sanitised,
//! in the part's frame, so an SVG export can move them with the part. This
//! follows the LightBurn reader, which moves artwork inside a cutting outline
//! with that outline.
use std::collections::{BTreeMap, BTreeSet};

use clipper2_rust::{
    ClipType, Clipper64, ClipperOffset, EndType, FillRule, JoinType, Paths64, Rect64,
};
use roxmltree::Node;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::bounds_tree::{BoundsTree, Entry};
use super::engraving::{self, CAPITALS};
use super::svg_style::{Rule, Style, safe_value};
use super::svg_viewport::Page;
use super::{
    Affine, Diagnostics, ImportEntry, ImportedPart, NM, Options, Piece, Point, Segment, from_path,
    lettering, map_segments, signed_area, to_path,
};
use crate::curves::{Contour, bounds, contains, contains_reach};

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
    /// Layer that DXF exports write the element on, from
    /// `Options::engrave_layers`. An element without one is in SVG exports only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<String>,
    /// Text drawn as lines, which a mirrored copy of the part keeps readable.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lettering: bool,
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
                    layer: e.layer.clone(),
                    lettering: e.lettering,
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
    #[serde(default)]
    layer: Option<String>,
    #[serde(default)]
    lettering: bool,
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
                let element = ArtworkElement {
                    svg,
                    transform: e.transform,
                    layer: e.layer,
                    lettering: e.lettering,
                };
                super::engraving::mark(&element)
                    .map_err(|why| format!("artwork element {}: {why}", i + 1))?;
                Ok(element)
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
            (None, "text" | "tspan", k) if TEXT_POSITION.contains(&k) => {
                text_value(k, value).map(|v| (k, v))
            }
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

/// Which entities a reader keeps as artwork on its parts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ArtworkRule {
    /// None: inspection only.
    #[default]
    None,
    /// Every visible entity lying on a part that is not one of its contours,
    /// open runs of the selected colours included.
    Svg,
    /// The entities an explicit layer or colour selection leaves out, lying on
    /// a part; every open run of the selected colours stays an open contour.
    Dxf,
}

/// Stroke width of DXF artwork in SVG exports, in mm.
pub(super) const DRAWN_STROKE_MM: f64 = 0.1;

/// What a reader keeps of one drawing entity, parallel to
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
}

/// How the cut selection treated an entity.
pub(super) struct Role {
    pub selected: bool,
    /// Visible artwork that may follow a part.
    pub eligible: bool,
    pub color: String,
    /// The engraving layer the entity is on.
    pub layer: Option<String>,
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

    /// A DXF entity's geometry, already in mm, kept as a thin stroke in its
    /// colour.
    pub fn drawn(pieces: Vec<(Point, Vec<Segment>)>, color: &str) -> Self {
        let stroke = hex_color(color).unwrap_or_else(|| "#000000".into());
        Self {
            transform: Some(Affine::IDENTITY),
            attributes: format!(
                " fill=\"none\" stroke=\"{stroke}\" stroke-width=\"{DRAWN_STROKE_MM}\""
            ),
            pieces,
            markup: None,
            probe: Probe::Pieces,
        }
    }

    /// A line of DXF text, as strokes or, if `live`, kept as text.
    pub fn text(text: &super::engraving::Text, color: &str, live: bool) -> Self {
        let strokes = (!live).then(|| text.strokes(color).ok()).flatten();
        let (transform, markup) = strokes.unwrap_or_else(|| (text.transform, text.svg(color)));
        Self {
            transform: Some(transform),
            attributes: String::new(),
            pieces: vec![],
            markup: Some(markup),
            probe: Probe::Point(text.start()),
        }
    }

    /// Whether the item has something to place.
    /// Draw an engraved `<text>` as single lines, in its own colour. False, and
    /// it stays text, if its layout or a character of it cannot be drawn.
    pub fn draw_text(&mut self, node: Node, style: &Style, rules: &[Rule], page: &Page) -> bool {
        let (Some(transform), true) = (self.transform, self.markup.is_some()) else {
            return false;
        };
        let Some((path, scale)) = lettered(node, style, rules, page) else {
            return false;
        };
        let transform = Affine::scale(scale).then(transform);
        let mm = transform.determinant().abs().sqrt();
        self.markup = Some(format!(
            "<path d=\"{path}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\"/>",
            hex_color(&style.color()).unwrap_or_else(|| "#000000".into()),
            crate::export::num((DRAWN_STROKE_MM / mm).max(1e-6)),
        ));
        self.transform = Some(transform);
        true
    }

    /// Whether this is text drawn as lines.
    pub fn is_lettering(&self) -> bool {
        matches!(self.probe, Probe::Point(_))
            && self.markup.as_ref().is_some_and(|m| m.starts_with("<path"))
    }

    pub fn has_content(&self) -> bool {
        !self.pieces.is_empty() || self.markup.is_some()
    }

    /// The element as a library stores it: written again by `clean`, so a
    /// saved library loads back unchanged.
    fn element(&self, svg: String) -> Option<ArtworkElement> {
        let a = self.transform?;
        Some(ArtworkElement {
            svg: clean(&svg).ok()?,
            transform: [a.m[0][0], a.m[1][0], a.m[0][1], a.m[1][1], a.t[0], a.t[1]],
            layer: None,
            lettering: self.is_lettering(),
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
pub(crate) fn polyline(start: Point, segments: &[Segment], tolerance: f64) -> Option<Vec<Point>> {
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

/// About the middle of a text's first line and its capital height, in user units.
/// Without its font the length of the line is a guess.
pub(super) fn text_middle(node: Node, style: &Style, page: &Page, line: &str) -> (Point, f64) {
    let size = (style.property("font-size"))
        .and_then(|v| v.parse::<svgtypes::Length>().ok())
        .and_then(|len| page.user_units(len, "font-size"))
        .unwrap_or(16.0);
    let [x, y] = anchor(node, page);
    let half = 0.3 * size * line.chars().count() as f64;
    let across = match style.property("text-anchor") {
        Some("middle") => 0.0,
        Some("end") => -half,
        _ => half,
    };
    let height = CAPITALS * size;
    ([x + across, y - height / 2.0], height)
}

const TEXT_POSITION: [&str; 7] = ["x", "y", "dx", "dy", "rotate", "textLength", "lengthAdjust"];
/// Text position attributes holding lengths, one or a list.
const TEXT_LENGTHS: [&str; 5] = ["x", "y", "dx", "dy", "textLength"];
/// Longest text position list kept, in bytes: a per-glyph list of a long line
/// of text, far beyond the 256 bytes allowed for a style value.
const TEXT_LIST_BYTES: usize = 64 * 1024;

/// A text position value as stored: lengths (not percentages, which would
/// resolve against the destination sheet) or numbers, one or a list, or a
/// `lengthAdjust` keyword. The same rule accepts what [`position`] writes and
/// what [`clean`] reads back, so long per-glyph lists are kept.
fn text_value<'a>(key: &str, value: &'a str) -> Option<&'a str> {
    let value = value.trim();
    if key == "lengthAdjust" {
        return matches!(value, "spacing" | "spacingAndGlyphs").then_some(value);
    }
    let mut tokens = value
        .split([' ', ',', '\t', '\n', '\r'])
        .filter(|t| !t.is_empty())
        .peekable();
    let valid = |t: &str| {
        if TEXT_LENGTHS.contains(&key) {
            t.parse::<svgtypes::Length>()
                .is_ok_and(|l| l.number.is_finite() && l.unit != svgtypes::LengthUnit::Percent)
        } else {
            t.parse::<f64>().is_ok_and(f64::is_finite)
        }
    };
    (value.len() <= TEXT_LIST_BYTES && tokens.peek().is_some() && tokens.all(valid))
        .then_some(value)
}

/// A text position attribute as kept. Each length in a list is resolved
/// against the source page into user units: percentages would otherwise
/// resolve against the sheet the part is exported onto. Font-relative lengths
/// stay as written, since the font size moves with the element. None leaves
/// the attribute out: unreadable, or a percentage without a page size.
fn position(node: Node, key: &str, page: &Page) -> Option<String> {
    let value = node.attribute(key)?;
    if !TEXT_LENGTHS.contains(&key) {
        return text_value(key, value).map(str::to_owned);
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
    (!out.is_empty())
        .then(|| out.join(" "))
        .filter(|v| text_value(key, v).is_some())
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

/// The strokes of an SVG text's lines and the size of a letter unit in user
/// units, or None if only a font could lay the text out.
fn lettered(node: Node, style: &Style, rules: &[Rule], page: &Page) -> Option<(String, f64)> {
    struct Line {
        text: String,
        at: Point,
        across: f64,
    }
    struct Lines<'a> {
        all: Vec<Line>,
        /// Every line has one font size.
        size: Option<f64>,
        keep_spaces: bool,
        rules: &'a [Rule],
        page: &'a Page,
    }
    impl Lines<'_> {
        fn read(&mut self, node: Node, style: &Style) -> Option<()> {
            let size = match style.property("font-size") {
                None | Some("medium") => 16.0,
                Some(v) => {
                    let len = v.parse::<svgtypes::Length>().ok()?;
                    use svgtypes::LengthUnit as U;
                    if matches!(len.unit, U::Em | U::Ex | U::Percent) {
                        return None;
                    }
                    self.page.user_units(len, "font-size")?
                }
            };
            if !(size.is_finite() && size > 0.0) {
                return None;
            }
            let plain = |key: &str, values: &[&str]| {
                style.property(key).is_none_or(|v| values.contains(&v))
            };
            if !plain("baseline-shift", &["0", "baseline"])
                || !plain("writing-mode", &["lr", "lr-tb", "horizontal-tb"])
                || !plain("direction", &["ltr"])
            {
                return None;
            }
            let drop = match style
                .property("dominant-baseline")
                .or(style.property("alignment-baseline"))
            {
                None | Some("auto" | "alphabetic" | "baseline") => 0.0,
                Some("middle" | "central") => CAPITALS / 2.0 * size,
                Some("hanging") => CAPITALS * size,
                Some(_) => return None,
            };
            let first = |key: &str| -> Option<Option<f64>> {
                let Some(value) = position(node, key, self.page) else {
                    return Some(None);
                };
                let value = value.split(' ').next()?;
                let number = |v: &str, unit: f64| v.parse::<f64>().ok().map(|v| Some(v * unit));
                match value {
                    v if v.ends_with("em") => number(&v[..v.len() - 2], size),
                    v if v.ends_with("ex") => number(&v[..v.len() - 2], size / 2.0),
                    v => number(v, 1.0),
                }
            };
            let [x, y, dx, dy, turn] = ["x", "y", "dx", "dy", "rotate"].map(first);
            let (x, y, dx, dy) = (x?, y?, dx?.unwrap_or(0.0), dy?.unwrap_or(0.0));
            if turn?.is_some_and(|r| r != 0.0) {
                return None;
            }
            let whole = self.all.is_empty();
            if whole || x.is_some() || y.is_some() || dx != 0.0 || dy != 0.0 {
                let last = self.all.last();
                // Where a line ends depends on the font.
                if x.is_none() && last.is_some_and(|l| !l.text.trim().is_empty()) {
                    return None;
                }
                let from = last.map_or([0.0, 0.0], |l| l.at);
                let across = match style.property("text-anchor") {
                    Some("middle") => 0.5,
                    Some("end") => 1.0,
                    _ => 0.0,
                };
                // The drop is in `at`, and a line after this one starts from it.
                let down = if whole { drop } else { 0.0 };
                let at = [
                    x.unwrap_or(from[0]) + dx,
                    y.map_or(from[1] + down, |y| y + drop) + dy,
                ];
                self.all.push(Line {
                    text: String::new(),
                    at,
                    across,
                });
            }
            for child in node.children() {
                if child.is_text() {
                    for c in child.text().unwrap_or("").chars() {
                        let line = self.all.last_mut()?;
                        if !c.is_whitespace() {
                            if *self.size.get_or_insert(size) != size {
                                return None;
                            }
                            line.text.push(c);
                        } else if self.keep_spaces
                            || !(line.text.is_empty() || line.text.ends_with(' '))
                        {
                            line.text.push(' ');
                        }
                    }
                } else if svg_element(child) {
                    let inner = style.at(child, self.rules);
                    match child.tag_name().name() {
                        _ if inner.hidden => {}
                        "tspan" | "a" => self.read(child, &inner)?,
                        "textPath" | "tref" => return None,
                        _ => {}
                    }
                }
            }
            Some(())
        }
    }
    let mut lines = Lines {
        all: vec![],
        size: None,
        keep_spaces: node
            .ancestors()
            .find_map(|n| n.attribute(("http://www.w3.org/XML/1998/namespace", "space")))
            == Some("preserve"),
        rules,
        page,
    };
    lines.read(node, style)?;
    let scale = lines.size? * CAPITALS / lettering::CAPITAL;
    let mut path = String::new();
    for line in &lines.all {
        let (strokes, width) = lettering::line(line.text.trim_end()).ok()?;
        if strokes.is_empty() {
            continue;
        }
        if !path.is_empty() {
            path.push(' ');
        }
        path.push_str(&lettering::shifted(
            &strokes,
            line.at[0] / scale - width * line.across,
            line.at[1] / scale,
        ));
    }
    (!path.is_empty()).then_some((path, scale))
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

/// Distance within which a selected piece counts as drawing a part's contour.
fn edge(tolerance: f64) -> f64 {
    (2.0 * tolerance).max(0.01)
}

/// How far artwork may reach past a part's material and still lie on it, in
/// mm: half a typical 0.1 to 0.2 mm laser stroke, such as a score line snapped
/// to the outline's visual edge.
const ARTWORK_SLACK_MM: f64 = 0.1;

/// Distance within which artwork counts as lying on a part's material.
fn artwork_slack(tolerance: f64) -> f64 {
    (2.0 * tolerance).max(ARTWORK_SLACK_MM)
}

/// One part's material grown by the edge distance and by the artwork slack,
/// and a band of the edge distance around each of its exact contours (outer
/// first, then holes).
struct Region {
    material: Paths64,
    reach: Paths64,
    bands: Vec<Paths64>,
    /// The same bands around the lines that a solid part has in place of holes.
    inner: Vec<Paths64>,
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
        let slack = artwork_slack(tolerance);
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
        let reach = offset(&merged, slack, EndType::Polygon)?;
        let bands = rings
            .iter()
            .map(|r| offset(&vec![r.clone()], eps, EndType::Joined))
            .collect::<Option<Vec<_>>>()?;
        let inner = (part.inner.iter())
            .map(|line| {
                let ring = line.contour.flatten(tolerance).ok()?;
                offset(&vec![to_path(&ring)], eps, EndType::Joined)
            })
            .collect::<Option<Vec<_>>>()?;
        let [x0, y0, x1, y1] = bounds(&outer);
        Some(Self {
            bounds: [x0 - slack, y0 - slack, x1 + slack, y1 + slack],
            area: part.area,
            material,
            reach,
            bands,
            inner,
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

    /// Whether the polyline lies within the artwork slack of the part.
    fn reaches(&self, points: &[Point]) -> bool {
        self.may_hold(points) && covered(&self.reach, points)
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

/// How far beyond a polyline's bounds `covered` keeps its region, in Clipper
/// units (nm).
const CROP_MARGIN_NM: f64 = 1000.0;

/// Whether no stretch of the polyline lies outside the closed region.
fn covered(region: &Paths64, points: &[Point]) -> bool {
    // Only the region around the polyline matters: cropping it to the
    // polyline's bounds, in linear time, keeps the boolean operation small
    // when a long contour is tested one short piece at a time.
    let [x0, y0, x1, y1] = bounds(points).map(|v| v * NM);
    let window = Rect64::new(
        (x0 - CROP_MARGIN_NM).floor() as i64,
        (y0 - CROP_MARGIN_NM).floor() as i64,
        (x1 + CROP_MARGIN_NM).ceil() as i64,
        (y1 + CROP_MARGIN_NM).ceil() as i64,
    );
    let mut clipper = Clipper64::new();
    clipper.add_open_subject(&vec![to_path(points)]);
    clipper.add_clip(&clipper2_rust::rect_clip_64(&window, region));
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

/// One contour of a part.
struct PartRing {
    part: usize,
    /// 0 for the outer contour, then each hole in order.
    ring: usize,
}

/// Each part's region, with trees of their bounds to find the parts that may
/// hold a point without testing every part.
struct Regions {
    regions: Vec<Option<Region>>,
    /// Keyed by part area, to find the smallest part.
    by_area: BoundsTree,
    /// Keyed by part index, to find the first part.
    by_index: BoundsTree,
}

impl Regions {
    fn new(parts: &[ImportedPart], tolerance: f64) -> Self {
        let regions: Vec<_> = parts.iter().map(|p| Region::new(p, tolerance)).collect();
        let tree = |key: fn(usize, &Region) -> f64| {
            let entries: Vec<Entry> = regions
                .iter()
                .enumerate()
                .filter_map(|(index, r)| {
                    let r = r.as_ref()?;
                    // Holding a point within the reach of `contains`, as
                    // `holds_point` tests the outline.
                    Some(Entry {
                        index,
                        bounds: contains_reach(r.bounds),
                        key: key(index, r),
                    })
                })
                .collect();
            BoundsTree::new(&entries)
        };
        Self {
            by_area: tree(|_, r| r.area),
            by_index: tree(|index, _| index as f64),
            regions,
        }
    }

    /// The contour the polyline runs along, on the first part that has one.
    fn ring_along(&self, points: &[Point]) -> Option<PartRing> {
        let first = *points.first()?;
        // Each part accepted comes before the previous one, so the last
        // accepted is the first part.
        let mut found = None;
        self.by_index.first_holding(first, f64::NEG_INFINITY, |i| {
            let ring = self.regions[i].as_ref().and_then(|r| r.ring_along(points));
            if let Some(ring) = ring {
                found = Some(PartRing { part: i, ring });
            }
            ring.is_some()
        })?;
        found
    }

    /// Whether the polyline runs along a line that a solid part has in place of a
    /// hole: that is left out, or a mark already.
    fn along_inner(&self, points: &[Point]) -> bool {
        let along = |i: usize| {
            let region = self.regions[i].as_ref();
            region.is_some_and(|r| r.inner.iter().any(|band| covered(band, points)))
        };
        let first = points.first();
        first.is_some_and(|p| {
            let found = self.by_index.first_holding(*p, f64::NEG_INFINITY, along);
            found.is_some()
        })
    }

    /// The part the polylines lie on: the smallest part whose material holds
    /// them all, or failing that the smallest that holds them within the
    /// artwork slack, so a neighbour within the slack never takes artwork from
    /// the part it is on.
    fn owner(&self, lines: &[Vec<Point>]) -> Option<usize> {
        // Overflowed coordinates lie on no part.
        if !lines.iter().flatten().flatten().all(|v| v.is_finite()) {
            return None;
        }
        self.holder(lines, |r, l| r.holds(l))
            .or_else(|| self.holder(lines, |r, l| r.reaches(l)))
    }

    /// The smallest part, the first on ties, for which `test` holds for every
    /// polyline.
    fn holder(
        &self,
        lines: &[Vec<Point>],
        test: impl Fn(&Region, &[Point]) -> bool,
    ) -> Option<usize> {
        let first = *lines.first()?.first()?;
        self.smallest_holding(first, |r| lines.iter().all(|l| test(r, l)))
    }

    /// The smallest part, the first on ties, holding the point.
    fn point_holder(&self, p: Point) -> Option<usize> {
        if !p.iter().all(|v| v.is_finite()) {
            return None;
        }
        self.smallest_holding(p, |r| r.holds_point(p))
    }

    /// The smallest part, the first on ties, whose bounds hold `p` and that
    /// passes `test`.
    fn smallest_holding(&self, p: Point, test: impl Fn(&Region) -> bool) -> Option<usize> {
        self.by_area.first_holding(p, f64::NEG_INFINITY, |i| {
            self.regions[i].as_ref().is_some_and(&test)
        })
    }
}

/// A closed line engraved on a part, for its artwork.
pub(super) fn drawn_mark(line: &Contour, color: &str, layer: &str) -> Option<ArtworkElement> {
    let item = Item::drawn(vec![(line.start, line.segments.clone())], color);
    let mut element = item.path(&[0])?;
    element.layer = Some(layer.to_owned());
    Some(element)
}

/// For each shape (its runs in mm), whether one part holds all of it. An open
/// run left after chaining that lies on a part is artwork that moves with the
/// part rather than an unfinished cut; so is a fill-only shape on a part.
pub(super) fn on_parts(parts: &[ImportedPart], shapes: &[&[Piece]], tolerance: f64) -> Vec<bool> {
    let regions = Regions::new(parts, tolerance);
    shapes
        .iter()
        .map(|pieces| {
            let lines: Option<Vec<_>> = pieces
                .iter()
                .map(|p| polyline(p.start, &p.segments, tolerance))
                .collect();
            lines.is_some_and(|lines| regions.owner(&lines).is_some())
        })
        .collect()
}

/// Give each part the colours of its contours and the artwork lying on it.
pub(super) fn attach(
    parts: &mut [ImportedPart],
    items: &[Item],
    roles: &[Role],
    rule: ArtworkRule,
    options: &Options,
    open_drawn: &engraving::Drawn,
    warnings: &mut Diagnostics,
) {
    let tolerance = options.tolerance;
    let open = engraving::engraves_open(options);
    let regions = Regions::new(parts, tolerance);
    // With one cut colour, every contour has it.
    let cut_colors: BTreeSet<&str> = roles
        .iter()
        .filter(|r| r.eligible && r.selected)
        .map(|r| r.color.as_str())
        .collect();
    let single_color = (cut_colors.len() == 1)
        .then(|| cut_colors.first().map(|c| (*c).to_owned()))
        .flatten();
    let mut colors: Vec<Vec<Option<String>>> = parts
        .iter()
        .map(|p| vec![single_color.clone(); 1 + p.holes.len()])
        .collect();
    let mut elements: Vec<Vec<ArtworkElement>> = vec![vec![]; parts.len()];
    let (mut kept, mut left_out, mut engraved) = (0, 0, 0);
    let (mut live, mut undrawn, mut lettered) = (0, 0, 0);
    // Engraving elements and the colours the drawing gave them.
    let mut painted: Vec<(usize, usize, &str)> = vec![];
    for (item, role) in items.iter().zip(roles) {
        if !role.eligible {
            continue;
        }
        match &item.probe {
            // A DXF's cuts give only their colours, already known when there
            // is one.
            Probe::Pieces
                if role.selected && rule == ArtworkRule::Dxf && single_color.is_some() && !open => {
            }
            Probe::Pieces if role.selected => {
                let Some(lines) = item.polylines(tolerance) else {
                    continue;
                };
                // Pieces along a contour drew that cut; in an SVG, others on a
                // part are its artwork. Runs elsewhere were reported as open
                // paths; a DXF reports every open run.
                // Per part, the indices of the pieces lying on it.
                let mut on_part: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
                for (k, points) in lines.iter().enumerate() {
                    if let Some(PartRing { part, ring }) = regions.ring_along(points) {
                        colors[part][ring].get_or_insert_with(|| role.color.clone());
                    } else if (rule == ArtworkRule::Svg || open)
                        && !regions.along_inner(points)
                        && let Some(part) = regions.owner(std::slice::from_ref(points))
                    {
                        on_part.entry(part).or_default().push(k);
                    }
                }
                for (part, pieces) in on_part {
                    if let Some(mut element) = item.path(&pieces) {
                        if open {
                            element.layer = Some(engraving::OPEN_LAYER.into());
                            engraved += 1;
                            painted.push((part, elements[part].len(), role.color.as_str()));
                        }
                        elements[part].push(element);
                        kept += 1;
                    }
                }
            }
            Probe::Pieces => {
                let lines = item.polylines(tolerance).unwrap_or_default();
                let part = (!lines.is_empty()).then(|| regions.owner(&lines)).flatten();
                let all: Vec<usize> = (0..item.pieces.len()).collect();
                match part.and_then(|part| Some((part, item.path(&all)?))) {
                    Some((part, mut element)) => {
                        element.layer.clone_from(&role.layer);
                        engraved += usize::from(role.layer.is_some());
                        if role.layer.is_some() {
                            painted.push((part, elements[part].len(), role.color.as_str()));
                        }
                        elements[part].push(element);
                        kept += 1;
                    }
                    None => left_out += 1,
                }
            }
            Probe::Point(p) => {
                let part = regions.point_holder(*p);
                match part.zip(item.markup.clone().and_then(|m| item.element(m))) {
                    Some((part, mut element)) => {
                        // A DXF text cannot hold an SVG text's own layout.
                        if rule == ArtworkRule::Dxf || item.is_lettering() {
                            element.layer.clone_from(&role.layer);
                            engraved += usize::from(role.layer.is_some());
                            if role.layer.is_some() {
                                painted.push((part, elements[part].len(), role.color.as_str()));
                                lettered += usize::from(item.is_lettering());
                            }
                        } else {
                            live += 1;
                            undrawn += usize::from(role.layer.is_some());
                        }
                        elements[part].push(element);
                        kept += 1;
                    }
                    None => left_out += 1,
                }
            }
            Probe::Ring(ring) => {
                let part = regions.owner(std::slice::from_ref(ring));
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
    // Laser software runs one step per colour: engraving in a colour of the
    // cuts, or close to one, gets another.
    let cut: BTreeSet<String> = colors
        .iter()
        .flatten()
        .map(|c| {
            c.as_deref()
                .and_then(hex_color)
                .unwrap_or_else(|| "#000000".into())
        })
        .collect();
    for (part, index, own) in painted {
        let element = &mut elements[part][index];
        if let Some(layer) = &element.layer
            && rule == ArtworkRule::Svg
        {
            let color = engraving::safe_color(options, layer, own, &cut);
            if hex_color(own).as_ref() != Some(&color) {
                engraving::repaint(&mut element.svg, &color);
            }
        } else if element.layer.as_deref() == Some(engraving::OPEN_LAYER) {
            let color = engraving::color(options, engraving::OPEN_LAYER, &cut, open_drawn);
            engraving::repaint(&mut element.svg, color);
        }
    }
    let mut with_artwork = 0;
    for ((part, colors), elements) in parts.iter_mut().zip(colors).zip(elements) {
        let artwork = PartArtwork {
            contour_colors: colors
                .into_iter()
                .map(|c| {
                    c.and_then(|c| hex_color(&c))
                        .unwrap_or_else(|| "#000000".into())
                })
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
            "{kept} drawing element(s) on {with_artwork} part(s) move with their part in SVG exports"
        );
        if engraved > 0 {
            message.push_str(&format!(
                ", {engraved} of them on engraving layers in DXF exports too"
            ));
            if lettered > 0 {
                message.push_str("; their text is drawn as plain single lines, not in its font");
            }
        }
        if kept > engraved {
            message.push_str(&format!(
                "; DXF exports leave out {} of them, since neither their layer nor their colour is named for engraving",
                kept - engraved
            ));
        }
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
    if live > 0 {
        warnings.push(
            ImportEntry::SvgText { count: live },
            format!(
                "{live} text element(s) will be missing from DXF exports, and some laser software leaves them out of SVG exports too. {}",
                if undrawn == live {
                    "Nestbolt cannot draw their layout or characters as lines: convert them to paths in the source drawing (Inkscape: Path > Object to Path) and name their layer or colour for engraving"
                } else {
                    "Name their layer or colour for engraving, or \"text\" for all text, and they are drawn as single lines; convert them to paths in the source drawing to keep their font"
                }
            ),
        );
    }
}

fn is_hex(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// A selection colour key as `#rrggbb`: as given, or a DXF colour number
/// (`aci:<n>`) in AutoCAD's default palette. None for BYBLOCK (0) and BYLAYER
/// (256), which the DXF reader resolves before this.
pub(super) fn hex_color(key: &str) -> Option<String> {
    if is_hex(key) {
        return Some(key.to_owned());
    }
    let index = key.strip_prefix("aci:")?.parse::<u8>().ok()?;
    // 7 is white on screen and black on paper, as cut lines are drawn.
    match index {
        0 => None,
        7 => Some("#000000".into()),
        _ => Some(format!("#{:06x}", ACI_RGB[usize::from(index)])),
    }
}

/// AutoCAD's default colour palette by colour number, as plotted on white;
/// entry 0 is unused. Entries 10 to 249 are hues in 15 degree steps at five
/// brightnesses, each at full and half saturation (ezdxf's
/// `DXF_DEFAULT_PAPERSPACE_COLORS`); 250 to 255 are a grey ramp ending in
/// white. Some numbers share a colour in AutoCAD too (1 and 10, 2 and 50, ...).
const ACI_RGB: [u32; 256] = [
    0x000000, 0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff, 0xffffff, 0x808080,
    0xc0c0c0, 0xff0000, 0xff7f7f, 0xa50000, 0xa55252, 0x7f0000, 0x7f3f3f, 0x4c0000, 0x4c2626,
    0x260000, 0x261313, 0xff3f00, 0xff9f7f, 0xa52900, 0xa56752, 0x7f1f00, 0x7f4f3f, 0x4c1300,
    0x4c2f26, 0x260900, 0x261713, 0xff7f00, 0xffbf7f, 0xa55200, 0xa57c52, 0x7f3f00, 0x7f5f3f,
    0x4c2600, 0x4c3926, 0x261300, 0x261c13, 0xffbf00, 0xffdf7f, 0xa57c00, 0xa59152, 0x7f5f00,
    0x7f6f3f, 0x4c3900, 0x4c4226, 0x261c00, 0x262113, 0xffff00, 0xffff7f, 0xa5a500, 0xa5a552,
    0x7f7f00, 0x7f7f3f, 0x4c4c00, 0x4c4c26, 0x262600, 0x262613, 0xbfff00, 0xdfff7f, 0x7ca500,
    0x91a552, 0x5f7f00, 0x6f7f3f, 0x394c00, 0x424c26, 0x1c2600, 0x212613, 0x7fff00, 0xbfff7f,
    0x52a500, 0x7ca552, 0x3f7f00, 0x5f7f3f, 0x264c00, 0x394c26, 0x132600, 0x1c2613, 0x3fff00,
    0x9fff7f, 0x29a500, 0x67a552, 0x1f7f00, 0x4f7f3f, 0x134c00, 0x2f4c26, 0x092600, 0x172613,
    0x00ff00, 0x7fff7f, 0x00a500, 0x52a552, 0x007f00, 0x3f7f3f, 0x004c00, 0x264c26, 0x002600,
    0x132613, 0x00ff3f, 0x7fff9f, 0x00a529, 0x52a567, 0x007f1f, 0x3f7f4f, 0x004c13, 0x264c2f,
    0x002609, 0x132617, 0x00ff7f, 0x7fffbf, 0x00a552, 0x52a57c, 0x007f3f, 0x3f7f5f, 0x004c26,
    0x264c39, 0x002613, 0x13261c, 0x00ffbf, 0x7fffdf, 0x00a57c, 0x52a591, 0x007f5f, 0x3f7f6f,
    0x004c39, 0x264c42, 0x00261c, 0x132621, 0x00ffff, 0x7fffff, 0x00a5a5, 0x52a5a5, 0x007f7f,
    0x3f7f7f, 0x004c4c, 0x264c4c, 0x002626, 0x132626, 0x00bfff, 0x7fdfff, 0x007ca5, 0x5291a5,
    0x005f7f, 0x3f6f7f, 0x00394c, 0x26424c, 0x001c26, 0x132126, 0x007fff, 0x7fbfff, 0x0052a5,
    0x527ca5, 0x003f7f, 0x3f5f7f, 0x00264c, 0x26394c, 0x001326, 0x131c26, 0x003fff, 0x7f9fff,
    0x0029a5, 0x5267a5, 0x001f7f, 0x3f4f7f, 0x00134c, 0x262f4c, 0x000926, 0x131726, 0x0000ff,
    0x7f7fff, 0x0000a5, 0x5252a5, 0x00007f, 0x3f3f7f, 0x00004c, 0x26264c, 0x000026, 0x131326,
    0x3f00ff, 0x9f7fff, 0x2900a5, 0x6752a5, 0x1f007f, 0x4f3f7f, 0x13004c, 0x2f264c, 0x090026,
    0x171326, 0x7f00ff, 0xbf7fff, 0x5200a5, 0x7c52a5, 0x3f007f, 0x5f3f7f, 0x26004c, 0x39264c,
    0x130026, 0x1c1326, 0xbf00ff, 0xdf7fff, 0x7c00a5, 0x9152a5, 0x5f007f, 0x6f3f7f, 0x39004c,
    0x42264c, 0x1c0026, 0x211326, 0xff00ff, 0xff7fff, 0xa500a5, 0xa552a5, 0x7f007f, 0x7f3f7f,
    0x4c004c, 0x4c264c, 0x260026, 0x261326, 0xff00bf, 0xff7fdf, 0xa5007c, 0xa55291, 0x7f005f,
    0x7f3f6f, 0x4c0039, 0x4c2642, 0x26001c, 0x261321, 0xff007f, 0xff7fbf, 0xa50052, 0xa5527c,
    0x7f003f, 0x7f3f5f, 0x4c0026, 0x4c2639, 0x260013, 0x26131c, 0xff003f, 0xff7f9f, 0xa50029,
    0xa55267, 0x7f001f, 0x7f3f4f, 0x4c0013, 0x4c262f, 0x260009, 0x261317, 0x333333, 0x505050,
    0x696969, 0x828282, 0xbebebe, 0xffffff,
];
