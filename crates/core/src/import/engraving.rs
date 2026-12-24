//! Engraving layers (`Options::engrave_layers`): lines and text on the named
//! layers, or in the named colours, are never cut. They move with the part they lie on into SVG exports,
//! as other artwork does, and into DXF exports on a layer of the same name.
use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, ensure};

use super::artwork::{ArtworkElement, DRAWN_STROKE_MM, PartArtwork, escape, hex_color};
use super::selection::color_key;
use super::{Affine, Entity, Options, Origin, Point, lettering, svg_path};
use crate::curves::{Contour, Segment};
use crate::export::num;

/// Capital height per font size: DXF gives the first, SVG the second. Arial's.
pub(super) const CAPITALS: f64 = 0.716;
/// How far letters reach below the baseline, per capital height.
const DESCENT: f64 = 0.29;
/// Baseline distance of DXF paragraph text, per capital height.
const LINE: f64 = 5.0 / 3.0;
/// Colours of engraving layers, with their DXF colour numbers. None is a colour
/// that exports give to CUT, COMMON, LEADIN or SHEET.
const PALETTE: [(&str, u8); 8] = [
    ("#00e000", 3),
    ("#ff00ff", 6),
    ("#00e0e0", 4),
    ("#d0d000", 2),
    ("#a000a0", 210),
    ("#00a000", 94),
    ("#00a0a0", 134),
    ("#a0a000", 54),
];
const UNREPEATABLE: &str = "formatted, stacked or wrapped text, which exports cannot repeat: it is left out of them; use plain text with its own line breaks, or explode it to paths";

/// The colour an entry of `Options::engrave_layers` names: `#rrggbb` or `aci:<n>`.
pub(crate) fn named_color(entry: &str) -> Option<String> {
    let entry = entry.to_ascii_lowercase();
    (entry.starts_with('#') || entry.starts_with("aci:"))
        .then(|| color_key(&entry))
        .filter(|key| hex_color(key).is_some())
}

/// The layer that DXF exports write engraving of a colour on.
fn color_layer(key: &str) -> String {
    let name = key.replace(['#', ':'], "").to_uppercase();
    // Not the colour it gets: exports have shared cuts in blue and leads in red.
    format!("ENGRAVE-WAS-{name}")
}

/// Whether an entry names this colour key; `#0000ff` names `aci:5` too.
pub(crate) fn names_color(entry: &str, color: &str) -> bool {
    named_color(entry).is_some_and(|key| {
        key == color || (key.starts_with('#') && hex_color(color).as_ref() == Some(&key))
    })
}

/// The entry of `Options::engrave_layers` for all text, and the layer that DXF
/// exports write such text on.
pub(crate) const TEXT: &str = "text";
const TEXT_LAYER: &str = "ENGRAVE-TEXT";
/// The entry for open lines lying on a part, which cannot be cut outlines, even
/// if they have the layer and colour of the cuts; and their layer.
pub(crate) const OPEN: &str = "open";
pub(super) const OPEN_LAYER: &str = "ENGRAVE-OPEN";
/// The layer that exports write the labels of the parts on, unless a drawing has one
/// of that name.
#[cfg(feature = "search")]
const LABEL: &str = "LABEL";
/// The layer of the closed lines that `Options::solid_parts` makes marks of.
pub(super) const INNER_LAYER: &str = "ENGRAVE-INNER";

pub(super) fn engraves_open(options: &Options) -> bool {
    let mut entries = options.engrave_layers.iter().flatten();
    entries.any(|s| s.eq_ignore_ascii_case(OPEN))
}

/// An SVG element in another colour: its stroke, or its fill if it has none.
pub(super) fn repaint(svg: &mut String, color: &str) {
    for key in [" stroke=\"", " fill=\""] {
        let Some(from) = svg.find(key).map(|i| i + key.len()) else {
            continue;
        };
        let Some(length) = svg[from..].find('"') else {
            continue;
        };
        if &svg[from..from + length] != "none" {
            svg.replace_range(from..from + length, color);
            return;
        }
    }
}

/// The length a part engraves, in mm: its lines, not live text.
#[cfg(feature = "search")]
pub(crate) fn length(element: &ArtworkElement) -> f64 {
    match mark(element) {
        Ok(Some(Engraved {
            mark: Mark::Lines(lines),
            ..
        })) => lines.iter().map(Contour::length).sum(),
        _ => 0.0,
    }
}

