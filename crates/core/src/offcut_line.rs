//! The cut that separates the unused part of a sheet from the used one, on layer OFFCUT.
//!
//! The line is worked out from the finished layout and changes nothing in it. It keeps its
//! distance from the bounding box of every placed part, its leads and every defect it would
//! cross, and runs from one sheet edge to another. Corners are on whole micrometres.
use std::collections::{BTreeMap, BinaryHeap};

use anyhow::{Context, Result, ensure};
use nestbolt_validator::{
    Footprint, Polygon, RigidTransform, Units,
    job::{Job, Layout, Stock, rectangle, validate},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::curves::{Contour, Point, Segment};

/// Least width and height of a leftover that gets a line, and of a step in it.
pub const MIN_MM: f64 = 50.0;
/// Placement noise that the check of a finished line forgives.
const NOISE_MM: f64 = 0.01;
/// Whole micrometres.
type Um = i64;
const UM: f64 = 1000.0;
const MIN: Um = 50_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    /// One straight cut across the sheet, so that the leftover is a rectangle.
    /// Of the four sides, the one with the largest leftover.
    #[default]
    Straight,
    /// Follow the last parts in steps, across the sheet's width; the leftover is larger.
    Stepped,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub shape: Shape,
    /// Distance from parts, leads and defects in mm, 0.1 to 1000. Never less than the part
    /// spacing or the kerf of `lead_in`, `common_line` and `skeleton_cuts`.
    pub gap_mm: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            shape: Shape::Straight,
            gap_mm: 5.0,
        }
    }
}

impl Options {
    pub fn validate(self) -> Result<()> {
        ensure!(
            (0.1..=1000.0).contains(&self.gap_mm),
            "offcut_line gap_mm must be from 0.1 to 1000 mm"
        );
        Ok(())
    }
}

/// Why a sheet has no offcut line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NoLine {
    /// No piece at least 50 mm wide and high would come off, after the distance.
    TooSmall,
    /// The sheet is a remnant with an outline that is no rectangle.
    Remnant,
}

/// The leftover behind a line, in sheet coordinates.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Piece {
    pub width_mm: f64,
    pub height_mm: f64,
    pub area_mm2: f64,
    /// Corners in mm, Y up.
    pub outline_mm: Vec<Point>,
}

#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Line {
    pub sheet_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_line: Option<NoLine>,
    /// The distance kept: the one asked for, or the part spacing or kerf if that is more.
    pub gap_mm: f64,
    /// Cuts from sheet edge to sheet edge, as corners in mm, Y up.
    pub paths_mm: Vec<Vec<Point>>,
    pub length_mm: f64,
    pub pieces: Vec<Piece>,
}

impl Line {
    /// The cuts as open contours in mm, for `export::ReviewPaths::offcut`.
    pub fn contours(&self) -> impl Iterator<Item = Contour> {
        self.paths_mm.iter().map(|points| Contour {
            start: points[0],
            segments: points[1..].iter().map(|&to| Segment::Line { to }).collect(),
        })
    }
}

/// One sentence for a person: what the lines leave, and which sheets have none. Sheets that
/// are already cut get no files, and no word here.
pub fn note(lines: &[Line], cut: &[String]) -> String {
    let lines = || lines.iter().filter(|l| !cut.contains(&l.sheet_id));
    let size = |v: f64| format!("{}", (v * 10.0).round() / 10.0);
    let shown = |mut list: Vec<String>| {
        let more = list.len().saturating_sub(6);
        list.truncate(6);
        list.join(", ") + if more > 0 { " and others" } else { "" }
    };
    let left: Vec<_> = lines()
        .filter(|l| l.no_line.is_none())
        .map(|l| {
            let pieces = l.pieces.iter();
            let pieces: Vec<_> = pieces
                .map(|p| {
                    let most = if p.outline_mm.len() > 4 { "up to " } else { "" };
                    format!("{most}{} × {} mm", size(p.width_mm), size(p.height_mm))
                })
                .collect();
            format!("{} of {}", pieces.join(" and "), l.sheet_id)
        })
        .collect();
    let mut note = String::new();
    if !left.is_empty() {
        note += &format!(" The offcut line leaves {}.", shown(left));
    }
    for (why, reason) in [
        (
            NoLine::TooSmall,
            "no piece of at least 50 mm would come off",
        ),
        (NoLine::Remnant, "the sheet has an outline of its own"),
    ] {
        let none = lines().filter(|l| l.no_line == Some(why));
        let none: Vec<_> = none.map(|l| l.sheet_id.clone()).collect();
        if !none.is_empty() {
            note += &format!(" No offcut line on {}: {reason}.", shown(none));
        }
    }
    note
}

