//! What a drawing calls its parts. Programs number the shapes that nobody named,
//! as in `path1007`, `Layer 1` or `*U12`; such a name tells a person nothing, so
//! it does not count as one.
use roxmltree::Node;

use super::bounds_tree::{BoundsTree, Entry};
use super::{ImportedPart, Point};
use crate::curves::{contains, contains_reach};

/// Words of the names that programs give by themselves, and of layers for a tool
/// rather than for a part. A name of nothing but these, digits and marks says
/// nothing. A word that people use for parts, such as frame or body, is not here.
#[rustfmt::skip]
const GENERIC: &[&str] = &[
    // SVG elements, and what editors and converters call theirs.
    "path", "paths", "rect", "rectangle", "circle", "ellipse", "polygon", "polyline", "line", "lines", "g", "group",
    "groups", "use", "svg", "text", "image", "layer", "layers", "shape", "shapes", "object", "objects", "curve",
    "curves", "compound", "compoundpath", "clip", "clippath", "symbol", "copy", "id", "svgid", "xmlid", "svgjs",
    "vector", "artboard", "page", "document", "drawing", "element", "elements", "entity", "arc", "spline",
    "lwpolyline", "surface", "background", "selection", "default", "unnamed", "untitled", "sketch",
    // The same in German, French, Spanish, Italian and Dutch.
    "pfad", "rechteck", "kreis", "gruppe", "kurve", "objekt", "form", "tracé", "groupe", "cercle", "trazado",
    "rectángulo", "elipse", "grupo", "tracciato", "rettangolo", "ellisse", "gruppo", "rechthoek", "ellips", "groep",
    // Inkscape's first layer, in the languages it speaks.
    "ebene", "calque", "capa", "livello", "camada", "laag", "lager", "lag", "warstwa", "vrstva", "réteg", "strat",
    "katman", "taso", "слой",
    // What a layer is for.
    "cut", "cuts", "cutting", "outline", "outlines", "profile", "profiles", "contour", "contours", "hole", "holes",
    "engrave", "engraving", "etch", "score", "bend", "bends", "extent", "extents", "construction", "geometry",
    "defpoints", "visible", "hidden",
];