/// The engraving layer of an entity, if `Options::engrave_layers` names its
/// layer, ignoring case, or its colour, or all text and it is text.
pub(super) fn engraved(options: &Options, layer: &str, color: &str, kind: &str) -> Option<String> {
    let entries = || options.engrave_layers.iter().flatten();
    if entries().any(|s| s.to_lowercase() == layer.to_lowercase()) {
        return Some(layer.to_owned());
    }
    entries()
        .find(|s| names_color(s, color))
        .and_then(|s| named_color(s))
        .map(|key| color_layer(&key))
        .or_else(|| {
            (matches!(kind, "text" | "TEXT" | "MTEXT")
                && entries().any(|s| s.eq_ignore_ascii_case(TEXT)))
            .then(|| TEXT_LAYER.to_owned())
        })
}

fn check_layer(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.chars().count() > 255
        || name != name.trim()
        || name
            .chars()
            .any(|c| c.is_control() || "<>/\\\":;?*|=,'`".contains(c))
    {
        return Err(format!("{name:?} cannot be a DXF layer name"));
    }
    if ["CUT", "COMMON", "LEADIN", "SHEET"]
        .iter()
        .any(|s| s.eq_ignore_ascii_case(name))
    {
        return Err(format!(
            "exports write cuts or sheets on layer {name:?}; rename the engraving layer"
        ));
    }
    Ok(())
}

pub(super) fn check_options(options: &Options) -> Result<()> {
    for name in options.engrave_layers.iter().flatten() {
        if let Some(key) = named_color(name) {
            ensure!(
                !options.colors.iter().flatten().any(|c| color_key(c) == key),
                "colour {name:?} is both an engraving and a cut colour; choose one"
            );
            continue;
        }
        if let Err(why) = check_layer(name) {
            anyhow::bail!("invalid engraving layer: {why}");
        }
        for (other, kind) in [
            (&options.layers, "cut"),
            (&options.sheet_layers, "sheet outline"),
        ] {
            ensure!(
                !other
                    .iter()
                    .flatten()
                    .any(|l| l.to_lowercase() == name.to_lowercase()),
                "layer {name:?} is both an engraving and a {kind} layer; choose one"
            );
        }
    }
    Ok(())
}

/// How far apart two `#rrggbb` colours are, or `None` if one is not such a colour.
fn distance(a: &str, b: &str) -> Option<f64> {
    let channels = |c: &str| {
        let hex = c.strip_prefix('#').filter(|h| h.len() == 6)?;
        let value = u32::from_str_radix(hex, 16).ok()?;
        Some([16, 8, 0].map(|shift| f64::from(value >> shift & 255)))
    };
    let (a, b) = (channels(a)?, channels(b)?);
    Some(
        std::iter::zip(a, b)
            .map(|(x, y)| (x - y).powi(2))
            .sum::<f64>()
            .sqrt(),
    )
}

/// The distance from a colour to the nearest cut colour.
fn clearance(color: &str, cut: &BTreeSet<String>) -> f64 {
    cut.iter()
        .filter_map(|c| distance(color, c))
        .fold(f64::INFINITY, f64::min)
}

/// Laser software with a fixed palette reads a colour as its nearest entry, so
/// DXF green, #00ff00, runs with #00e000. Marks stay this far from every cut.
const APART: f64 = 100.0;

/// The colours that engraving layers have in the drawing, by lowercase name.
pub(super) type Drawn = BTreeMap<String, String>;

/// The palette's version of a colour: DXF green, #00ff00, is its #00e000.
fn nearest(color: &str) -> Option<&'static str> {
    const ALIKE: f64 = 70.0;
    PALETTE
        .iter()
        .filter_map(|(c, _)| distance(color, c).map(|d| (d, *c)))
        .filter(|(d, _)| *d < ALIKE)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, c)| c)
}

/// Whether an entry of `Options::engrave_layers` is behind this layer.
fn entry_of(entry: &str, layer: &str) -> bool {
    entry.to_lowercase() == layer.to_lowercase()
        || named_color(entry).is_some_and(|key| color_layer(&key).eq_ignore_ascii_case(layer))
        || (entry.eq_ignore_ascii_case(TEXT) && layer.eq_ignore_ascii_case(TEXT_LAYER))
        || (entry.eq_ignore_ascii_case(OPEN) && layer.eq_ignore_ascii_case(OPEN_LAYER))
}