/// An area that the line stays out of: the gap is already in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Keepout {
    x: [Um; 2],
    y: [Um; 2],
}

impl Keepout {
    fn around([x0, y0, x1, y1]: [f64; 4], gap_mm: f64) -> Self {
        let low = |v: f64| ((v - gap_mm) * UM).floor() as Um;
        let high = |v: f64| ((v + gap_mm) * UM).ceil() as Um;
        Self {
            x: [low(x0), high(x1)],
            y: [low(y0), high(y1)],
        }
    }

    /// Whether a horizontal or vertical cut runs through it. Its edge is free.
    fn crossed(&self, a: [Um; 2], b: [Um; 2]) -> bool {
        let through = |low: Um, high: Um, [from, to]: [Um; 2]| low < to && high > from;
        through(a[0].min(b[0]), a[0].max(b[0]), self.x)
            && through(a[1].min(b[1]), a[1].max(b[1]), self.y)
    }
}

/// Cuts and leftovers of one sheet, in micrometres.
#[derive(Debug, Default, PartialEq, Eq)]
struct Cuts {
    paths: Vec<Vec<[Um; 2]>>,
    pieces: Vec<Vec<[Um; 2]>>,
}

impl Cuts {
    /// What is left, by the shoelace formula: twice its size.
    fn area(&self) -> i128 {
        let wide = i128::from;
        let around = |p: &Vec<[Um; 2]>| -> i128 {
            let next = p.iter().cycle().skip(1);
            let sum: i128 = (p.iter().zip(next))
                .map(|(a, b)| wide(a[0]) * wide(b[1]) - wide(b[0]) * wide(a[1]))
                .sum();
            sum.abs()
        };
        self.pieces.iter().map(around).sum()
    }
}

fn straight(parts: &[Keepout], defects: &[Keepout], [w, h]: [Um; 2]) -> Cuts {
    // Each side as seen from it: the cut's distance from the opposite edge,
    // pushed towards the side by every defect it would run through.
    let push = |axis: usize, up: bool| {
        let side = |k: &Keepout| {
            let [from, to] = if axis == 0 { k.x } else { k.y };
            if up { [from, to] } else { [-to, -from] }
        };
        let mut at = parts.iter().map(|k| side(k)[1]).max().unwrap_or(0);
        while let Some(next) = (defects.iter().map(side))
            .filter(|[from, to]| *from < at && at < *to)
            .map(|[_, to]| to)
            .max()
        {
            at = next;
        }
        if up { at } else { -at }
    };
    let (top, right, left, bottom) = (push(1, true), push(0, true), push(0, false), push(1, false));
    let sides = [
        ([[0, top], [w, top]], [[0, top], [w, h]]),
        ([[right, 0], [right, h]], [[right, 0], [w, h]]),
        ([[left, 0], [left, h]], [[0, 0], [left, h]]),
        ([[0, bottom], [w, bottom]], [[0, 0], [w, bottom]]),
    ];
    let size = |[[x0, y0], [x1, y1]]: [[Um; 2]; 2]| [x1 - x0, y1 - y0];
    let area = |piece| {
        let [a, b] = size(piece);
        i128::from(a) * i128::from(b)
    };
    // The first of equals: the search leaves the top of a sheet free.
    let best = (sides.into_iter())
        .filter(|(_, piece)| size(*piece).iter().all(|&side| side >= MIN))
        .reduce(|a, b| if area(b.1) > area(a.1) { b } else { a });
    let Some((path, [[x0, y0], [x1, y1]])) = best else {
        return Cuts::default();
    };
    Cuts {
        paths: vec![path.to_vec()],
        pieces: vec![vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]],
    }
}

/// The line's height over a stretch of the sheet's width.
#[derive(Clone, Copy, Debug)]
struct Step {
    x: [Um; 2],
    height: Um,
    /// The lowest height that was raised to this one because the step was low.
    low: Um,
    /// The width that was raised to this height because it was narrow.
    pad: Um,
}

