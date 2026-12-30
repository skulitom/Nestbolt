//! Part names from a drawing: the text on a part, or the one beside it. In an
//! SVG, the name of the outline or of a group around it.
use std::collections::HashMap;

use super::ImportedPart;

/// A line of text with the rectangle that it fills, in mm.
#[derive(Clone, Debug)]
pub(super) struct Label {
    pub text: String,
    /// Capital height.
    pub height: f64,
    pub bounds: [f64; 4],
}

/// Whether a text can name a part: it has a word in it, unlike a dimension
/// ("300", "R12", "18 mm", "2x M6") or a single mark.
fn is_name(text: &str) -> bool {
    const UNITS: [&str; 14] = [
        "mm", "cm", "in", "inch", "deg", "x", "r", "d", "m", "dia", "rad", "typ", "ref", "thk",
    ];
    text.chars().count() <= 60
        && text
            .split(|c: char| !c.is_alphabetic())
            .any(|word| word.chars().count() > 1 && !UNITS.contains(&word.to_lowercase().as_str()))
}

/// How far apart two rectangles are; 0 when they touch or overlap.
fn gap(a: &[f64; 4], b: &[f64; 4]) -> f64 {
    let along = |k: usize| (a[k] - b[k + 2]).max(b[k] - a[k + 2]).max(0.0);
    along(0).hypot(along(1))
}

/// Give each part the text that lies on it, the largest first, or else the
/// closest one beside it, at most three times its height away. A text about as
/// close to another part names neither.
pub(super) fn name(parts: &mut [ImportedPart], labels: &[Label]) {
    // Hundreds of parts under thousands of notes is a plan, not a cutting drawing.
    if parts.len().saturating_mul(labels.len()) > 5_000_000 {
        return;
    }
    let mut on = vec![None::<&Label>; parts.len()];
    let mut beside = vec![None::<(f64, &Label)>; parts.len()];
    for label in labels.iter().filter(|l| is_name(&l.text)) {
        let [x0, y0, x1, y1] = label.bounds;
        let centre = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
        let under = (0..parts.len())
            .filter(|&i| {
                let b = parts[i].bounds;
                (b[0]..=b[2]).contains(&centre[0])
                    && (b[1]..=b[3]).contains(&centre[1])
                    && crate::curves::contains(&parts[i].polygon.outer, centre)
            })
            .min_by(|&i, &j| parts[i].area.total_cmp(&parts[j].area));
        if let Some(i) = under {
            // The first of equal lines is the name, and the others say more about it.
            let larger = |old: &Label| {
                label.height > old.height * 1.01
                    || (label.height > old.height * 0.99 && y0 > old.bounds[1])
            };
            if on[i].is_none_or(larger) {
                on[i] = Some(label);
            }
            continue;
        }
        let mut near: Vec<_> = (parts.iter().enumerate())
            .map(|(i, p)| (gap(&label.bounds, &p.bounds), i))
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let Some(&(distance, i)) = near.first() else {
            return;
        };
        let clear = near.get(1).is_none_or(|n| n.0 > 1.5 * distance.max(0.1));
        if clear
            && distance <= 3.0 * label.height
            && beside[i].is_none_or(|(old, _)| distance < old)
        {
            beside[i] = Some((distance, label));
        }
    }
    for (part, (on, beside)) in parts.iter_mut().zip(on.into_iter().zip(beside)) {
        part.label = on
            .or(beside.map(|(_, label)| label))
            .map(|l| l.text.split_whitespace().collect::<Vec<_>>().join(" "));
    }
}

/// An id as it was typed: Illustrator and CorelDRAW write a character that an id
/// cannot have by its number, `side_x5F_left`, `R_xFC_ckwand`, `Layer_x0020_1`.
fn typed(id: &str) -> String {
    let mut parts = id.split("_x");
    let mut text = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let coded = part.split_once('_').and_then(|(code, rest)| {
            let number = u32::from_str_radix(code, 16).ok()?;
            let c = char::from_u32(number)
                .filter(|c| (2..=5).contains(&code.len()) && !c.is_control())?;
            // An id can have these, so nobody writes them so: plate_x41_b.
            (!c.is_ascii_alphanumeric()).then_some((c, rest))
        });
        match coded {
            Some((c, rest)) => {
                text.push(c);
                text.push_str(rest);
            }
            None => {
                text.push_str("_x");
                text.push_str(part);
            }
        }
    }
    text
}