/// The colour of an engraving layer, not one of the cut colours nor close to
/// one: laser software runs one step per colour and would cut the marks too.
/// Layers keep the colour they were drawn in if they can, and no other layer
/// gets it: a program that goes by colour would drill the pockets.
pub(super) fn color(
    options: &Options,
    layer: &str,
    cut: &BTreeSet<String>,
    drawn: &Drawn,
) -> &'static str {
    let mut entries: Vec<_> = options.engrave_layers.iter().flatten().collect();
    let inner = INNER_LAYER.to_owned();
    if options.solid_parts.is_some() {
        entries.push(&inner);
    }
    let index = (entries.iter())
        .position(|s| entry_of(s, layer))
        .unwrap_or(0);
    let mut free: Vec<_> = PALETTE
        .iter()
        .filter(|(c, _)| clearance(c, cut) >= APART)
        .collect();
    if free.is_empty() {
        // Cuts in every direction: take the colours furthest from them.
        free = PALETTE.iter().collect();
        free.sort_by(|(a, _), (b, _)| clearance(b, cut).total_cmp(&clearance(a, cut)));
    }
    let mut chosen = vec![None; entries.len()];
    for (i, entry) in entries.iter().enumerate() {
        chosen[i] = (drawn.iter())
            .find(|(name, _)| entry_of(entry, name))
            .and_then(|(_, own)| nearest(own))
            .filter(|c| free.iter().any(|(f, _)| f == c) && !chosen.contains(&Some(*c)));
    }
    let mut rest = (free.iter().map(|(c, _)| *c))
        .filter(|c| !chosen.contains(&Some(*c)))
        .collect::<Vec<_>>()
        .into_iter();
    for color in chosen.iter_mut().filter(|c| c.is_none()) {
        *color = rest.next();
    }
    let color = chosen.get(index).copied().flatten();
    color.unwrap_or(free[index % free.len()].0)
}

/// The colour an engraving element has.
fn paint(element: &ArtworkElement) -> Option<String> {
    element.layer.as_ref()?;
    let doc = roxmltree::Document::parse(&element.svg).ok()?;
    let node = doc.root_element();
    let paint = |key| node.attribute(key).filter(|v| *v != "none");
    paint("stroke").or(paint("fill")).map(str::to_owned)
}

/// The palette colour an engraving element has, if it has one.
#[cfg(feature = "search")]
fn palette_color(element: &ArtworkElement) -> Option<&'static str> {
    let color = paint(element)?;
    PALETTE.iter().find(|(c, _)| *c == color).map(|(c, _)| *c)
}

/// `own`, a colour the drawing gave to its engraving, unless laser software could
/// take it for a cut; then the layer's palette colour.
pub(super) fn safe_color(
    options: &Options,
    layer: &str,
    own: &str,
    cut: &BTreeSet<String>,
) -> String {
    match hex_color(own) {
        Some(own) if clearance(&own, cut) >= APART => own,
        _ => color(options, layer, cut, &Drawn::new()).to_owned(),
    }
}

/// The colours of the engraving layers in DXF exports, by lowercase layer name,
/// with their DXF colour numbers. Elements from a DXF bring a palette colour,
/// as those of an SVG may, or one like it; other layers take those that are left.
pub(crate) fn layer_colors<'a>(
    artworks: impl Iterator<Item = &'a PartArtwork>,
) -> BTreeMap<String, (&'static str, u8)> {
    let mut own = BTreeMap::<String, BTreeSet<&'static str>>::new();
    for element in artworks.flat_map(|a| &a.elements) {
        let Some(layer) = &element.layer else {
            continue;
        };
        let colors = own.entry(dxf_layer(layer).to_lowercase()).or_default();
        colors.extend(paint(element).as_deref().and_then(nearest));
    }
    // The lowest one, whatever order the parts come in, that no layer has yet.
    let mut used = BTreeSet::new();
    let own: Vec<_> = (own.into_iter())
        .map(|(layer, colors)| {
            let color = colors.into_iter().find(|c| !used.contains(c));
            used.extend(color);
            (layer, color)
        })
        .collect();
    let mut free: Vec<_> = PALETTE.iter().filter(|(c, _)| !used.contains(c)).collect();
    if free.is_empty() {
        free = PALETTE.iter().collect();
    }
    let mut free = free.into_iter().cycle();
    own.into_iter()
        .map(|(layer, color)| {
            let entry = PALETTE
                .iter()
                .find(|(c, _)| Some(*c) == color)
                .or_else(|| free.next())
                .expect("the palette has colours");
            (layer, *entry)
        })
        .collect()
}

/// The layer of labels, with its colour and DXF colour number: nobody and no laser
/// software takes it for one of the cuts, sheets and engravings of these parts.
#[cfg(feature = "search")]
pub(crate) fn label_layer<'a>(
    artworks: impl Iterator<Item = &'a PartArtwork> + Clone,
) -> (String, &'static str, u8) {
    const LABELS: [(&str, u8); 4] = [
        ("#00a0ff", 140),
        ("#808080", 8),
        ("#8cd78c", 91),
        ("#fa9ed4", 221),
    ];
    let own = artworks.clone().flat_map(|a| {
        let elements = a.elements.iter().filter_map(paint);
        a.contour_colors.iter().cloned().chain(elements)
    });
    let layers = layer_colors(artworks.clone());
    let used: BTreeSet<String> = own
        .chain(layers.values().map(|(c, _)| (*c).to_owned()))
        .chain(crate::export::own_colors())
        .collect();
    let candidates = || LABELS.iter().chain(&PALETTE);
    let farthest =
        || candidates().max_by(|a, b| clearance(a.0, &used).total_cmp(&clearance(b.0, &used)));
    let (color, aci) = *(candidates().find(|c| clearance(c.0, &used) >= APART))
        .or_else(farthest)
        .expect("there are colours for labels");
    let name = std::iter::once(LABEL.to_owned())
        .chain((2..).map(|n| format!("{LABEL}-{n}")))
        .find(|name| !layers.contains_key(&name.to_lowercase()))
        .expect("there is always another number");
    (name, color, aci)
}

