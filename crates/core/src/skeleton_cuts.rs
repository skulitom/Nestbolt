//! Cuts that break up the skeleton, the scrap between the parts, on layer SKELETON.
//!
//! Straight cuts at even distances across the whole sheet, minus the parts. They are worked
//! out from the finished layout and change nothing in it. Lead-ins don't stop them: a lead
//! lies in the scrap, and its slot would be a neck that holds the skeleton together.
//! Ends are on whole micrometres.
use std::collections::{BTreeMap, HashMap};

use anyhow::{Context, Result, ensure};
use nestbolt_validator::{
    Footprint, Polygon, RigidTransform, Units,
    job::{Job, Layout, rectangle},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    curves::{Contour, Point, Segment},
    export::Outline,
    offcut_line::{self, Line},
};

/// How near to a drawn curve the cuts are worked out, in mm, however coarse the import was.
const FINE_MM: f64 = 0.005;
/// What the check of a finished cut forgives, in mm.
const NOISE_MM: f64 = 0.01;
/// Shorter cuts are left out: 0.01 mm.
const SHORTEST: Um = 10;
/// The kerf when nobody says it.
const KERF_MM: f64 = 0.3;
/// Whole micrometres.
type Um = i64;
const UM: f64 = 1000.0;

/// Of the cuts, on the sheet as it is drawn: Y up, its width from left to right.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// From left to right, across a sheet that stands upright.
    #[default]
    Horizontal,
    /// From the lower edge to the upper one.
    Vertical,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub direction: Direction,
    /// Pieces that the cuts divide a sheet into, 2 to 50: 4 pieces take 3 lines.
    pub pieces: u32,
    /// Width of the cut in mm, 0.05 to 20: the cuts end three quarters of it before parts and
    /// defects. Leave it out with `lead_in` or `common_line`, whose kerf then counts; without
    /// any it is 0.3. Where the real cut is more than 1.5 times as wide, it goes into the parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(transform = crate::common_line::without_default)]
    pub kerf_mm: Option<f64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            direction: Direction::Horizontal,
            pieces: 4,
            kerf_mm: None,
        }
    }
}

impl Options {
    /// Checks the settings beside the kerf of the request's leads or common lines, 0 if it
    /// has none, and gives the kerf to go by.
    pub fn kerf(self, known_mm: f64) -> Result<f64> {
        ensure!(
            (2..=50).contains(&self.pieces),
            "skeleton_cuts pieces must be from 2 to 50"
        );
        let known = (known_mm > 0.0).then_some(known_mm);
        ensure!(
            (self.kerf_mm.zip(known)).is_none_or(|(own, known)| (own - known).abs() < 1e-9),
            "skeleton cuts and lead allowances or common lines must use the same kerf; leave kerf_mm out of skeleton_cuts"
        );
        let kerf = self.kerf_mm.or(known).unwrap_or(KERF_MM);
        ensure!(
            (0.05..=20.0).contains(&kerf),
            "skeleton cuts need a kerf_mm from 0.05 to 20 mm, and it is {kerf}"
        );
        Ok(kerf)
    }
}

/// Other settings for a layout that is nested already. What is left out stays as the run has
/// it: other pieces don't make the cut narrower, nor does another kerf turn the lines.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Change {
    pub direction: Option<Direction>,
    pub pieces: Option<u32>,
    pub kerf_mm: Option<f64>,
}

impl Change {
    pub fn of(self, run: Option<Options>) -> Options {
        let run = run.unwrap_or_default();
        Options {
            direction: self.direction.unwrap_or(run.direction),
            pieces: self.pieces.unwrap_or(run.pieces),
            kerf_mm: self.kerf_mm.or(run.kerf_mm),
        }
    }
}

/// How far before a part a cut ends. Nearer than half of the kerf, it reaches into the part;
/// from 1.5 kerfs on, a neck of scrap stays there. At three quarters it meets the part's own
/// cut, whether the machine puts that beside the outline or centres it on the line.
fn gap(kerf_mm: f64) -> f64 {
    0.75 * kerf_mm
}

/// Without the last digits of a sum, for a reply: 0.225 and not 0.22499999999999998.
fn short(mm: f64) -> f64 {
    (mm * 1e6).round() / 1e6
}

