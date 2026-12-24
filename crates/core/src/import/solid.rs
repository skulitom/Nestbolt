//! Thin rings that are meant to be solid. A closed line inside another is a hole,
//! so an outline that is drawn or traced twice makes a frame, and so does a line to
//! stitch or fold just inside the edge: other parts are then nested in it, and both
//! lines are cut. Frames and gaskets are real, so the import only says so, until
//! `Options::solid_parts` names the part.
use std::collections::HashSet;

use super::engraving::{self, Drawn as OwnColors, INNER_LAYER};
use super::rings::{Band, TWICE_MM, apart, follows, overlap, same};
use super::{
    Contour, Diagnostics, ImportEntry, ImportedPart, Options, Origin, Piece, Point, SILENT_JOIN_MM,
    artwork, dist,
};
use crate::curves::{Segment, bounds, signed_area};

/// How an entity is drawn: a line to stitch or fold often has a layer, a colour or
/// dashes of its own.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Look {
    pub layer: String,
    pub color: String,
    pub dashed: bool,
}

/// What an import asks of `assemble` beside its pieces.
#[derive(Clone, Copy, Default)]
pub(super) struct Wish<'a> {
    /// The parts to make solid, by their numbers.
    pub solid: &'a [usize],
    /// How its entities look, by `Origin::look`. Empty for a first look at some of
    /// the drawing, which needs no advice.
    pub looks: &'a [Look],
    /// The outline of a sheet, not of parts.
    pub stock: bool,
}

/// A closed line on a solid part.
#[derive(Clone, Debug)]
pub(super) struct InnerLine {
    pub contour: Contour,
    /// Engraved on the part, in this colour of the drawing if it can be. None for
    /// its edge drawn again, which is left out.
    pub mark: Option<String>,
}

/// The closed lines of a drawing, each with its points and where it comes from.
pub(super) type Lines = [(Contour, Vec<Point>, Origin)];

/// Which closed line lies in which.
pub(super) struct Tree {
    parent: Vec<Option<usize>>,
    children: Vec<Vec<usize>>,
    /// Largest first: a line comes after the one around it.
    by_area: Vec<usize>,
    /// Lines that are no edge of a part or a hole any more.
    gone: Vec<bool>,
    /// The number in each part's id, by its outline.
    pub numbers: Vec<Option<usize>>,
    /// What solid parts have in place of holes.
    pub inner: Vec<Vec<InnerLine>>,
}

impl Tree {
    /// `parent` is the smallest larger line around each.
    pub fn new(parent: Vec<Option<usize>>, areas: &[f64]) -> Self {
        let count = parent.len();
        let mut children = vec![vec![]; count];
        for (j, p) in parent.iter().enumerate() {
            if let Some(p) = p {
                children[*p].push(j);
            }
        }
        let mut by_area: Vec<usize> = (0..count).collect();
        by_area.sort_by(|&a, &b| areas[b].total_cmp(&areas[a]));
        Self {
            parent,
            children,
            by_area,
            gone: vec![false; count],
            numbers: vec![None; count],
            inner: vec![vec![]; count],
        }
    }

    /// The outlines of parts: the lines with an even number of others around them.
    pub fn outlines(&self) -> Vec<usize> {
        let mut depth = vec![0_usize; self.parent.len()];
        for &i in &self.by_area {
            depth[i] = self.parent[i].map_or(0, |p| depth[p] + usize::from(!self.gone[p]));
        }
        let mut outlines = vec![];
        for (i, depth) in depth.into_iter().enumerate() {
            if depth % 2 == 0 && !self.gone[i] {
                outlines.push(i);
            }
        }
        outlines
    }

    /// The lines directly inside one.
    pub fn inside(&self, i: usize) -> Vec<usize> {
        let mut found = vec![];
        let mut open = vec![&self.children[i]];
        while let Some(lines) = open.pop() {
            for &j in lines {
                if self.gone[j] {
                    open.push(&self.children[j]);
                } else {
                    found.push(j);
                }
            }
        }
        found.sort_unstable();
        found
    }