/// The highest keep-out above each stretch of the width; 0 where there is none, and the
/// sheet's height where too little is left above it.
fn skyline(keepouts: &[Keepout], [w, h]: [Um; 2]) -> Vec<Step> {
    let mut starts: Vec<_> = (keepouts.iter())
        .map(|k| (k.x[0].clamp(0, w), k.x[1].clamp(0, w), k.y[1]))
        .filter(|(from, to, _)| from < to)
        .collect();
    starts.sort_unstable();
    let mut edges: Vec<Um> = (starts.iter())
        .flat_map(|&(from, to, _)| [from, to])
        .chain([0, w])
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let mut over = BinaryHeap::new();
    let mut next = 0;
    (edges.windows(2))
        .map(|x| {
            while starts.get(next).is_some_and(|s| s.0 <= x[0]) {
                over.push((starts[next].2, starts[next].1));
                next += 1;
            }
            while over.peek().is_some_and(|&(_, to)| to <= x[0]) {
                over.pop();
            }
            let top = over.peek().map_or(0, |&(top, _)| top.max(0));
            let height = if top > h - MIN { h } else { top };
            Step {
                x: [x[0], x[1]],
                height,
                low: height,
                pad: 0,
            }
        })
        .collect()
}

/// Leave out steps that are too narrow or too low to be of use. Heights only rise, so the
/// line never comes nearer to a part.
fn simplify(steps: &mut Vec<Step>, sheet_width: Um) {
    // Between two higher steps a narrow stretch would hang on the leftover as a tongue.
    let notch = MIN.max(sheet_width / 8);
    loop {
        steps.dedup_by(|b, a| {
            let same = a.height == b.height;
            if same {
                a.x[1] = b.x[1];
                a.low = a.low.min(b.low);
                a.pad = a.pad.max(b.pad);
            }
            same
        });
        // A notch or a tread that is too narrow goes up to the lower of its higher
        // neighbours. Treads that follow each other share that width, or a slope of
        // many small ones would end as a wall.
        let narrow = (0..steps.len()).find_map(|i| {
            let step = steps[i];
            let width = step.x[1] - step.x[0];
            let sides = [
                i.checked_sub(1).map(|j| steps[j]),
                steps.get(i + 1).copied(),
            ];
            let to = (sides.iter().flatten())
                .filter(|s| s.height > step.height)
                .min_by_key(|s| s.height)?;
            let tread = sides.iter().flatten().any(|s| s.height < step.height);
            let pad = to.pad + width;
            if tread {
                (pad < MIN).then_some((i, to.height, to.low, pad))
            } else {
                let between = sides.iter().flatten().count() > 1;
                let least = if between { notch } else { MIN };
                (width < least).then_some((i, to.height, to.low, to.pad))
            }
        });
        if let Some((i, height, low, pad)) = narrow {
            steps[i] = Step {
                height,
                low,
                pad,
                ..steps[i]
            };
            continue;
        }
        let low = (0..steps.len().saturating_sub(1))
            .filter(|&i| {
                let (a, b) = (steps[i], steps[i + 1]);
                a.height.max(b.height) - a.low.min(b.low) < MIN
            })
            .min_by_key(|&i| (steps[i].height - steps[i + 1].height).abs());
        let Some(i) = low else {
            return;
        };
        let height = steps[i].height.max(steps[i + 1].height);
        steps[i].height = height;
        steps[i + 1].height = height;
    }
}

/// Along the upper side of the parts, or along the lower one if that leaves more, as after
/// parts were moved up by hand.
fn stepped(parts: &[Keepout], defects: &[Keepout], sheet: [Um; 2]) -> Cuts {
    let h = sheet[1];
    let turned = |list: &[Keepout]| -> Vec<Keepout> {
        let flip = |k: &Keepout| Keepout {
            x: k.x,
            y: [h - k.y[1], h - k.y[0]],
        };
        list.iter().map(flip).collect()
    };
    let above = steps_above(parts, defects, sheet);
    let mut below = steps_above(&turned(parts), &turned(defects), sheet);
    if below.area() <= above.area() {
        return above;
    }
    for corner in (below.paths.iter_mut().chain(&mut below.pieces)).flatten() {
        corner[1] = h - corner[1];
    }
    below
}