/// The words of a name in lower case, without its digits and marks.
fn words(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether a person gave this name, rather than the program that drew the shape.
pub(crate) fn given(name: &str) -> bool {
    let name = name.trim();
    // Blocks that AutoCAD makes for itself, or when something is pasted.
    if name.starts_with('*') || name.starts_with("A$C") {
        return false;
    }
    let words = words(name);
    if words.is_empty() {
        // A part number such as 4711, but not layer 0.
        return name.chars().filter(char::is_ascii_digit).count() >= 3;
    }
    !words.iter().all(|w| GENERIC.contains(&w.as_str()))
}

/// An element's id as a person would read it, if a person chose it. An id has no
/// spaces and few marks: Illustrator and CorelDRAW write those as `_x20_`.
pub(crate) fn given_id(id: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = id;
    while let Some(at) = rest.find("_x") {
        let code = rest[at + 2..].split_once('_').filter(|(code, _)| {
            (2..=5).contains(&code.len()) && code.chars().all(|c| c.is_ascii_hexdigit())
        });
        let c = code.and_then(|(code, _)| char::from_u32(u32::from_str_radix(code, 16).ok()?));
        match (code, c.filter(|c| !c.is_control())) {
            (Some((_, after)), Some(c)) => {
                out.push_str(&rest[..at]);
                out.push(c);
                rest = after;
            }
            _ => {
                out.push_str(&rest[..at + 2]);
                rest = &rest[at + 2..];
            }
        }
    }
    out.push_str(rest);
    let name = tidy(&out);
    (given(&name) && !handle(&name)).then_some(name)
}

/// Whether an id is a number in hexadecimal, as CAD programs give their entities.
fn handle(id: &str) -> bool {
    let id: String = id.chars().filter(|c| !"-_{}".contains(*c)).collect();
    let turns = id
        .as_bytes()
        .windows(2)
        .filter(|w| w[0].is_ascii_digit() != w[1].is_ascii_digit())
        .count();
    id.chars().all(|c| c.is_ascii_hexdigit()) && turns > 1
}

/// One line without control characters and doubled spaces.
pub(crate) fn tidy(name: &str) -> String {
    let words: Vec<_> = name
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect();
    words.join(" ")
}

/// Whether a text on a part is its name, and not a size or a note to the shop.
fn names_a_part(text: &str) -> bool {
    const SIZES: [&str; 21] = [
        "r", "m", "x", "ø", "mm", "cm", "in", "inch", "dia", "typ", "thk", "thick", "qty", "pcs",
        "pc", "stk", "scale", "kg", "deg", "no", "nr",
    ];
    let words = words(text);
    text.chars().count() <= 40 && words.iter().any(|w| !SIZES.contains(&w.as_str())) && given(text)
}

/// The names of an SVG element: the label its editor shows, its title, or its id.
pub(super) fn svg(node: Node) -> Option<String> {
    const INKSCAPE: &str = "http://www.inkscape.org/namespaces/inkscape";
    let title = || {
        let title = node.children().find(|n| n.has_tag_name("title"));
        title.and_then(|t| t.text())
    };
    let labels = [
        node.attribute((INKSCAPE, "label")),
        node.attribute("data-name"),
        node.attribute(("http://www.serif.com/", "id")),
        title(),
    ];
    (labels.into_iter().flatten())
        .map(tidy)
        .find(|name| given(name))
        .or_else(|| node.attribute("id").and_then(given_id))
}

/// The first line of an SVG text. Its lines are `tspan`s with a place of their own.
pub(super) fn svg_line(node: Node) -> String {
    let mut line = String::new();
    for child in node.children() {
        let placed = child.is_element()
            && ["x", "y", "dy"]
                .iter()
                .any(|key| child.attribute(*key).is_some());
        if placed && !line.trim().is_empty() {
            break;
        }
        for text in child.descendants().filter(Node::is_text) {
            line.push_str(text.text().unwrap_or(""));
        }
    }
    tidy(&line)
}

/// The lines of a DXF text without their formatting.
pub(super) fn dxf_lines(raw: &str, paragraph: bool) -> Vec<String> {
    let mut lines = vec![String::new()];
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        let line = lines.last_mut().expect("there is always a line");
        match c {
            '%' if chars.peek() == Some(&'%') => {
                chars.next();
                match chars.next().map(|c| c.to_ascii_lowercase()) {
                    Some('d') => line.push('°'),
                    Some('p') => line.push('±'),
                    Some('c') => line.push('⌀'),
                    Some('%') => line.push('%'),
                    // Underlined and the like, or a character by its number.
                    Some('0'..='9') => {
                        chars.next();
                        chars.next();
                    }
                    _ => {}
                }
            }
            '\\' if chars.peek() == Some(&'U') => {
                let code: String = chars.by_ref().skip(2).take(4).collect();
                line.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
            }
            '\\' if paragraph => match chars.next() {
                Some('P' | 'X') => lines.push(String::new()),
                Some('~') => line.push(' '),
                Some(c @ ('\\' | '{' | '}')) => line.push(c),
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k') | None => {}
                // Fonts, heights, colours and stacked fractions end with a semicolon.
                Some(_) => while chars.next().is_some_and(|c| c != ';') {},
            },
            '{' | '}' if paragraph => {}
            c => line.push(c),
        }
    }
    lines.iter().map(|l| tidy(l)).collect()
}

/// The named element, group or block that a shape is in, if any.
pub(super) type Scope = Option<usize>;

/// A text of the drawing: about its middle, and its height.
struct Note {
    text: String,
    at: Point,
    height: f64,
}

/// What a drawing says that could name its parts, gathered while it is read.
#[derive(Default)]
pub(super) struct Names {
    /// Each with the one around it.
    scopes: Vec<(String, Scope)>,
    notes: Vec<Note>,
}

impl Names {
    /// Go into an element, group or block; one without a name changes nothing.
    pub fn enter(&mut self, around: Scope, name: Option<String>) -> Scope {
        let Some(name) = name else { return around };
        self.scopes.push((name, around));
        Some(self.scopes.len() - 1)
    }

    /// A text that may be the name of the part it is on: the first of its lines
    /// that can be.
    pub fn note(&mut self, lines: &[String], at: Point, height: f64) {
        if let Some(text) = lines.iter().find(|l| names_a_part(l))
            && at.iter().all(|v| v.is_finite())
            && height.is_finite()
        {
            self.notes.push(Note {
                text: text.clone(),
                at,
                height,
            });
        }
    }