/// What an element covers in the part's frame: filled areas, and lines. How far
/// live text reaches is a guess, since its font is unknown.
#[cfg(feature = "search")]
#[derive(Default)]
pub(crate) struct Cover {
    pub solids: Vec<Vec<Point>>,
    pub lines: Vec<Vec<Point>>,
}

#[cfg(feature = "search")]
pub(crate) fn cover(element: &ArtworkElement) -> Cover {
    let [a, b, c, d, e, f] = element.transform;
    let transform = Affine {
        m: [[a, c], [b, d]],
        t: [e, f],
    };
    let mut out = Cover::default();
    let Ok(doc) = roxmltree::Document::parse(&element.svg) else {
        return out;
    };
    let node = doc.root_element();
    let area = |[x0, y0, x1, y1]: [f64; 4]| {
        [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
            .map(|p| transform.apply(p))
            .to_vec()
    };
    match node.tag_name().name() {
        "path" => {
            let filled = node.attribute("fill") != Some("none");
            let source = Origin::dxf("", "path");
            for piece in svg_path(node.attribute("d").unwrap_or(""), &source).unwrap_or_default() {
                let contour = Contour {
                    start: piece.start,
                    segments: piece.segments,
                }
                .transformed(&transform);
                let points = super::artwork::polyline(contour.start, &contour.segments, 0.05);
                (if filled {
                    &mut out.solids
                } else {
                    &mut out.lines
                })
                .extend(points);
            }
        }
        "image" => {
            let [x, y, w, h] = ["x", "y", "width", "height"].map(|k| first_number(node, k));
            let (x, y) = (x.unwrap_or(0.0), y.unwrap_or(0.0));
            if let (Some(w), Some(h)) = (w, h) {
                out.solids.push(area([x, y, x + w, y + h]));
            }
        }
        _ => {
            let mut lines = vec![];
            written(node, 16.0, "start", &mut lines);
            for (x, y, size, anchor, letters) in lines.into_iter().filter(|l| l.4 > 0) {
                let width = 0.65 * size * letters as f64;
                let x = match anchor {
                    "middle" => x - width / 2.0,
                    "end" => x - width,
                    _ => x,
                };
                let reach = [x, y - size, x + width, y + 0.3 * size];
                out.solids.push(area(reach));
            }
        }
    }
    out
}

#[cfg(feature = "search")]
fn first_number(node: roxmltree::Node, key: &str) -> Option<f64> {
    let value = node.attribute(key)?.split([' ', ',']).next()?;
    value.parse().ok().filter(|v: &f64| v.is_finite())
}

/// The lines of a kept text: their start, font size and anchor, and how many
/// characters they have.
#[cfg(feature = "search")]
fn written<'a>(
    node: roxmltree::Node<'a, '_>,
    size: f64,
    anchor: &'a str,
    lines: &mut Vec<(f64, f64, f64, &'a str, usize)>,
) {
    let size = first_number(node, "font-size").unwrap_or(size);
    let anchor = node.attribute("text-anchor").unwrap_or(anchor);
    let [x, y, dx, dy] = ["x", "y", "dx", "dy"].map(|k| first_number(node, k));
    if lines.is_empty() || [x, y, dy].iter().any(Option::is_some) {
        let from = lines.last().map_or((0.0, 0.0), |l| (l.0, l.1));
        let at = (
            x.unwrap_or(from.0) + dx.unwrap_or(0.0),
            y.unwrap_or(from.1) + dy.unwrap_or(0.0),
        );
        lines.push((at.0, at.1, size, anchor, 0));
    }
    for child in node.children() {
        if child.is_element() {
            written(child, size, anchor, lines);
        } else if let (Some(text), Some(line)) = (child.text(), lines.last_mut()) {
            line.4 += text.trim().chars().count();
        }
    }
}

/// The layer's name in DXF exports: layer 0 of a drawing has the cuts' colour.
pub(crate) fn dxf_layer(layer: &str) -> &str {
    if layer == "0" { "ENGRAVE" } else { layer }
}

/// Each drawing chose its engraving colours without the others. If one meets a
/// cut colour of another drawing, or two DXF drawings gave one colour to different
/// layers, choose them again for all. The flags tell which artworks are from a DXF.
#[cfg(feature = "search")]
pub(crate) fn separate(options: &Options, artworks: &mut [(&mut PartArtwork, bool)]) {
    let cut: BTreeSet<String> = artworks
        .iter()
        .flat_map(|(a, _)| a.contour_colors.iter().cloned())
        .collect();
    let meets = |c: &str| clearance(c, &cut) < APART;
    let mut again = false;
    let mut layers = BTreeMap::<&'static str, String>::new();
    let mut drawn = Drawn::new();
    for (artwork, dxf) in artworks.iter() {
        for element in &artwork.elements {
            let (Some(color), Some(layer)) = (palette_color(element), &element.layer) else {
                continue;
            };
            let layer = layer.to_lowercase();
            again |= meets(color)
                || (*dxf && *layers.entry(color).or_insert_with(|| layer.clone()) != layer);
            if !meets(color) {
                drawn.entry(layer).or_insert_with(|| color.to_owned());
            }
        }
    }
    if !again {
        return;
    }
    for element in artworks.iter_mut().flat_map(|(a, _)| &mut a.elements) {
        let (Some(old), Some(layer)) = (palette_color(element), &element.layer) else {
            continue;
        };
        let new = color(options, layer, &cut, &drawn);
        // The paint comes before any text, whose quotes are escaped.
        let quoted = |c: &str| format!("\"{c}\"");
        element.svg = element.svg.replacen(&quoted(old), &quoted(new), 1);
    }
}

/// One line of DXF text, as an SVG `<text>` in its own frame (mm, Y down).
pub(super) struct Text {
    line: String,
    /// Capital height in mm.
    height: f64,
    anchor: &'static str,
    /// Baseline below the frame's origin, in mm.
    baseline: f64,
    /// That frame to the part's (mm, Y up).
    pub transform: Affine,
}

impl Text {
    pub fn start(&self) -> Point {
        self.transform.apply([0.0, self.baseline])
    }
    /// The line as strokes in a frame of their own, or its first character that
    /// the alphabet lacks.
    pub fn strokes(&self, color: &str) -> Result<(Affine, String), char> {
        let (path, width) = lettering::line(&self.line)?;
        let from = match self.anchor {
            "middle" => -width / 2.0,
            "end" => -width,
            _ => 0.0,
        };
        let scale = self.height / lettering::CAPITAL;
        let frame = Affine {
            m: [[scale, 0.0], [0.0, scale]],
            t: [0.0, self.baseline],
        };
        let svg = format!(
            "<path d=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{}\"/>",
            lettering::shifted(&path, from, 0.0),
            num((DRAWN_STROKE_MM / scale).max(1e-6)),
        );
        Ok((frame.then(self.transform), svg))
    }
    pub fn svg(&self, color: &str) -> String {
        format!(
            "<text x=\"0\" y=\"{}\" fill=\"{color}\" stroke=\"none\" font-family=\"Arial\" font-size=\"{}\" text-anchor=\"{}\">{}</text>",
            num(self.baseline),
            num(self.height / CAPITALS),
            self.anchor,
            escape(&self.line)
        )
    }
}

/// About the middle of the first of a text's lines and its capital height, in
/// drawing units. Without its font the length of the line is a guess.
pub(super) fn text_middle(e: &Entity, lines: &[String]) -> (Point, f64) {
    if let Ok(texts) = texts(e, &Affine::IDENTITY, 1.0)
        && let Some(first) = texts.first()
    {
        let half = 0.3 * first.height * first.line.chars().count() as f64;
        let across = match first.anchor {
            "middle" => 0.0,
            "end" => -half,
            _ => half,
        };
        let at = [across, first.baseline - first.height / 2.0];
        return (first.transform.apply(at), first.height);
    }
    // A paragraph with formatting that exports cannot repeat still has a place.
    let height = e.get(40).unwrap_or(0.0);
    let place = (e.get(71).unwrap_or(1.0) as i64).clamp(1, 9) - 1;
    let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
    let (sin, cos) = match (e.get(11), e.get(21)) {
        (Some(x), Some(y)) if e.kind == "MTEXT" => y.atan2(x),
        _ => e.get(50).unwrap_or(0.0).to_radians(),
    }
    .sin_cos();
    let x = 0.3 * height * longest as f64 * (1 - place % 3) as f64;
    let y = LINE * height * lines.len() as f64 / 2.0 * (place / 3 - 1) as f64;
    let at = [e.get(10).unwrap_or(0.0), e.get(20).unwrap_or(0.0)];
    let at = [at[0] + x * cos - y * sin, at[1] + x * sin + y * cos];
    (e.ocs().apply(at), height)
}

/// The lines of a TEXT or MTEXT entity, or why exports cannot repeat it.
/// `transform` takes entity units to mm, enlarging them `stretch` times.
pub(super) fn texts(
    e: &Entity,
    transform: &Affine,
    stretch: f64,
) -> Result<Vec<Text>, &'static str> {
    let paragraph = e.kind == "MTEXT";
    let height = e.get(40).unwrap_or(0.0);
    if !(height.is_finite() && height > 0.0) {
        return Err(UNREPEATABLE);
    }
    // A paragraph longer than one record loses the spaces at its joints.
    let raw = e.text(1).filter(|_| !paragraph || e.text(3).is_none());
    let lines = raw
        .and_then(|raw| characters(raw, paragraph))
        .ok_or(UNREPEATABLE)?;
    let code = |n: i32| e.get(n).unwrap_or(0.0) as i64;
    let mut at = [e.get(10).unwrap_or(0.0), e.get(20).unwrap_or(0.0)];
    let mut rotation = e.get(50).unwrap_or(0.0).to_radians();
    let mut m = [[1.0, 0.0], [0.0, -1.0]];
    let (across, first);
    if paragraph {
        // Attachment 1 to 9, by rows from the top left.
        let place = (code(71).clamp(1, 9) - 1) as usize;
        across = place % 3;
        let step = LINE * e.get(44).filter(|s| *s > 0.0).unwrap_or(1.0);
        let block = 1.0 + (lines.len() - 1) as f64 * step;
        first = 1.0
            - match place / 3 {
                0 => 0.0,
                1 => block / 2.0,
                _ => block + DESCENT,
            };
        if let (Some(x), Some(y)) = (e.get(11), e.get(21)) {
            rotation = y.atan2(x);
        }
        // The source program breaks a line at the box's width, by its own font.
        let width = e.get(41).unwrap_or(0.0);
        let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        if width > 0.0
            && longest as f64 * 0.7 * height > width
            && lines.iter().any(|l| l.contains(' '))
        {
            return Err(UNREPEATABLE);
        }
    } else {
        let (horizontal, vertical) = (code(72), code(73));
        across = match horizontal {
            1 | 4 => 1,
            2 => 2,
            _ => 0,
        };
        first = match vertical {
            _ if horizontal == 4 => 0.5,
            1 => -DESCENT,
            2 => 0.5,
            3 => 1.0,
            _ => 0.0,
        };
        // Any alignment but left on the baseline, aligned and fitted hangs
        // from the second point.
        if matches!(horizontal, 1 | 2 | 4) || (horizontal == 0 && vertical != 0) {
            at = [e.get(11).unwrap_or(at[0]), e.get(21).unwrap_or(at[1])];
        }
        let width = e.get(41).filter(|w| *w > 0.0).unwrap_or(1.0);
        let lean = e.get(51).unwrap_or(0.0).to_radians().tan();
        let sign = |bit: i64| if code(71) & bit != 0 { -1.0 } else { 1.0 };
        m = [[sign(2) * width, -sign(2) * lean], [0.0, -sign(4)]];
    }
    let (sin, cos) = rotation.sin_cos();
    let frame = Affine {
        m: m.map(|row| row.map(|v| v / stretch)),
        t: [0.0, 0.0],
    }
    .then(Affine {
        m: [[cos, -sin], [sin, cos]],
        t: at,
    })
    .then(if paragraph { Affine::IDENTITY } else { e.ocs() })
    .then(*transform);
    if frame.determinant() == 0.0
        || !frame
            .m
            .iter()
            .flatten()
            .chain(&frame.t)
            .all(|v| v.is_finite())
    {
        return Err(UNREPEATABLE);
    }
    let height = height * stretch;
    let step = LINE * e.get(44).filter(|s| paragraph && *s > 0.0).unwrap_or(1.0);
    Ok(lines
        .into_iter()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(i, line)| Text {
            line,
            height,
            anchor: ["start", "middle", "end"][across],
            baseline: height * (first + i as f64 * step),
            transform: frame,
        })
        .collect())
}