    /// Make a mark of a line in the part `i`, or leave it out.
    fn set_aside(&mut self, i: usize, line: usize, mark: bool, advice: &Advice) {
        self.gone[line] = true;
        self.inner[i].push(InnerLine {
            contour: advice.lines[line].0.clone(),
            mark: mark.then(|| {
                let look = advice.look(line);
                look.map_or_else(String::new, |look| look.color.clone())
            }),
        });
    }
}

/// A closed line inside a part that is likely no hole.
#[derive(Clone, Copy, Debug)]
struct Follower {
    line: usize,
    /// How far inside the edge it runs, in mm.
    width: f64,
    /// So close that it is the edge itself, drawn twice: this far off at most.
    twice: Option<f64>,
}

/// How wide a ring may be and still look like an outline that was drawn or traced
/// twice: up to so many mm, and to this share of the part's smaller side. In
/// drawings of real frames, washers and gears the narrowest take 8 % of it.
const DRAWN_TWICE: [(f64, f64); 3] = [(0.6, 0.07), (1.5, 0.05), (2.0, 0.03)];

/// Lines this far inside an edge, in mm, may be for stitching or folding.
const INSIDE_MM: f64 = 25.0;

/// Looks for lines that follow an edge where a hole is unlikely.
struct Advice<'a> {
    lines: &'a Lines,
    looks: &'a [Look],
    /// The area and the length of each line.
    sizes: Vec<[f64; 2]>,
    /// How the lines look that follow an edge and are drawn in another way than it,
    /// unless holes are drawn in that way too.
    marks: HashSet<&'a Look>,
}

impl<'a> Advice<'a> {
    fn new(lines: &'a Lines, looks: &'a [Look], tree: &Tree) -> Self {
        let size = |(_, points, _): &(Contour, Vec<Point>, Origin)| {
            let next = points.iter().cycle().skip(1);
            let length = points.iter().zip(next).map(|(a, b)| dist(*a, *b)).sum();
            [signed_area(points).abs(), length]
        };
        let mut advice = Self {
            lines,
            looks,
            sizes: lines.iter().map(size).collect(),
            marks: HashSet::new(),
        };
        let (mut marks, mut holes) = (HashSet::new(), HashSet::new());
        for i in tree.outlines() {
            let side = advice.smaller_side(i);
            for j in tree.inside(i) {
                let Some(look) = advice.look(j) else {
                    continue;
                };
                match advice.band(i, j).map(|band| band.width) {
                    Some(width) => {
                        let near = look.dashed && width <= 0.3 * side
                            || width <= 15.0 && width <= 0.12 * side;
                        if near && advice.look(i) != Some(look) {
                            marks.insert(look);
                        }
                    }
                    None if !advice.fills(i, j) => {
                        holes.insert(look);
                    }
                    None => {}
                }
            }
        }
        advice.marks = &marks - &holes;
        advice
    }

    fn look(&self, line: usize) -> Option<&'a Look> {
        self.looks.get(self.lines[line].2.look)
    }

    fn smaller_side(&self, line: usize) -> f64 {
        let [x0, y0, x1, y1] = bounds(&self.lines[line].1);
        (x1 - x0).min(y1 - y0)
    }

    /// Whether a line takes most of the part around it, as a line to sew does even
    /// where the hem below it is wider than the seams beside it.
    fn fills(&self, part: usize, line: usize) -> bool {
        self.sizes[line][0] >= 0.5 * self.sizes[part][0]
    }

    /// The area of the strip between two lines over its length: its mean width.
    fn mean_width(&self, part: usize, line: usize) -> f64 {
        let ([around, edge], [area, length]) = (self.sizes[part], self.sizes[line]);
        2.0 * (around - area) / (edge + length)
    }

    fn band(&self, part: usize, line: usize) -> Option<Band> {
        // Nearly every hole is told by this alone.
        let limit = (1.25 * INSIDE_MM).min(0.4 * self.smaller_side(part));
        (self.mean_width(part, line) <= limit)
            .then(|| follows(&self.lines[part].1, &self.lines[line].1, INSIDE_MM))
            .flatten()
    }

    /// The line among `inside` that is likely no hole in the part `i`.
    fn follower(&self, i: usize, inside: &[usize]) -> Option<Follower> {
        let side = self.smaller_side(i);
        inside.iter().find_map(|&line| {
            let band = self.band(i, line);
            let look = self.look(line);
            let own = look != self.look(i) && look.is_some_and(|look| self.marks.contains(look));
            if own && (band.is_some() || self.fills(i, line)) {
                let width = band.map_or_else(|| self.mean_width(i, line), |band| band.width);
                return Some(Follower {
                    line,
                    width,
                    twice: None,
                });
            }
            let band = band?;
            let thin = |(width, share)| band.width <= width && band.width <= share * side;
            DRAWN_TWICE.into_iter().any(thin).then_some(Follower {
                line,
                width: band.width,
                twice: (band.widest <= TWICE_MM).then_some(band.widest),
            })
        })
    }
}