    /// Name the parts: after the nearest element, group or block that has only this
    /// one, or the largest text on it, or its layer if each part has its own. A part
    /// whose `source` already says it needs none.
    pub fn give(&self, parts: &mut [ImportedPart], dxf: bool) {
        let around = |scope: Scope| {
            std::iter::successors(scope, |&s| self.scopes[s].1).map(|s| (s, &self.scopes[s].0))
        };
        let mut holds = vec![0_usize; self.scopes.len()];
        for part in parts.iter() {
            for (s, _) in around(part.scope) {
                holds[s] += 1;
            }
        }
        let mut names: Vec<Option<String>> = (parts.iter())
            .map(|p| {
                let mut own = around(p.scope).filter(|(s, _)| holds[*s] == 1);
                own.next().map(|(_, name)| name.clone())
            })
            .collect();
        if !self.notes.is_empty() && names.iter().any(Option::is_none) {
            let entries: Vec<_> = (parts.iter().enumerate())
                .map(|(index, p)| Entry {
                    index,
                    bounds: contains_reach(p.bounds),
                    key: p.area,
                })
                .collect();
            let tree = BoundsTree::new(&entries);
            let mut best: Vec<Option<&Note>> = vec![None; parts.len()];
            for note in &self.notes {
                let on = tree.first_holding(note.at, f64::NEG_INFINITY, |i| {
                    let p = &parts[i].polygon;
                    contains(&p.outer, note.at) && !p.holes.iter().any(|h| contains(h, note.at))
                });
                let Some(best) = on.map(|i| &mut best[i]) else {
                    continue;
                };
                // The largest, and of several alike the top one.
                if best.is_none_or(|b| {
                    note.height > 1.05 * b.height
                        || (note.height > 0.95 * b.height && note.at[1] > b.at[1])
                }) {
                    *best = Some(note);
                }
            }
            for (name, note) in names.iter_mut().zip(best) {
                if name.is_none() {
                    *name = note.map(|n| n.text.clone());
                }
            }
        }
        if dxf && parts.len() > 1 {
            let layer = |p: &ImportedPart| p.source.rsplit_once(':').map(|s| s.0.to_owned());
            let mut seen = std::collections::HashSet::new();
            if parts.iter().all(|p| seen.insert(layer(p))) {
                for (name, part) in names.iter_mut().zip(&*parts) {
                    if name.is_none() {
                        *name = layer(part).map(|l| tidy(&l)).filter(|l| given(l));
                    }
                }
            }
        }
        for (part, name) in parts.iter_mut().zip(names) {
            part.name = name.filter(|n| dxf || given_id(&part.source).as_ref() != Some(n));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_a_program_gave_is_none() {
        for name in [
            "",
            " ",
            "0",
            "12",
            "path1007",
            "rect9119",
            "g3",
            "Layer 1",
            "Ebene 2",
            "Слой 1",
            "Group 5",
            "polygon-3",
            "SVGID_1_",
            "XMLID_12_",
            "Compound Path",
            "Rechteck 5",
            "*U12",
            "*Model_Space",
            "A$C5D2B1F4A",
            "Defpoints",
            "CUT",
            "cut_line",
            "Ellipse 4 copy",
        ] {
            assert!(!given(name), "{name}");
        }
        for name in [
            "Front",
            "gear-1",
            "BR-101",
            "4711",
            "A",
            "A1",
            "Side panel 2",
            "Boden",
            "Рама",
            "底板",
            "letter-N-80mm",
            "Part 3",
            "Layer cake stand",
            "Cutting board",
            "frame",
            "insert",
        ] {
            assert!(given(name), "{name}");
        }
    }

    #[test]
    fn an_id_reads_as_it_was_typed_and_a_handle_is_none() {
        assert_eq!(given_id("Base_x0020_side").unwrap(), "Base side");
        assert_eq!(
            given_id("Drawer_x5F_front_x2D_2").unwrap(),
            "Drawer_front-2"
        );
        assert_eq!(given_id("box_xy_z").unwrap(), "box_xy_z");
        for id in [
            "2F3",
            "1C4D",
            "3f2504e0-4f89-11d3-9a0c-0305e82c3301",
            "path3-7-1",
        ] {
            assert_eq!(given_id(id), None, "{id}");
        }
        assert_eq!(given_id("B2").unwrap(), "B2");
    }

    #[test]
    fn a_size_or_a_note_on_a_part_does_not_name_it() {
        for text in [
            "720 x 560",
            "R12",
            "4x M6",
            "3 mm",
            "Ø8",
            "2 pcs",
            "",
            "120°",
        ] {
            assert!(!names_a_part(text), "{text}");
        }
        for text in ["Base side", "FRONT", "A1", "Tür links"] {
            assert!(names_a_part(text), "{text}");
        }
    }

    /// The name of each part of a drawing, from its bottom left one on.
    fn svg_names(shapes: &str) -> Vec<Option<String>> {
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="300mm" height="100mm" viewBox="0 0 300 100"><title>All of it</title><g fill="none" stroke="#000">{shapes}</g></svg>"##
        );
        let import = super::super::import_svg(&svg, &Default::default()).unwrap();
        import.parts.into_iter().map(|p| p.name).collect()
    }

    fn dxf_names(blocks: &str, entities: &str) -> Vec<Option<String>> {
        let pairs = |text: &str| text.replace('|', "\n");
        let dxf = format!(
            "0\nSECTION\n2\nBLOCKS\n{}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n",
            pairs(blocks),
            pairs(entities)
        );
        let import = super::super::import_dxf(&dxf, &Default::default()).unwrap();
        import.parts.into_iter().map(|p| p.name).collect()
    }

    fn some(names: &[&str]) -> Vec<Option<String>> {
        let name = |n: &&str| Some((*n).to_owned()).filter(|n| !n.is_empty());
        names.iter().map(name).collect()
    }

    #[test]
    fn an_svg_part_has_its_label_or_that_of_a_group_of_its_own() {
        // The label comes before the id, and the id is already the part's source.
        let shapes = r#"<g id="g1" inkscape:label="Layer 1" inkscape:groupmode="layer">
            <path id="path1" inkscape:label="Front  panel" d="M 0 0 H 20 V 20 H 0 Z"/>
            <rect id="gear-1" x="30" width="20" height="20"/>
            <rect id="rect3" x="60" width="20" height="20"><title>Lid</title></rect>
            <g inkscape:label="Pocket"><rect id="rect4" x="90" width="20" height="20"/><circle cx="100" cy="10" r="3"/></g>
            <g id="sides"><rect id="rect5" x="120" width="20" height="20"/><rect id="rect6" x="150" width="20" height="20"/></g>
            </g>"#;
        assert_eq!(
            svg_names(shapes),
            some(&["Front panel", "", "Lid", "Pocket", "", ""])
        );
    }

    #[test]
    fn a_text_on_a_part_names_it() {
        let shapes = r#"<rect width="80" height="40"/><rect x="100" width="80" height="40"/><rect x="200" width="80" height="40"/>
            <text x="10" y="20" font-size="6"><tspan x="10" y="20">FRONT</tspan><tspan x="10" dy="8">cut 1</tspan></text>
            <text x="105" y="10" font-size="4">80 x 40</text><text x="105" y="20" font-size="4">Base side</text>
            <text x="105" y="30" font-size="3">Sand this face</text>
            <text x="200" y="60" font-size="6">Not on a part</text>"#;
        assert_eq!(svg_names(shapes), some(&["FRONT", "Base side", ""]));
        // Centred on a narrow part, a text starts beside it.
        let part = |x: i32| {
            format!(
                "0|LWPOLYLINE|8|0|90|4|70|1|10|{x}|20|0|10|{0}|20|0|10|{0}|20|300|10|{x}|20|300|",
                x + 40
            )
        };
        let text = |x: i32, text: &str| {
            format!(
                "0|TEXT|8|0|10|{0}|20|100|40|10|1|{text}|72|1|11|{0}|21|100|",
                x + 20
            )
        };
        let mtext =
            r"0|MTEXT|8|0|10|205|20|290|40|5|41|30|71|1|1|{\H1.4x;Shelf} for the left\P40 x 300|";
        let entities = [
            part(0),
            part(100),
            part(200),
            text(0, "Divider"),
            text(100, "40x300"),
            mtext.into(),
        ]
        .concat();
        assert_eq!(
            dxf_names("", &entities),
            some(&["Divider", "", "Shelf for the left"])
        );
    }

    #[test]
    fn a_dxf_part_has_the_name_of_its_block_or_of_its_own_layer() {
        let square = |layer: &str, x: i32| {
            format!(
                "0|LWPOLYLINE|8|{layer}|90|4|70|1|10|{x}|20|0|10|{0}|20|0|10|{0}|20|50|10|{x}|20|50|",
                x + 50
            )
        };
        let block =
            |name: &str, body: String| format!("0|BLOCK|2|{name}|10|0|20|0|{body}0|ENDBLK|");
        let insert = |name: &str, x: i32| format!("0|INSERT|8|0|2|{name}|10|{x}|20|0|");
        let blocks = [
            block("DOOR_1", square("0", 0)),
            block("*U4", square("0", 0)),
            block("PAIR", square("0", 0) + &square("0", 60)),
        ]
        .concat();
        let entities = [insert("DOOR_1", 0), insert("*U4", 100), insert("PAIR", 200)].concat();
        assert_eq!(dxf_names(&blocks, &entities), some(&["DOOR_1", "", "", ""]));
        let layers = square("Door", 0) + &square("0", 100) + &square("Side panel", 200);
        assert_eq!(dxf_names("", &layers), some(&["Door", "", "Side panel"]));
        // A layer with several parts is for a tool or a material.
        let shared = layers + &square("Door", 300);
        assert_eq!(dxf_names("", &shared), some(&["", "", "", ""]));
    }

    #[test]
    fn dxf_text_loses_its_formatting_but_no_letters() {
        assert_eq!(
            dxf_lines(r"{\fArial|b0;\H2.5x;Base side}\P\C1;720 x 560", true),
            ["Base side", "720 x 560"]
        );
        assert_eq!(
            dxf_lines(r"T\U+00FCr %%uunten%%u 45%%d", false),
            ["Tür unten 45°"]
        );
        assert_eq!(dxf_lines(r"C:\parts", false), [r"C:\parts"]);
    }
}