/// DXF text as plain lines; None when its formatting changes how it looks.
fn characters(raw: &str, paragraph: bool) -> Option<Vec<String>> {
    let mut lines = vec![String::new()];
    let mut rest = raw;
    while let Some(c) = rest.chars().next() {
        let line = lines.last_mut()?;
        rest = &rest[c.len_utf8()..];
        match c {
            '%' if rest.starts_with('%') => {
                let after = &rest[1..];
                let code = after.chars().next()?;
                let mut used = code.len_utf8();
                match code.to_ascii_lowercase() {
                    'd' => line.push('°'),
                    'p' => line.push('±'),
                    'c' => line.push('⌀'),
                    '%' => line.push('%'),
                    '0'..='9' => {
                        used = 3;
                        let c = char::from(after.get(..3)?.parse::<u8>().ok()?);
                        if c.is_control() {
                            return None;
                        }
                        line.push(c);
                    }
                    // Underline, overline and strikethrough.
                    _ => return None,
                }
                rest = &after[used..];
            }
            '^' => {
                // A control character: "^ " is the caret itself.
                let code = rest.chars().next()?;
                rest = &rest[code.len_utf8()..];
                match code {
                    ' ' => line.push('^'),
                    'I' => line.push(' '),
                    _ => return None,
                }
            }
            '\\' if rest.starts_with("U+") => {
                let hex = rest.get(2..6)?;
                line.push(char::from_u32(u32::from_str_radix(hex, 16).ok()?)?);
                rest = &rest[6..];
            }
            '\\' if paragraph => {
                let code = rest.chars().next()?;
                rest = &rest[code.len_utf8()..];
                match code {
                    'P' => lines.push(String::new()),
                    '~' => line.push(' '),
                    '\\' | '{' | '}' => line.push(code),
                    // Font, colour and paragraph settings end with a semicolon.
                    'f' | 'F' | 'C' | 'c' | 'p' => rest = &rest[rest.find(';')? + 1..],
                    _ => return None,
                }
            }
            '{' | '}' if paragraph => {}
            c if c.is_control() => {}
            c => line.push(c),
        }
    }
    Some(lines)
}