/// Why a sheet has no skeleton cuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NoCuts {
    /// The sheet is a remnant with an outline that is no rectangle.
    Remnant,
    /// Parts cover every line from edge to edge.
    NoScrap,
}

/// The cuts of one sheet.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct SheetCuts {
    pub sheet_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_cuts: Option<NoCuts>,
    /// The largest piece that the lines leave. What an offcut line cuts off is not divided.
    pub piece_width_mm: f64,
    pub piece_height_mm: f64,
    /// Number of cuts: every part that a line meets divides it.
    pub count: usize,
    /// Ends of each cut in mm, Y up.
    pub cuts_mm: Vec<[Point; 2]>,
    pub length_mm: f64,
    /// A defect stops a line, and the skeleton stays joined there.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[schemars(default)]
    pub defect_in_the_way: bool,
}

impl SheetCuts {
    /// The cuts as open contours in mm, for `export::ReviewPaths::skeleton`.
    pub fn contours(&self) -> impl Iterator<Item = Contour> {
        self.cuts_mm.iter().map(|&[start, to]| Contour {
            start,
            segments: vec![Segment::Line { to }],
        })
    }
}

/// The skeleton cuts of a layout.
#[derive(Clone, Debug, Serialize, JsonSchema)]
pub struct Plan {
    pub direction: Direction,
    pub pieces: u32,
    /// The width of the cut that the distance is for.
    pub kerf_mm: f64,
    /// The distance kept from parts and defects.
    pub gap_mm: f64,
    /// Real widths of cut that this distance is right for. A wider cut goes into the parts, a
    /// narrower one can leave the scrap joined at them.
    pub kerf_range_mm: [f64; 2],
    /// One entry for each sheet of the layout, in its order.
    pub sheets: Vec<SheetCuts>,
}

impl Plan {
    pub fn sheet(&self, id: &str) -> Option<&SheetCuts> {
        self.sheets.iter().find(|s| s.sheet_id == id)
    }

    /// Whether the skeleton of this sheet is cut up, so that only what an offcut line cuts
    /// off is left of it.
    pub fn breaks_up(&self, sheet_id: &str) -> bool {
        self.sheet(sheet_id).is_some_and(|s| s.count > 0)
    }

    /// Without the cuts one by one, for a reply that somebody reads: a large order has hundreds.
    pub fn brief(&self) -> serde_json::Result<serde_json::Value> {
        let mut plan = serde_json::to_value(self)?;
        for sheet in plan["sheets"].as_array_mut().into_iter().flatten() {
            sheet.as_object_mut().map(|s| s.remove("cuts_mm"));
        }
        Ok(plan)
    }
}

/// A few sentences for a person: what the cuts leave, for which width of cut, and which
/// sheets have none. Sheets that are already cut get no files, and no word here.
pub fn note(plan: Option<&Plan>, cut: &[String]) -> String {
    let Some(plan) = plan else {
        return String::new();
    };
    let size = |v: f64| format!("{}", (v * 1000.0).round() / 1000.0);
    let side = |v: f64| format!("{}", (v * 10.0).round() / 10.0);
    let sheets = || plan.sheets.iter().filter(|s| !cut.contains(&s.sheet_id));
    let named = |list: Vec<&SheetCuts>| {
        let names = list.iter().take(6).map(|s| s.sheet_id.as_str());
        let more = if list.len() > 6 { " and others" } else { "" };
        names.collect::<Vec<_>>().join(", ") + more
    };
    let mut note = String::new();
    let mut kinds: Vec<(String, Vec<&SheetCuts>)> = vec![];
    for sheet in sheets().filter(|s| s.count > 0) {
        let piece = [sheet.piece_width_mm, sheet.piece_height_mm].map(side);
        let piece = piece.join(" × ");
        match kinds.iter_mut().find(|(kind, _)| *kind == piece) {
            Some((_, list)) => list.push(sheet),
            None => kinds.push((piece, vec![sheet])),
        }
    }
    if !kinds.is_empty() {
        for (piece, list) in kinds {
            note += &format!(
                " The skeleton cuts divide the scrap of {} into {} pieces of up to {piece} mm.",
                named(list),
                plan.pieces
            );
        }
        let ([least, most], [kerf, gap]) = (plan.kerf_range_mm, [plan.kerf_mm, plan.gap_mm]);
        note += &format!(
            " They are for a cut {} mm wide and end {} mm before the parts.",
            size(kerf),
            size(gap)
        );
        note += &if least > kerf {
            format!(
                " The import tolerance is too coarse for that: the scrap can stay joined at curved parts. Import the \
                 drawings with a finer one. A cut wider than {} mm goes into the parts.",
                size(most)
            )
        } else {
            format!(
                " Tell Nestbolt the width of your cut if it is not {} to {} mm: a wider one goes into the parts, a \
                 narrower one can leave the scrap in one piece.",
                size(least),
                size(most)
            )
        };
    }
    let stopped: Vec<_> = sheets().filter(|s| s.defect_in_the_way).collect();
    if !stopped.is_empty() {
        note += &format!(
            " A defect stops a skeleton cut on {}: the skeleton stays joined there.",
            named(stopped)
        );
    }
    for (why, reason) in [
        (NoCuts::Remnant, "the sheet has an outline of its own"),
        (NoCuts::NoScrap, "no scrap lies on their lines"),
    ] {
        let none: Vec<_> = sheets().filter(|s| s.no_cuts == Some(why)).collect();
        if !none.is_empty() {
            note += &format!(" No skeleton cuts on {}: {reason}.", named(none));
        }
    }
    note
}