/// Making parts solid, and what comes of it.
#[derive(Default)]
pub(super) struct Made {
    solid: Vec<usize>,
    unchanged: Vec<usize>,
    left_out: usize,
    marks: usize,
}

impl Made {
    /// Make the parts solid that `wish` names, as far as they have a number yet.
    /// Whether that changed the drawing: a hole in a line that went may be a part.
    pub fn apply(&mut self, tree: &mut Tree, lines: &Lines, wish: &Wish) -> bool {
        let advice = Advice::new(lines, wish.looks, tree);
        let named = |tree: &Tree, i: usize| {
            let number = tree.numbers[i];
            number.is_some_and(|n| wish.solid.contains(&n))
        };
        let mut changed = false;
        // From the outside in: a part in a line that goes is a hole then, or gone.
        for i in tree.by_area.clone() {
            let done = self.solid.contains(&i) || self.unchanged.contains(&i);
            if !done && named(tree, i) && tree.outlines().binary_search(&i).is_ok() {
                changed |= self.make(i, tree, &advice);
            }
        }
        changed
    }

    /// Make the part with the outline `i` solid. The lines that follow its edge
    /// go, and what lay in them is read without them: a bolt hole in a plate that
    /// was drawn twice is a hole of the plate. Without such a line, every line in
    /// the part becomes a mark.
    fn make(&mut self, i: usize, tree: &mut Tree, advice: &Advice) -> bool {
        let lines = advice.lines;
        let mut twin: Option<f64> = None;
        let (mut left_out, mut marks) = (0, 0);
        while let Some(found) = advice.follower(i, &tree.inside(i)) {
            let mark = found.twice.is_none();
            tree.set_aside(i, found.line, mark, advice);
            if let Some(apart) = found.twice {
                left_out += 1;
                twin = Some(twin.unwrap_or(0.0).max(apart));
            } else {
                marks += 1;
            }
        }
        if let Some(apart) = twin {
            // Whoever drew or traced the edge twice did so with its holes.
            let limit = 1.5 * apart + 0.1;
            for hole in tree.inside(i) {
                while let Some(again) = tree.inside(hole).into_iter().find(|&j| {
                    let band = follows(&lines[hole].1, &lines[j].1, limit);
                    band.is_some_and(|b| b.widest <= limit)
                }) {
                    tree.set_aside(i, again, false, advice);
                    left_out += 1;
                }
            }
        }
        if left_out + marks == 0 {
            let mut open = tree.inside(i);
            while let Some(line) = open.pop() {
                open.extend(tree.inside(line));
                tree.set_aside(i, line, true, advice);
                marks += 1;
            }
        }
        let changed = left_out + marks > 0;
        let parts = if changed {
            &mut self.solid
        } else {
            &mut self.unchanged
        };
        parts.push(i);
        self.left_out += left_out;
        self.marks += marks;
        changed
    }

    pub fn say(&self, tree: &Tree, warnings: &mut Diagnostics) {
        if self.solid.is_empty() && self.unchanged.is_empty() {
            return;
        }
        let ids = |lines: &[usize]| {
            let mut numbers: Vec<_> = lines.iter().filter_map(|&i| tree.numbers[i]).collect();
            numbers.sort_unstable();
            numbers.into_iter().map(id).collect::<Vec<_>>()
        };
        let now = tree.outlines();
        let absorbed: Vec<_> = (0..tree.numbers.len())
            .filter(|i| tree.numbers[*i].is_some() && now.binary_search(i).is_err())
            .collect();
        warnings.say(ImportEntry::MadeSolid {
            parts: ids(&self.solid),
            left_out: self.left_out,
            marks: self.marks,
            absorbed: ids(&absorbed),
            unchanged: ids(&self.unchanged),
        });
    }
}