/// A kept element as a DXF draws it, in the part's frame (mm, Y up).
pub(crate) enum Mark {
    Lines(Vec<Contour>),
    Text {
        line: String,
        at: Point,
        height: f64,
        /// 0 left, 1 centre, 2 right.
        across: u8,
        /// Along the text and up its letters, per mm of its own frame.
        axes: [Point; 2],
    },
}

/// How a DXF writes text: its height, rotation, width factor and slant (angles
/// in degrees), and whether it runs backward.
pub(crate) fn text_shape(height: f64, [along, up]: [Point; 2]) -> (f64, f64, f64, f64, bool) {
    let det = along[0] * up[1] - along[1] * up[0];
    let length = along[0].hypot(along[1]);
    let tall = det.abs() / length;
    let lean = (along[0] * up[0] + along[1] * up[1]) / length / tall;
    let side = det.signum();
    (
        height * tall,
        (side * along[1])
            .atan2(side * along[0])
            .to_degrees()
            .rem_euclid(360.0),
        length / tall,
        lean.atan().to_degrees(),
        side < 0.0,
    )
}

/// The layer an element has in DXF exports, and its shape there.
pub(crate) struct Engraved {
    pub layer: String,
    pub mark: Mark,
}

/// A circle or ellipse in one piece: SVG paths need two arcs or more for it, and
/// a drilling cycle looks for DXF circles.
pub(crate) fn whole(contour: Contour) -> Contour {
    let mut from = contour.start;
    let mut arcs = vec![];
    for segment in &contour.segments {
        let to = segment.end();
        match segment {
            Segment::Arc { .. } => arcs.push(segment),
            // The line that closes a path which already is.
            Segment::Line { .. } if (to[0] - from[0]).hypot(to[1] - from[1]) < 1e-6 => {}
            _ => return contour,
        }
        from = to;
    }
    let Some(Segment::Arc {
        center,
        radii,
        rotation,
        start,
        sweep: first,
    }) = arcs.first()
    else {
        return contour;
    };
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * radii[0].max(radii[1]).max(1.0);
    let mut turned = 0.0;
    for arc in &arcs {
        let Segment::Arc {
            center: c,
            radii: r,
            rotation: turn,
            sweep,
            ..
        } = arc
        else {
            return contour;
        };
        let same = std::iter::zip(
            [c[0], c[1], r[0], r[1]],
            [center[0], center[1], radii[0], radii[1]],
        )
        .all(|(a, b)| near(a, b));
        if !same || (turn - rotation).abs() > 1e-9 || sweep.signum() != first.signum() {
            return contour;
        }
        turned += sweep;
    }
    if (turned.abs() - std::f64::consts::TAU).abs() > 1e-6 {
        return contour;
    }
    Contour {
        start: contour.start,
        segments: vec![Segment::Arc {
            center: *center,
            radii: *radii,
            rotation: *rotation,
            start: *start,
            sweep: std::f64::consts::TAU.copysign(*first),
        }],
    }
}