fn steps_above(parts: &[Keepout], defects: &[Keepout], sheet: [Um; 2]) -> Cuts {
    if sheet[0] < MIN {
        return Cuts::default();
    }
    let mut keepouts = parts.to_vec();
    let mut around: Vec<Keepout> = defects.to_vec();
    loop {
        let mut steps = skyline(&keepouts, sheet);
        simplify(&mut steps, sheet[0]);
        let cuts = follow(&steps, sheet[1]);
        let hit = around
            .iter()
            .position(|d| (cuts.paths.iter()).any(|p| p.windows(2).any(|s| d.crossed(s[0], s[1]))));
        match hit {
            // Around the defect as around a part, which can bring in the next one.
            Some(i) => keepouts.push(around.swap_remove(i)),
            None => return cuts,
        }
    }
}

/// The cuts along the steps and the leftover above them. A stretch at the sheet's height
/// has no leftover, and one at 0 needs no cut: there the leftover reaches the lower edge.
fn follow(steps: &[Step], h: Um) -> Cuts {
    let mut cuts = Cuts::default();
    for run in steps.chunk_by(|a, b| (a.height < h) == (b.height < h)) {
        let (first, last) = (run[0], run[run.len() - 1]);
        if first.height >= h {
            continue;
        }
        let edge = steps[steps.len() - 1].x[1];
        let mut line = vec![];
        if first.x[0] > 0 {
            line.push([first.x[0], h]);
        }
        line.extend(run.iter().flat_map(|s| s.x.map(|x| [x, s.height])));
        if last.x[1] < edge {
            line.push([last.x[1], h]);
        }
        let mut piece = line.clone();
        piece.extend([[last.x[1], h], [first.x[0], h]]);
        piece.dedup();
        if piece.first() == piece.last() {
            piece.pop();
        }
        cuts.pieces.push(piece);
        for path in line.chunk_by(|a, b| !(a[1] == 0 && b[1] == 0)) {
            if path.len() > 1 {
                cuts.paths.push(path.to_vec());
            }
        }
    }
    cuts
}

/// One entry for each sheet of a valid layout, in its order. A request with leads takes
/// them into account by itself (`offcut_line`); here there are none.
pub fn plan(job: &Job, layout: &Layout, options: Options) -> Result<Vec<Line>> {
    let report = validate(job, layout)?;
    ensure!(
        report.valid,
        "cannot separate the offcuts of an invalid layout: {:?}",
        report.violations
    );
    plan_checked(job, layout, options, 0.0, &BTreeMap::new())
}

/// `leads` are footprints that a sheet keeps clear besides its parts, and `kerf_mm` is the
/// width of the cut where the request says it.
pub(crate) fn plan_checked(
    job: &Job,
    layout: &Layout,
    options: Options,
    kerf_mm: f64,
    leads: &BTreeMap<&str, Vec<Footprint>>,
) -> Result<Vec<Line>> {
    options.validate()?;
    let parts: BTreeMap<_, _> = job.parts.iter().map(|p| (p.id.as_str(), p)).collect();
    let scale = job.units.to_mm();
    let gap_mm = options.gap_mm.max(job.clearance * scale).max(kerf_mm);
    let mut lines = vec![];
    for sheet in &layout.sheets {
        let stock = (job.stocks.iter().find(|s| s.id == sheet.stock_id))
            .with_context(|| format!("unknown stock {}", sheet.stock_id))?;
        let mut line = Line {
            sheet_id: sheet.id.clone(),
            no_line: None,
            gap_mm,
            paths_mm: vec![],
            length_mm: 0.0,
            pieces: vec![],
        };
        if !is_rectangle(stock, job.units)? {
            line.no_line = Some(NoLine::Remnant);
            lines.push(line);
            continue;
        }
        let mut shapes = leads.get(sheet.id.as_str()).cloned().unwrap_or_default();
        for p in layout.placements.iter().filter(|p| p.sheet_id == sheet.id) {
            let part = (parts.get(p.part_id.as_str()))
                .with_context(|| format!("unknown part {}", p.part_id))?;
            shapes.push(Footprint::from_polygons(
                &part.geometry,
                job.units,
                p.transform,
            )?);
        }
        let defects = (stock.defects.iter())
            .map(|d| Footprint::new(d, job.units, RigidTransform::default()))
            .collect::<Result<Vec<_>>>()?;
        // Their coordinates are millimetres already, whatever unit the job is in.
        let in_mm = |shapes: Vec<Footprint>| -> Vec<Footprint> {
            shapes
                .into_iter()
                .map(|s| s.with_units(Units::Mm))
                .collect()
        };
        let (shapes, defects) = (in_mm(shapes), in_mm(defects));
        let around = |shapes: &[Footprint]| -> Vec<Keepout> {
            let boxes = shapes.iter().map(|s| Keepout::around(s.bounds(), gap_mm));
            boxes.collect()
        };
        let size = [stock.width, stock.height].map(|v| (v * scale * UM).round() as Um);
        let find = match options.shape {
            Shape::Straight => straight,
            Shape::Stepped => stepped,
        };
        let cuts = find(&around(&shapes), &around(&defects), size);
        let mm = |points: Vec<[Um; 2]>| -> Vec<Point> {
            let points = points.into_iter().map(|p| p.map(|v| v as f64 / UM));
            points.collect()
        };
        line.paths_mm = cuts.paths.into_iter().map(mm).collect();
        if line.paths_mm.is_empty() {
            line.no_line = Some(NoLine::TooSmall);
        }
        check(&line, shapes.iter().chain(&defects))?;
        // An empty sum is -0.0.
        line.length_mm = line.contours().map(|c| c.length()).sum::<f64>() + 0.0;
        for outline_mm in cuts.pieces.into_iter().map(mm) {
            let piece = Footprint::new(
                &Polygon {
                    outer: outline_mm.clone(),
                    holes: vec![],
                },
                Units::Mm,
                RigidTransform::default(),
            )?;
            let [x0, y0, x1, y1] = piece.bounds();
            line.pieces.push(Piece {
                width_mm: x1 - x0,
                height_mm: y1 - y0,
                area_mm2: piece.area(),
                outline_mm,
            });
        }
        lines.push(line);
    }
    Ok(lines)
}