fn single_spaced(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a person gave this name to a shape, a group or a layer, and for a
/// part: not "path101", "Layer 1 copy", "Ebene_2", "CUT" or "12 mm".
fn is_given(name: &str) -> bool {
    const OTHER: &str = " a artboard artwork background body calque camada capa circle clip clone combined \
        component compound contour copy curve curves cut cutout cutouts cuts cutting design drawing ebene \
        ellipse engrave engraving feature g graphic group groupe grupo gruppe hole holes image inner inside interior internal \
        isolation laag lager laser layer line lines livello mode object outer outline outlines oval page path pfad polygon \
        polyline profile profiles rechteck rect rectangle root rounded shape sheet sketch spline stroke subtract svg \
        svggroup svgid svgjsg symbol text through trace tracé tspan union use vector vrstva warstwa xmlid \
        zeichenfläche слой グループ レイヤー 图层 圖層 레이어 cm in mm ";
    let numbered = name.contains(|c: char| c.is_ascii_digit());
    let name = name.to_lowercase();
    let mut words = name
        .split(|c: char| c.is_ascii_digit() || c.is_whitespace() || "-_.:#()<>".contains(c))
        .filter(|word| !word.is_empty());
    is_name(&name)
        // Figma counts its frames; "frame" alone is a part.
        && !words.all(|word| OTHER.contains(&format!(" {word} ")) || (numbered && word == "frame"))
}

/// The names in an SVG drawing, for its parts.
#[derive(Default)]
pub(super) struct SvgNames {
    /// Each group that was entered: the one around it, and the name that a
    /// person gave it.
    groups: Vec<(Option<usize>, Option<String>)>,
    /// Outlines by the source of their part. One that is drawn again with
    /// `<use>` is here more than once.
    outlines: HashMap<String, Vec<SvgOutline>>,
}

struct SvgOutline {
    label: Option<String>,
    /// Its own id is a name already, which the source of the part shows.
    named: bool,
    group: Option<usize>,
}

/// A name that a person gave, with single spaces.
fn chosen(name: &str) -> Option<String> {
    is_given(name).then(|| single_spaced(name))
}

/// The name in an id, for a group or an outline that a person named.
fn chosen_id(node: roxmltree::Node) -> Option<String> {
    chosen(&typed(node.attribute("id")?))
}

fn inkscape_label<'a>(node: roxmltree::Node<'a, '_>) -> Option<&'a str> {
    node.attribute(("http://www.inkscape.org/namespaces/inkscape", "label"))
}

impl SvgNames {
    /// Enters a group, or a `<use>` of an element.
    pub fn enter(&mut self, around: Option<usize>, node: roxmltree::Node) -> Option<usize> {
        let name = inkscape_label(node)
            .and_then(chosen)
            .or_else(|| chosen_id(node));
        self.groups.push((around, name));
        Some(self.groups.len() - 1)
    }

    pub fn outline(&mut self, source: &str, node: roxmltree::Node, group: Option<usize>) {
        let outline = SvgOutline {
            // Inkscape labels layers by itself, but never a shape.
            label: inkscape_label(node)
                .map(single_spaced)
                .filter(|l| l.contains(char::is_alphanumeric) && l.chars().count() <= 60),
            named: chosen_id(node).is_some(),
            group,
        };
        self.outlines
            .entry(source.to_owned())
            .or_default()
            .push(outline);
    }

    /// Give each part the label of its outline, or else the name of the closest
    /// named group that holds no other part. An id of its own needs no label.
    pub fn name(&self, parts: &mut [ImportedPart]) {
        let mut held = vec![0_usize; self.groups.len()];
        for part in parts.iter() {
            // Which of several drawings of one element this part is, is not known.
            for outline in self.outlines.get(&part.source).into_iter().flatten() {
                let mut group = outline.group;
                while let Some(g) = group {
                    held[g] += 1;
                    group = self.groups[g].0;
                }
            }
        }
        for part in parts {
            let Some([outline]) = self.outlines.get(&part.source).map(Vec::as_slice) else {
                continue;
            };
            part.label = outline.label.clone();
            let mut group = outline.group.filter(|_| !outline.named);
            while let (None, Some(g)) = (&part.label, group) {
                if held[g] > 1 {
                    break;
                }
                part.label = self.groups[g].1.clone();
                group = self.groups[g].0;
            }
        }
    }
}