/// An element of a part's mirror image, whose frame `mirror` makes from the
/// part's. Lettering keeps its place and stays readable.
#[cfg(feature = "search")]
pub(crate) fn mirrored(
    element: &ArtworkElement,
    mirror: &Affine,
) -> Result<ArtworkElement, String> {
    let [a, b, c, d, e, f] = element.transform;
    let transform = Affine {
        m: [[a, c], [b, d]],
        t: [e, f],
    };
    let across = |x: f64| Affine {
        m: [[-1.0, 0.0], [0.0, 1.0]],
        t: [2.0 * x, 0.0],
    };
    let mut svg = element.svg.clone();
    let mut transform = transform;
    let doc = roxmltree::Document::parse(&element.svg).map_err(|e| e.to_string())?;
    let node = doc.root_element();
    if element.lettering {
        let source = Origin::dxf("", "path");
        let pieces =
            svg_path(node.attribute("d").unwrap_or(""), &source).map_err(|e| e.to_string())?;
        let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
        for piece in &pieces {
            let mut points = vec![piece.start];
            let mut from = piece.start;
            for segment in &piece.segments {
                segment
                    .flatten(from, 0.01, &mut points)
                    .map_err(|e| e.to_string())?;
                from = segment.end();
            }
            for p in points {
                (low, high) = (low.min(p[0]), high.max(p[0]));
            }
        }
        if low <= high {
            transform = across((low + high) / 2.0).then(transform);
        }
    } else if element.svg.contains("<text") {
        if element.layer.is_none() || node.tag_name().name() != "text" {
            return Err("its text would be reversed; engrave it (\"text\" in engrave_layers) or convert it to paths".into());
        }
        let x = node
            .attribute("x")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0.0);
        transform = across(x).then(transform);
        // What ran to the right of its point now ends there.
        let anchor = node.attribute("text-anchor").unwrap_or("start");
        let turned = match anchor {
            "middle" => "middle",
            "end" => "start",
            _ => "end",
        };
        svg = if node.attribute("text-anchor").is_some() {
            svg.replacen(
                &format!("text-anchor=\"{anchor}\""),
                &format!("text-anchor=\"{turned}\""),
                1,
            )
        } else {
            svg.replacen("<text", &format!("<text text-anchor=\"{turned}\""), 1)
        };
    }
    let t = transform.then(*mirror);
    Ok(ArtworkElement {
        svg,
        transform: [t.m[0][0], t.m[1][0], t.m[0][1], t.m[1][1], t.t[0], t.t[1]],
        layer: element.layer.clone(),
        lettering: element.lettering,
    })
}

