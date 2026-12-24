//! Part names from a drawing: the text on a part, or the one beside it.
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