fn id(number: usize) -> String {
    format!("part-{number}")
}

/// Leave out the inner line of a sheet's outline that is drawn twice: a sheet
/// that is a thin ring has no use, and all of it would be a bad spot.
pub(super) fn solid_sheet(tree: &mut Tree, lines: &Lines, wish: &Wish, warnings: &mut Diagnostics) {
    let advice = Advice::new(lines, wish.looks, tree);
    for i in tree.outlines() {
        while let Some(Follower {
            line,
            width: apart_mm,
            twice: Some(_),
        }) = advice.follower(i, &tree.inside(i))
        {
            tree.set_aside(i, line, false, &advice);
            warnings.say(ImportEntry::SheetEdgeTwice { apart_mm });
        }
    }
}

/// Say which parts look like thin rings by mistake, and which outlines and holes are
/// drawn twice with a shift.
pub(super) fn advise(tree: &Tree, lines: &Lines, wish: &Wish, warnings: &mut Diagnostics) {
    if wish.looks.is_empty() || wish.stock {
        return;
    }
    let advice = Advice::new(lines, wish.looks, tree);
    let outlines: Vec<_> = (tree.outlines().into_iter())
        .filter_map(|i| Some((i, tree.numbers[i]?)))
        .collect();
    let (mut twice, mut inside) = (vec![], vec![]);
    for &(i, number) in &outlines {
        if let Some(found) = advice.follower(i, &tree.inside(i)) {
            let rings = match found.twice {
                Some(_) => &mut twice,
                None => &mut inside,
            };
            rings.push((number, found.width));
        }
    }
    for (rings, drawn_twice) in [(twice, true), (inside, false)] {
        if rings.is_empty() {
            continue;
        }
        let widths = || rings.iter().map(|r| r.1);
        warnings.say(ImportEntry::ThinRings {
            parts: rings.iter().map(|r| id(r.0)).collect(),
            drawn_twice,
            narrowest_mm: widths().fold(f64::INFINITY, f64::min),
            widest_mm: widths().fold(0.0, f64::max),
        });
    }
    // What each line is: the part it belongs to, as its outline or as a hole.
    let mut edges = vec![None; lines.len()];
    for &(i, number) in &outlines {
        edges[i] = Some((number, true));
        for hole in tree.inside(i) {
            edges[hole] = Some((number, false));
        }
    }
    let (mut same, mut filled, mut holes) = (vec![], vec![], vec![]);
    let (mut same_mm, mut filled_mm, mut holes_mm) = (0.0_f64, 0.0_f64, 0.0_f64);
    let among = (0..lines.len()).filter(|&i| edges[i].is_some());
    for [i, j] in alike(lines, among, TWICE_MM) {
        let (Some((first, outline)), Some((second, other))) = (edges[i], edges[j]) else {
            continue;
        };
        let (a, b) = (&lines[i].1, &lines[j].1);
        // A part and a hole of its own are a ring: thin ones are named above.
        let ring = first == second && outline != other;
        if ring || overlap(a, b) < 0.9 {
            continue;
        }
        let far = apart(a, b);
        match (outline, other) {
            (true, true) => {
                same.push([first.min(second), first.max(second)]);
                same_mm = same_mm.max(far);
            }
            (true, false) => {
                filled.push([first, second]);
                filled_mm = filled_mm.max(far);
            }
            (false, true) => {
                filled.push([second, first]);
                filled_mm = filled_mm.max(far);
            }
            // Those of two parts are said with the parts.
            (false, false) if first == second => {
                holes.push(first);
                holes_mm = holes_mm.max(far);
            }
            (false, false) => {}
        }
    }
    let named = |mut pairs: Vec<[usize; 2]>| {
        pairs.sort_unstable();
        pairs.into_iter().map(|p| p.map(id)).collect::<Vec<_>>()
    };
    if !same.is_empty() {
        warnings.say(ImportEntry::SameOutline {
            pairs: named(same),
            apart_mm: same_mm,
        });
    }
    if !filled.is_empty() {
        warnings.say(ImportEntry::FillsHole {
            pairs: named(filled),
            apart_mm: filled_mm,
        });
    }
    if !holes.is_empty() {
        holes.sort_unstable();
        holes.dedup();
        warnings.say(ImportEntry::HolesTwice {
            parts: holes.into_iter().map(id).collect(),
            apart_mm: holes_mm,
        });
    }
}