/// How DXF exports write an element, or None when it stays out of them.
pub(crate) fn mark(element: &ArtworkElement) -> Result<Option<Engraved>, String> {
    let Some(layer) = &element.layer else {
        return Ok(None);
    };
    check_layer(layer)?;
    let unusable = || "an element on an engraving layer must be a path or one plain line of text";
    let [a, b, c, d, e, f] = element.transform;
    let transform = Affine {
        m: [[a, c], [b, d]],
        t: [e, f],
    };
    if transform.determinant() == 0.0 {
        return Err(unusable().into());
    }
    let doc = roxmltree::Document::parse(&element.svg).map_err(|_| unusable())?;
    let node = doc.root_element();
    let mark = match node.tag_name().name() {
        "path" => {
            let source = Origin::dxf(layer, "path");
            let pieces = svg_path(node.attribute("d").ok_or_else(unusable)?, &source)
                .map_err(|_| unusable())?;
            Mark::Lines(
                pieces
                    .into_iter()
                    .map(|p| {
                        whole(Contour {
                            start: p.start,
                            segments: p.segments,
                        })
                        .transformed(&transform)
                    })
                    .collect(),
            )
        }
        "text" if node.children().all(|n| n.is_text()) => {
            let number = |key, default: Option<f64>| {
                node.attribute(key)
                    .map_or(default, |v| v.parse().ok())
                    .filter(|v: &f64| v.is_finite())
                    .ok_or_else(unusable)
            };
            let size = number("font-size", None)?;
            if size <= 0.0 {
                return Err(unusable().into());
            }
            let m = transform.m;
            Mark::Text {
                line: node.text().unwrap_or("").to_owned(),
                at: transform.apply([number("x", Some(0.0))?, number("y", Some(0.0))?]),
                height: size * CAPITALS,
                across: match node.attribute("text-anchor") {
                    Some("middle") => 1,
                    Some("end") => 2,
                    _ => 0,
                },
                axes: [[m[0][0], m[1][0]], [-m[0][1], -m[1][1]]],
            }
        }
        _ => return Err(unusable().into()),
    };
    Ok(Some(Engraved {
        layer: dxf_layer(layer).to_owned(),
        mark,
    }))
}

/// Characters as a DXF TEXT writes them. A line break in a library's text would
/// end the record and start another.
pub(crate) fn dxf_characters(line: &str) -> String {
    line.replace(
        |c: char| c.is_control() || "\u{2028}\u{2029}".contains(c),
        " ",
    )
    .replace("%%", "%%%%%%")
    .replace('^', "^ ")
}