/// Whether a sheet is a plain rectangle. A leftover that is a whole one, as an earlier line
/// leaves it, counts.
pub(crate) fn is_rectangle(stock: &Stock, units: Units) -> Result<bool> {
    if stock.outline.is_empty() {
        return Ok(true);
    }
    let drawn = Footprint::from_polygons(&stock.outline, units, RigidTransform::default())?;
    let scale = units.to_mm();
    let area = stock.width * stock.height * scale * scale;
    Ok((area - drawn.area()).abs() <= NOISE_MM * (stock.width + stock.height) * scale)
}

/// The finished line against the footprints themselves, with the independent geometry kernel:
/// a band as wide as the distance on both sides of every cut has to be empty.
fn check<'a>(line: &Line, shapes: impl Iterator<Item = &'a Footprint> + Clone) -> Result<()> {
    let reach = line.gap_mm - NOISE_MM;
    for cut in line.paths_mm.iter().flat_map(|p| p.windows(2)) {
        let [a, b] = [cut[0], cut[1]];
        let low = [a[0].min(b[0]) - reach, a[1].min(b[1]) - reach];
        let band = Footprint::new(
            &rectangle(
                low[0],
                low[1],
                (a[0] - b[0]).abs() + 2.0 * reach,
                (a[1] - b[1]).abs() + 2.0 * reach,
            ),
            Units::Mm,
            RigidTransform::default(),
        )?;
        for shape in shapes.clone() {
            ensure!(
                band.compare(shape, 0.0)?.overlap_area == 0.0,
                "the offcut line on {} comes too near to a part, lead or defect",
                line.sheet_id
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: [Um; 2] = [1_000_000, 2_000_000];

    fn mm(x0: Um, y0: Um, x1: Um, y1: Um) -> Keepout {
        Keepout {
            x: [x0 * 1000, x1 * 1000],
            y: [y0 * 1000, y1 * 1000],
        }
    }

    fn paths(cuts: &Cuts) -> Vec<Vec<[Um; 2]>> {
        let whole = |p: &Vec<[Um; 2]>| p.iter().map(|q| q.map(|v| v / 1000)).collect();
        cuts.paths.iter().map(whole).collect()
    }

    #[test]
    fn a_straight_line_leaves_the_largest_rectangle() {
        let low = straight(&[mm(0, 0, 900, 700)], &[], SHEET);
        assert_eq!(paths(&low), [[[0, 700], [1000, 700]]]);
        // Parts along the left edge: the rest is one long piece, not a short one on top.
        let left = straight(&[mm(0, 0, 200, 1900)], &[], SHEET);
        assert_eq!(paths(&left), [[[200, 0], [200, 2000]]]);
        let right = straight(&[mm(700, 0, 1000, 1990)], &[], SHEET);
        assert_eq!(paths(&right), [[[700, 0], [700, 2000]]]);
        // Moved up by hand.
        let up = straight(&[mm(0, 1500, 1000, 2000)], &[], SHEET);
        assert_eq!(paths(&up), [[[0, 1500], [1000, 1500]]]);
    }

    #[test]
    fn less_than_50_mm_gets_no_line() {
        assert_eq!(
            straight(&[mm(0, 0, 951, 1951)], &[], SHEET),
            Cuts::default()
        );
        assert_eq!(stepped(&[mm(0, 0, 951, 1951)], &[], SHEET), Cuts::default());
        assert_eq!(straight(&[mm(0, 0, 951, 1950)], &[], SHEET).paths.len(), 1);
        // A strip beside the parts counts from 50 mm on, a gap between them from an eighth.
        let strip = stepped(&[mm(0, 0, 900, 1990)], &[], SHEET);
        assert_eq!(paths(&strip), [[[900, 2000], [900, 0]]]);
        assert_eq!(strip.pieces[0].len(), 4, "a plain rectangle");
        let gap = [mm(0, 0, 450, 1990), mm(550, 0, 1000, 1990)];
        assert_eq!(stepped(&gap, &[], SHEET), Cuts::default());
        let narrow = [45_000, 2_000_000];
        assert_eq!(stepped(&[mm(0, 0, 45, 700)], &[], narrow), Cuts::default());
    }

    #[test]
    fn a_line_too_near_to_a_part_is_refused() {
        let plate = Footprint::new(
            &rectangle(10.0, 10.0, 80.0, 50.0),
            Units::Mm,
            RigidTransform::default(),
        )
        .unwrap();
        let line = |y: f64| Line {
            sheet_id: "sheet-0".into(),
            no_line: None,
            gap_mm: 5.0,
            paths_mm: vec![vec![[0.0, y], [100.0, y]]],
            length_mm: 100.0,
            pieces: vec![],
        };
        assert!(check(&line(65.0), [&plate].into_iter()).is_ok());
        let near = check(&line(64.9), [&plate].into_iter()).unwrap_err();
        assert!(near.to_string().contains("comes too near"), "{near}");
        assert!(check(&line(30.0), [&plate].into_iter()).is_err());
    }

    #[test]
    fn a_line_goes_past_the_defects_it_would_cross() {
        // The second is met only after the first; the third lies in the leftover.
        let defects = [
            mm(100, 650, 200, 750),
            mm(800, 740, 900, 800),
            mm(400, 1500, 500, 1600),
        ];
        let cuts = straight(&[mm(0, 0, 1000, 700)], &defects, SHEET);
        assert_eq!(paths(&cuts), [[[0, 800], [1000, 800]]]);
        // In steps it goes over the first alone, and never meets the second.
        let cuts = stepped(&[mm(0, 0, 1000, 700)], &[mm(200, 600, 400, 900)], SHEET);
        assert_eq!(
            paths(&cuts),
            [[
                [0, 700],
                [200, 700],
                [200, 900],
                [400, 900],
                [400, 700],
                [1000, 700]
            ]]
        );
    }

    #[test]
    fn steps_follow_the_parts_down_to_the_lower_edge() {
        let parts = [
            mm(0, 0, 300, 900),
            mm(300, 0, 600, 500),
            mm(600, 0, 800, 200),
        ];
        let cuts = stepped(&parts, &[], SHEET);
        assert_eq!(
            paths(&cuts),
            [[
                [0, 900],
                [300, 900],
                [300, 500],
                [600, 500],
                [600, 200],
                [800, 200],
                [800, 0]
            ]]
        );
        assert_eq!(cuts.pieces.len(), 1);
        // Parts at both sides: one leftover, two cuts.
        let sides = [mm(0, 0, 300, 900), mm(700, 0, 1000, 400)];
        let cuts = stepped(&sides, &[], SHEET);
        assert_eq!(
            paths(&cuts),
            [
                [[0, 900], [300, 900], [300, 0]],
                [[700, 0], [700, 400], [1000, 400]]
            ]
        );
        assert_eq!(cuts.pieces.len(), 1);
        // A part up to the top edge: two leftovers.
        let wall = [mm(400, 0, 500, 1990), mm(0, 0, 1000, 300)];
        let cuts = stepped(&wall, &[], SHEET);
        assert_eq!(
            paths(&cuts),
            [
                [[0, 300], [400, 300], [400, 2000]],
                [[500, 2000], [500, 300], [1000, 300]]
            ]
        );
        assert_eq!(cuts.pieces.len(), 2);
        // Moved up by hand: the room is below them.
        let up = [mm(0, 1200, 500, 2000), mm(500, 600, 1000, 2000)];
        assert_eq!(
            paths(&stepped(&up, &[], SHEET)),
            [[[0, 1200], [500, 1200], [500, 600], [1000, 600]]]
        );
    }

    #[test]
    fn useless_steps_are_left_out() {
        // A 120 mm notch between two parts, a 30 mm difference and a 20 mm tread.
        let parts = [
            mm(0, 0, 200, 900),
            mm(320, 0, 500, 900),
            mm(500, 0, 700, 870),
            mm(700, 0, 720, 600),
            mm(720, 0, 1000, 300),
        ];
        assert_eq!(
            paths(&stepped(&parts, &[], SHEET)),
            [[[0, 900], [720, 900], [720, 300], [1000, 300]]]
        );
        // A slope of 40 mm treads stays a slope, but for an eighth of the width at its foot.
        let slope: Vec<_> = (0..25)
            .map(|i| mm(i * 40, 0, i * 40 + 40, 1500 - i * 40))
            .collect();
        let cuts = stepped(&slope, &[], SHEET);
        assert!(cuts.paths[0].len() > 15, "{:?}", paths(&cuts));
        assert_eq!(cuts.paths[0][0], [0, 1_500_000]);
        assert!(cuts.paths[0].last().unwrap()[1] <= 740_000);
    }

    /// Many random sheets: the line never enters a keep-out, runs from edge to edge, and the
    /// leftover beside it is empty.
    #[test]
    fn no_line_enters_a_keepout() {
        let mut seed = 7_u64;
        let mut random = |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            ((seed >> 33) % below) as Um
        };
        for round in 0..3000 {
            let sheet = [100_000 + random(2_000_000), 100_000 + random(3_000_000)];
            let mut boxes = |n: u64, top: Um| -> Vec<Keepout> {
                (0..random(n) + 1)
                    .map(|_| {
                        let x = random(sheet[0] as u64) - 5000;
                        let y = random(top as u64) - 5000;
                        Keepout {
                            x: [x, x + 1000 + random(400_000)],
                            y: [y, y + 1000 + random(400_000)],
                        }
                    })
                    .collect()
            };
            let parts = boxes(30, sheet[1]);
            let defects = boxes(3, sheet[1]);
            for cuts in [
                straight(&parts, &defects, sheet),
                stepped(&parts, &defects, sheet),
            ] {
                assert_eq!(cuts.paths.is_empty(), cuts.pieces.is_empty());
                for path in &cuts.paths {
                    for end in [path[0], path[path.len() - 1]] {
                        let on_edge = (0..2).any(|i| end[i] == 0 || end[i] == sheet[i]);
                        assert!(on_edge, "round {round}: {path:?}");
                    }
                    for s in path.windows(2) {
                        assert!(s[0] != s[1] && (s[0][0] == s[1][0] || s[0][1] == s[1][1]));
                        for k in parts.iter().chain(&defects) {
                            assert!(!k.crossed(s[0], s[1]), "round {round}: {k:?} {path:?}");
                        }
                    }
                }
                for piece in &cuts.pieces {
                    let inside = |p: [Um; 2]| {
                        // Even-odd along a ray to the right, off every corner.
                        (0..piece.len())
                            .filter(|&i| {
                                let (a, b) = (piece[i], piece[(i + 1) % piece.len()]);
                                a[0] == b[0]
                                    && a[0] > p[0]
                                    && a[1].min(b[1]) <= p[1]
                                    && p[1] < a[1].max(b[1])
                            })
                            .count()
                            % 2
                            == 1
                    };
                    for k in &parts {
                        let middle = [(k.x[0] + k.x[1]) / 2, (k.y[0] + k.y[1]) / 2];
                        assert!(!inside(middle), "round {round}: {k:?} in {piece:?}");
                    }
                }
            }
        }
    }
}
