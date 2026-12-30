//! Part names from a drawing: the text on a part, or the one beside it. In an
//! SVG, the name of the outline or of a group around it.
use std::collections::HashMap;

use super::{
    ImportedPart,
    selection::{cut_name, hole_name, ignored_layer},
};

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

/// What programs call a shape, a group or a layer that nobody named, with a
/// number behind it or none: "path101", "Layer 1", "Ebene_2".
fn is_given(name: &str) -> bool {
    const MADE: &str = " a artboard artwork background body calque camada capa circle clone component contour curve \
        curves design drawing ebene ellipse feature g graphic group groupe grupo gruppe image laag lager layer line \
        livello object page path pfad polygon polyline rect rectangle root shape sheet sketch spline subtract svg \
        symbol trace tracé union use vector warstwa слой 图层 圖層 レイヤー 레이어 ";
    // CorelDRAW writes a space in an id as _x0020_.
    let words = name.to_lowercase().replace("_x0020_", " ");
    let mut words = words
        .split(|c: char| c.is_ascii_digit() || c.is_whitespace() || "-_.:#()".contains(c))
        .filter(|word| !word.is_empty());
    is_name(name)
        && !words.all(|word| MADE.contains(&format!(" {word} ")))
        && !(cut_name(name) || hole_name(name) || ignored_layer(name))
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
    is_given(name).then(|| name.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn inkscape_label(node: roxmltree::Node) -> Option<String> {
    chosen(node.attribute(("http://www.inkscape.org/namespaces/inkscape", "label"))?)
}

impl SvgNames {
    /// Enters a group, or a `<use>` of an element.
    pub fn enter(&mut self, around: Option<usize>, node: roxmltree::Node) -> Option<usize> {
        let name = inkscape_label(node).or_else(|| chosen(node.attribute("id")?));
        self.groups.push((around, name));
        Some(self.groups.len() - 1)
    }

    pub fn outline(&mut self, source: &str, node: roxmltree::Node, group: Option<usize>) {
        let outline = SvgOutline {
            label: inkscape_label(node),
            named: node.attribute("id").is_some_and(is_given),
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