/// Pairs of lines whose boxes differ by at most `reach` mm on every side.
fn alike(lines: &Lines, among: impl Iterator<Item = usize>, reach: f64) -> Vec<[usize; 2]> {
    let mut boxes: Vec<_> = among.map(|i| (bounds(&lines[i].1), i)).collect();
    boxes.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]));
    let mut pairs = vec![];
    for (k, (a, i)) in boxes.iter().enumerate() {
        // Neighbours in x alone, so that a large drawing takes no longer.
        let near = (boxes[k + 1..].iter()).take_while(|(b, _)| b[0] - a[0] <= reach);
        for (b, j) in near {
            if std::iter::zip(a, b).all(|(a, b)| (a - b).abs() <= reach) {
                pairs.push([*i.min(j), *i.max(j)]);
            }
        }
    }
    pairs.sort_unstable();
    pairs
}

/// As near, in mm, as one curve comes to itself when it is drawn in two ways.
fn one_line(tolerance: f64) -> f64 {
    2.0 * tolerance.min(0.01) + SILENT_JOIN_MM
}

/// Cut a closed line that goes round twice on itself back to once, and say whether
/// it did: a circle and two arcs that begin at one point are read as one line.
pub(super) fn keep_one_round(line: &mut Piece, tolerance: f64) -> bool {
    let returns = |s: &Segment| dist(s.end(), line.start) <= SILENT_JOIN_MM;
    let Some(round) = line.segments.iter().position(returns) else {
        return false;
    };
    let (first, rest) = line.segments.split_at(round + 1);
    let points = |segments: &[Segment]| {
        let contour = Contour {
            start: line.start,
            segments: segments.to_vec(),
        };
        contour.flatten(tolerance).ok()
    };
    let twice = !rest.is_empty()
        && (points(first).zip(points(rest)))
            .is_some_and(|(first, rest)| same(&first, &rest, one_line(tolerance)));
    if twice {
        line.segments.truncate(round + 1);
    }
    twice
}

/// Lines that lie on an earlier one all round, such as two arcs on a circle. Two
/// equal holes would cancel each other out, and two equal parts count as two.
pub(super) fn repeated(lines: &Lines, tolerance: f64) -> Vec<usize> {
    let limit = one_line(tolerance);
    let mut again: Vec<_> = (alike(lines, 0..lines.len(), limit).into_iter())
        .filter(|&[i, j]| same(&lines[i].1, &lines[j].1, limit))
        .map(|[_, later]| later)
        .collect();
    again.sort_unstable();
    again.dedup();
    again
}

/// Give solid parts the marks among their inner lines, on an engraving layer.
pub(super) fn add_marks(parts: &mut [ImportedPart], rule: artwork::ArtworkRule, options: &Options) {
    let own = (parts.iter())
        .flat_map(|part| &part.inner)
        .find_map(|line| line.mark.clone());
    let Some(own) = own else {
        return;
    };
    let cut = (parts.iter())
        .flat_map(|p| match &p.artwork {
            Some(artwork) => artwork.contour_colors.clone(),
            None => vec!["#000000".into()],
        })
        .collect();
    let drawn = OwnColors::from([(INNER_LAYER.to_lowercase(), own)]);
    // As for the lines of any other engraving layer.
    let color = |own: &str| match rule {
        artwork::ArtworkRule::Svg => engraving::safe_color(options, INNER_LAYER, own, &cut),
        _ => engraving::color(options, INNER_LAYER, &cut, &drawn).to_owned(),
    };
    for part in parts {
        let marks: Vec<_> = (part.inner.iter())
            .filter_map(|line| {
                let own = line.mark.as_deref()?;
                artwork::drawn_mark(&line.contour, &color(own), INNER_LAYER)
            })
            .collect();
        if marks.is_empty() {
            continue;
        }
        let holes = part.holes.len();
        (part.artwork)
            .get_or_insert_with(|| artwork::PartArtwork {
                contour_colors: vec!["#000000".into(); 1 + holes],
                elements: vec![],
            })
            .elements
            .extend(marks);
    }
}