/// Where the line on which coordinate `across` is `at` runs inside the rings of some
/// polygons, as intervals of the other coordinate. Corners on the line count as on its
/// lower side or on its upper one, so that two answers differ where an edge lies on it.
fn inside(polygons: &[Polygon], across: usize, at: f64, lower: bool) -> Vec<[f64; 2]> {
    let along = 1 - across;
    let below = |p: &Point| p[across] < at || (lower && p[across] == at);
    let mut inside = vec![];
    for polygon in polygons {
        let rings = std::iter::once(&polygon.outer).chain(&polygon.holes);
        let mut crossed: Vec<f64> = rings
            .flat_map(|ring| {
                let next = ring.iter().cycle().skip(1);
                ring.iter().zip(next).filter_map(|(a, b)| {
                    let part = (at - a[across]) / (b[across] - a[across]);
                    (below(a) != below(b)).then(|| a[along] + (b[along] - a[along]) * part)
                })
            })
            .collect();
        crossed.sort_by(f64::total_cmp);
        inside.extend(crossed.as_chunks::<2>().0);
    }
    inside
}

/// What is left of some intervals without others.
fn without(free: Vec<[Um; 2]>, mut blocked: Vec<[Um; 2]>) -> Vec<[Um; 2]> {
    blocked.sort_unstable();
    let mut left = vec![];
    for [mut from, to] in free {
        // What lies beyond an interval takes nothing from it.
        for &[low, high] in blocked.iter().take_while(|b| b[0] < to) {
            if low > from {
                left.push([from, low]);
            }
            from = from.max(high);
        }
        if from < to {
            left.push([from, to]);
        }
    }
    left
}

fn common(a: &[[Um; 2]], b: &[[Um; 2]]) -> Vec<[Um; 2]> {
    let pairs = a.iter().flat_map(|a| b.iter().map(move |b| (a, b)));
    pairs
        .map(|(a, b)| [a[0].max(b[0]), a[1].min(b[1])])
        .filter(|[from, to]| from < to)
        .collect()
}

/// A shape in millimetres, and how far the cuts stay away from it.
type Keepout = (Footprint, f64);

/// Those that one of the lines comes near to, grown by their distance.
fn grown(keepouts: &[Keepout], across: usize, at: &[Um]) -> Result<Vec<Vec<Polygon>>> {
    let met = |(shape, reach): &&Keepout| {
        let bounds = shape.bounds();
        let (low, high) = (bounds[across] - reach, bounds[across + 2] + reach);
        // A little more, for the envelope lies outside the exact distance.
        let (low, high) = (low - 0.1, high + 0.1);
        at.iter().any(|&y| (low..=high).contains(&(y as f64 / UM)))
    };
    (keepouts.iter().filter(met))
        .map(|(shape, reach)| shape.expand(*reach)?.polygons())
        .collect()
}

fn blocked(grown: &[Vec<Polygon>], across: usize, at: f64) -> Vec<[Um; 2]> {
    let met = grown
        .iter()
        .flat_map(|polygons| [true, false].map(|lower| inside(polygons, across, at, lower)));
    met.flatten()
        .map(|[low, high]| [(low * UM).floor() as Um, (high * UM).ceil() as Um])
        .collect()
}

/// What the request knows besides the layout.
pub(crate) struct Known<'a> {
    /// The width of the cut of leads or common lines, or 0.
    pub kerf_mm: f64,
    /// How far a drawn curve can lie outside the polygon of its part.
    pub tolerance_mm: f64,
    /// The drawn curves, where the files are written from them.
    pub outlines: &'a HashMap<String, Outline>,
    pub offcut_lines: &'a [Line],
}

/// The cuts of every sheet of a valid layout.
pub(crate) fn plan_checked(
    job: &Job,
    layout: &Layout,
    options: Options,
    known: &Known,
) -> Result<Plan> {
    let kerf_mm = options.kerf(known.kerf_mm)?;
    let parts: BTreeMap<_, _> = job.parts.iter().map(|p| (p.id.as_str(), p)).collect();
    let scale = job.units.to_mm();
    let gap_mm = gap(kerf_mm);
    // A coarse polygon would hold the cuts back from its part, and the skeleton together, so
    // they go by the drawn curve. An outline that touches itself is none to the kernel: there
    // the polygon counts, which the import made from it.
    let drawn: BTreeMap<_, _> = (job.parts.iter())
        .filter(|p| known.tolerance_mm > FINE_MM && p.geometry.len() == 1)
        .filter_map(|p| {
            let ring = known.outlines.get(&p.id)?.outer.flatten(FINE_MM).ok()?;
            let ring: Vec<Point> = ring.iter().map(|p| p.map(|v| v / scale)).collect();
            Some((p.id.as_str(), ring))
        })
        .collect();
    let mut error_mm = known.tolerance_mm.min(FINE_MM);
    let across = match options.direction {
        Direction::Horizontal => 1,
        Direction::Vertical => 0,
    };
    let solid = |outer: &Vec<Point>, place: RigidTransform| -> Result<Footprint> {
        let polygon = Polygon {
            outer: outer.clone(),
            holes: vec![],
        };
        // Coordinates are millimetres already, whatever unit the job is in.
        Ok(Footprint::new(&polygon, job.units, place)?.with_units(Units::Mm))
    };
    let mut sheets = vec![];
    for sheet in &layout.sheets {
        let stock = (job.stocks.iter().find(|s| s.id == sheet.stock_id))
            .with_context(|| format!("unknown stock {}", sheet.stock_id))?;
        let line = (known.offcut_lines.iter()).find(|l| l.sheet_id == sheet.id);
        let mut cuts = SheetCuts {
            sheet_id: sheet.id.clone(),
            no_cuts: None,
            piece_width_mm: 0.0,
            piece_height_mm: 0.0,
            count: 0,
            cuts_mm: vec![],
            length_mm: 0.0,
            defect_in_the_way: false,
        };
        if !offcut_line::is_rectangle(stock, job.units)? {
            cuts.no_cuts = Some(NoCuts::Remnant);
            sheets.push(cuts);
            continue;
        }
        // The side of an offcut line that is not kept.
        let size = [stock.width * scale, stock.height * scale];
        let whole = rectangle(0.0, 0.0, size[0], size[1]);
        let mut used = Some(Footprint::new(&whole, Units::Mm, Default::default())?);
        let mut kept = vec![];
        for piece in line.iter().flat_map(|l| &l.pieces) {
            let polygon = Polygon {
                outer: piece.outline_mm.clone(),
                holes: vec![],
            };
            let piece = Footprint::new(&polygon, Units::Mm, Default::default())?;
            used = used.map(|u| u.subtract(&piece)).transpose()?.flatten();
            kept.push(piece);
        }
        let used = used.context("the offcut line leaves nothing of the sheet")?;
        let (bounds, used) = (used.bounds(), used.polygons()?);
        let um = |v: f64| (v * UM).round() as Um;
        let [low, high] = [bounds[across], bounds[across + 2]].map(um);
        let n = Um::from(options.pieces);
        let at: Vec<Um> = (1..n)
            .map(|k| low + ((high - low) * k + n / 2) / n)
            .collect();

        let mut shapes = vec![];
        for p in layout.placements.iter().filter(|p| p.sheet_id == sheet.id) {
            let part = (parts.get(p.part_id.as_str()))
                .with_context(|| format!("unknown part {}", p.part_id))?;
            let curve = drawn.get(p.part_id.as_str());
            if let Some(shape) = curve.and_then(|ring| solid(ring, p.transform).ok()) {
                shapes.push((shape, gap_mm + FINE_MM));
                continue;
            }
            error_mm = error_mm.max(known.tolerance_mm);
            // Outer outlines only: what lies in a window falls out by itself.
            for polygon in &part.geometry {
                let shape = solid(&polygon.outer, p.transform)?;
                shapes.push((shape, gap_mm + known.tolerance_mm));
            }
        }
        let defects = (stock.defects.iter())
            .map(|d| {
                Ok((
                    solid(&d.outer, RigidTransform::default())?,
                    gap_mm + error_mm,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        let (near, flaws) = (grown(&shapes, across, &at)?, grown(&defects, across, &at)?);
        for &at in &at {
            let y = at as f64 / UM;
            let side = |lower| -> Vec<[Um; 2]> {
                let inside = inside(&used, across, y, lower);
                inside.into_iter().map(|ends| ends.map(um)).collect()
            };
            let scrap = without(common(&side(true), &side(false)), blocked(&near, across, y));
            let free = without(scrap.clone(), blocked(&flaws, across, y));
            let length = |list: &[[Um; 2]]| list.iter().map(|[a, b]| b - a).sum::<Um>();
            cuts.defect_in_the_way |= length(&scrap) - length(&free) > SHORTEST;
            for ends in free.into_iter().filter(|[a, b]| b - a >= SHORTEST) {
                cuts.cuts_mm.push(ends.map(|x| {
                    let mut point = [x as f64 / UM; 2];
                    point[across] = y;
                    point
                }));
            }
        }
        shapes.extend(defects);
        check(&cuts, &shapes, &kept)?;
        cuts.count = cuts.cuts_mm.len();
        // An empty sum is -0.0.
        cuts.length_mm = cuts.contours().map(|c| c.length()).sum::<f64>() + 0.0;
        if cuts.cuts_mm.is_empty() && !cuts.defect_in_the_way {
            cuts.no_cuts = Some(NoCuts::NoScrap);
        }
        let mut piece = [bounds[2] - bounds[0], bounds[3] - bounds[1]];
        piece[across] /= f64::from(options.pieces);
        [cuts.piece_width_mm, cuts.piece_height_mm] = piece;
        sheets.push(cuts);
    }
    Ok(Plan {
        direction: options.direction,
        pieces: options.pieces,
        kerf_mm,
        gap_mm: short(gap_mm),
        kerf_range_mm: [gap_mm + error_mm, 2.0 * gap_mm].map(short),
        sheets,
    })
}

/// The finished cuts against the outlines themselves, with the independent geometry kernel:
/// each, as a band of 2 µm, keeps its distance from every part and defect of the sheet, also
/// from those that no line was thought to come near, and stays out of what the offcut line
/// cuts off.
fn check(cuts: &SheetCuts, keepouts: &[Keepout], kept: &[Footprint]) -> Result<()> {
    for [a, b] in &cuts.cuts_mm {
        let half = |i: usize| if a[i] == b[i] { 0.001 } else { 0.0 };
        let [x, y] = [0, 1].map(|i| a[i].min(b[i]) - half(i));
        let [w, h] = [0, 1].map(|i| (a[i] - b[i]).abs() + 2.0 * half(i));
        let band = Footprint::new(&rectangle(x, y, w, h), Units::Mm, Default::default())?;
        for (shape, reach) in keepouts {
            let pair = band.compare(shape, reach - NOISE_MM)?;
            ensure!(
                pair.overlap_area == 0.0 && !pair.clearance_violation,
                "a skeleton cut on {} comes too near to a part or defect",
                cuts.sheet_id
            );
        }
        for piece in kept {
            ensure!(
                band.compare(piece, 0.0)?.overlap_area < 1e-3 * NOISE_MM,
                "a skeleton cut on {} runs into the offcut",
                cuts.sheet_id
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_along_an_edge_is_neither_inside_nor_free() {
        let square = Polygon {
            outer: vec![[1.0, 1.0], [5.0, 1.0], [5.0, 4.0], [1.0, 4.0]],
            holes: vec![],
        };
        let polygons = std::slice::from_ref(&square);
        let at = |y, lower| inside(polygons, 1, y, lower);
        assert_eq!(at(2.0, true), [[1.0, 5.0]]);
        assert_eq!(at(2.0, false), [[1.0, 5.0]]);
        // The lower edge is inside by one reading and outside by the other.
        assert_eq!((at(1.0, true).len(), at(1.0, false).len()), (1, 0));
        assert_eq!((at(4.0, true).len(), at(4.0, false).len()), (0, 1));
        assert!(at(0.9, true).is_empty() && at(4.1, false).is_empty());
        assert_eq!(inside(polygons, 0, 2.0, true), [[1.0, 4.0]]);
    }

    #[test]
    fn intervals_lose_what_is_blocked() {
        let free = vec![[0, 100], [200, 300]];
        let blocked = vec![[90, 210], [20, 40], [30, 35], [250, 260]];
        assert_eq!(
            without(free.clone(), blocked),
            [[0, 20], [40, 90], [210, 250], [260, 300]]
        );
        assert_eq!(without(free.clone(), vec![[-5, 400]]), [[0; 2]; 0]);
        // A part on the right takes nothing from a gap on the left.
        assert_eq!(without(free.clone(), vec![[150, 180], [400, 500]]), free);
        assert_eq!(without(free.clone(), vec![]), free);
        assert_eq!(common(&free, &[[50, 250]]), [[50, 100], [200, 250]]);
    }

    /// The check is what stands between a fault in the code above and somebody's part: a cut
    /// that is 0.05 mm too long fails it, at a straight, a slanted and a round edge alike.
    #[test]
    fn a_cut_that_is_too_long_is_refused() {
        let round = |i: u32| {
            let (y, x) = (f64::from(i) * std::f64::consts::TAU / 200.0).sin_cos();
            [50.0 + 20.0 * x, 30.0 + 20.0 * y]
        };
        let shapes = [
            rectangle(30.0, 10.0, 40.0, 40.0).outer,
            // Its left edge leans 30 degrees from the line.
            vec![[30.0, 30.0], [64.64, 50.0], [80.0, 30.0], [30.0, 29.0]],
            (0..200).map(round).collect(),
        ];
        for outer in shapes {
            let holes = vec![];
            let drawn =
                Footprint::new(&Polygon { outer, holes }, Units::Mm, Default::default()).unwrap();
            let shape = [(drawn, 0.2)];
            let near = grown(&shape, 1, &[30_000]).unwrap();
            let [low, high] = blocked(&near, 1, 30.0)[0].map(|v| v as f64 / UM);
            let cut = |from: f64, to: f64| SheetCuts {
                sheet_id: "sheet-0".into(),
                no_cuts: None,
                piece_width_mm: 100.0,
                piece_height_mm: 30.0,
                count: 1,
                cuts_mm: vec![[[from, 30.0], [to, 30.0]]],
                length_mm: to - from,
                defect_in_the_way: false,
            };
            let refused = |from, to| {
                let why = check(&cut(from, to), &shape, &[]).err();
                why.is_some_and(|why| why.to_string().contains("comes too near"))
            };
            assert!(!refused(0.0, low) && !refused(high, 100.0));
            assert!(refused(0.0, low + 0.05) && refused(high - 0.05, 100.0));
            assert!(refused(0.0, 100.0), "through the part");
        }
        let kept = Footprint::new(
            &rectangle(0.0, 50.0, 100.0, 50.0),
            Units::Mm,
            Default::default(),
        );
        let kept = [kept.unwrap()];
        let upright = |to: f64| {
            let cut = SheetCuts {
                sheet_id: "sheet-0".into(),
                no_cuts: None,
                piece_width_mm: 50.0,
                piece_height_mm: 50.0,
                count: 1,
                cuts_mm: vec![[[50.0, 0.0], [50.0, to]]],
                length_mm: to,
                defect_in_the_way: false,
            };
            check(&cut, &[], &kept)
        };
        assert!(upright(50.0).is_ok());
        let why = upright(50.1).unwrap_err().to_string();
        assert!(why.contains("runs into the offcut"), "{why}");
    }

    /// Grouped parts come as several pieces, each with an outline of its own.
    #[test]
    fn every_piece_of_a_part_is_kept_out() {
        use nestbolt_validator::job::{Mode, Part, Placement, Rotations, Sheet, Stock};
        let job = Job {
            version: 1,
            name: "pieces".into(),
            units: Units::Mm,
            parts: vec![Part {
                id: "pair".into(),
                quantity: 1,
                geometry: vec![
                    rectangle(0.0, 0.0, 50.0, 80.0),
                    rectangle(120.0, 0.0, 60.0, 80.0),
                ],
                rotations: Rotations::List { degrees: vec![0.0] },
                allow_mirror: false,
                priority: 1.0,
            }],
            stocks: vec![Stock {
                id: "sheet".into(),
                width: 300.0,
                height: 100.0,
                count: None,
                margins: Default::default(),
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
                stock_id: "sheet".into(),
            }],
            placements: vec![Placement {
                part_id: "pair".into(),
                copy_index: 0,
                sheet_id: "sheet-0".into(),
                transform: RigidTransform {
                    translation: [10.0, 10.0],
                    ..Default::default()
                },
            }],
        };
        let known = Known {
            kerf_mm: 0.0,
            tolerance_mm: 0.0,
            outlines: &HashMap::new(),
            offcut_lines: &[],
        };
        let options = Options {
            pieces: 2,
            kerf_mm: Some(4.0),
            ..Options::default()
        };
        let plan = plan_checked(&job, &layout, options, &known).unwrap();
        let ends = |cut: &[Point; 2]| cut.map(|p| p[0].round());
        let cuts: Vec<_> = plan.sheets[0].cuts_mm.iter().map(ends).collect();
        assert_eq!(cuts, [[0.0, 7.0], [63.0, 127.0], [193.0, 300.0]]);
    }

    #[test]
    fn a_change_leaves_the_rest_as_the_run_has_it() {
        let run = Options {
            direction: Direction::Vertical,
            pieces: 6,
            kerf_mm: Some(1.5),
        };
        let now = |change: serde_json::Value, run| {
            let change: Change = serde_json::from_value(change).unwrap();
            let now = change.of(run);
            (now.direction, now.pieces, now.kerf_mm)
        };
        use Direction::{Horizontal, Vertical};
        let change = |change| now(change, Some(run));
        assert_eq!(
            change(serde_json::json!({"pieces": 3})),
            (Vertical, 3, Some(1.5))
        );
        assert_eq!(
            change(serde_json::json!({"kerf_mm": 2.0})),
            (Vertical, 6, Some(2.0))
        );
        let turned = serde_json::json!({"direction": "horizontal"});
        assert_eq!(change(turned), (Horizontal, 6, Some(1.5)));
        // A run without cuts has the usual ones.
        assert_eq!(now(serde_json::json!({}), None), (Horizontal, 4, None));
    }

    #[test]
    fn the_kerf_is_the_one_that_the_request_names() {
        let kerf = |kerf_mm, known| {
            let options = Options {
                kerf_mm,
                ..Options::default()
            };
            options.kerf(known).ok()
        };
        assert_eq!(kerf(None, 0.0), Some(0.3));
        assert_eq!(kerf(None, 1.5), Some(1.5));
        assert_eq!(kerf(Some(0.2), 0.0), Some(0.2));
        assert_eq!(kerf(Some(1.5), 1.5), Some(1.5));
        assert_eq!(
            kerf(Some(0.3), 1.5),
            None,
            "half a millimetre into the part"
        );
        assert_eq!((kerf(None, 0.01), kerf(None, 30.0)), (None, None));
    }
}
