//! Cuts that break up the skeleton, the scrap between the parts, on layer SKELETON.
//!
//! Straight cuts at even distances across the whole sheet, minus the parts. They are worked
//! out from the finished layout and change nothing in it. Lead-ins don't stop them: a lead
//! lies in the scrap, and its slot would be a neck that holds the skeleton together.
//! Ends are on whole micrometres.
use std::collections::BTreeMap;

use anyhow::{Context, Result, ensure};
use nestbolt_validator::{
    Footprint, Polygon, RigidTransform, Units,
    job::{Job, Layout, Metrics, Report, rectangle},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    curves::{Contour, Point, Segment},
    offcut_line::{self, Line},
};

/// What the check of a finished cut forgives, in mm.
const NOISE_MM: f64 = 0.01;
/// Shorter cuts are left out: 0.01 mm.
const SHORTEST: Um = 10;
/// The distance without a known kerf.
const GAP_MM: f64 = 0.2;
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
    /// Distance from parts and defects in mm, 0.05 to 10. Without it: three quarters of the
    /// kerf of `lead_in` or `common_line`, or 0.2 where there is none. Never less than half
    /// of that kerf.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gap_mm: Option<f64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            direction: Direction::Horizontal,
            pieces: 4,
            gap_mm: None,
        }
    }
}

impl Options {
    pub fn validate(self) -> Result<()> {
        ensure!(
            (2..=50).contains(&self.pieces),
            "skeleton_cuts pieces must be from 2 to 50"
        );
        ensure!(
            self.gap_mm.is_none_or(|gap| (0.05..=10.0).contains(&gap)),
            "skeleton_cuts gap_mm must be from 0.05 to 10 mm"
        );
        Ok(())
    }

    /// The distance to keep. Nearer than half of the kerf, the end of a cut reaches into the
    /// part. At three quarters it meets the part's own cut, whether the machine puts that
    /// beside the outline or centres it on the line.
    fn gap(self, kerf_mm: f64) -> f64 {
        let own = if kerf_mm > 0.0 {
            0.75 * kerf_mm
        } else {
            GAP_MM
        };
        self.gap_mm.unwrap_or(own).max(0.5 * kerf_mm)
    }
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
    /// The distance kept from parts and defects.
    pub gap_mm: f64,
    /// Width of cut that this distance is right for. A wider cut reaches into the parts, a
    /// narrower one can leave the skeleton joined at them.
    pub kerf_range_mm: [f64; 2],
    /// The distance is at least 1.5 times the kerf that the request names: every cut ends
    /// short of the parts' own cuts, and the skeleton stays in one piece.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stays_joined: bool,
    /// The layout's metrics when nothing is kept of a sheet with skeleton cuts but what an
    /// offcut line cuts off. Layouts are still compared by their own metrics.
    pub metrics: Option<Metrics>,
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
    let gap = size(plan.gap_mm);
    if plan.stays_joined && !kinds.is_empty() {
        note += &format!(
            " The skeleton cuts end {gap} mm before the parts. That is 1.5 times the kerf or more, so the \
             skeleton stays in one piece: three quarters of the kerf is right."
        );
    } else if !kinds.is_empty() {
        for (piece, list) in kinds {
            note += &format!(
                " The skeleton cuts divide {} into {} pieces of up to {piece} mm.",
                named(list),
                plan.pieces
            );
        }
        let [least, most] = plan.kerf_range_mm.map(size);
        note += &format!(
            " They end {gap} mm before the parts, which is right for a cut {least} to {most} mm wide. A wider \
             one would reach into the parts: three quarters of its width is a good distance."
        );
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
        inside.extend(crossed.chunks_exact(2).map(|ends| [ends[0], ends[1]]));
    }
    inside
}

/// What is left of some intervals without others.
fn without(free: Vec<[Um; 2]>, mut blocked: Vec<[Um; 2]>) -> Vec<[Um; 2]> {
    blocked.sort_unstable();
    let mut left = vec![];
    for [mut from, to] in free {
        for &[low, high] in &blocked {
            if low > from && low < to {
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

/// A shape that the cuts stay out of, and the same one grown by the distance.
struct Keepout {
    drawn: Footprint,
    grown: Vec<Polygon>,
}

/// The shapes that one of the lines comes near to.
fn keepouts(shapes: Vec<Footprint>, reach: f64, across: usize, at: &[Um]) -> Result<Vec<Keepout>> {
    let met = |shape: &Footprint| {
        let bounds = shape.bounds();
        let (low, high) = (bounds[across] - reach, bounds[across + 2] + reach);
        // A little more, for the envelope lies outside the exact distance.
        let (low, high) = (low - 0.1, high + 0.1);
        at.iter().any(|&y| (low..=high).contains(&(y as f64 / UM)))
    };
    (shapes.into_iter().filter(met))
        .map(|drawn| {
            Ok(Keepout {
                grown: drawn.expand(reach)?.polygons()?,
                drawn,
            })
        })
        .collect()
}

fn blocked(keepouts: &[Keepout], across: usize, at: f64) -> Vec<[Um; 2]> {
    let met = keepouts
        .iter()
        .flat_map(|k| [true, false].map(|lower| inside(&k.grown, across, at, lower)));
    met.flatten()
        .map(|[low, high]| [(low * UM).floor() as Um, (high * UM).ceil() as Um])
        .collect()
}

/// What the request knows besides the layout.
pub(crate) struct Known<'a> {
    /// The width of the cut, or 0.
    pub kerf_mm: f64,
    /// How far a drawn curve can lie outside the polygon of its part.
    pub tolerance_mm: f64,
    pub offcut_lines: &'a [Line],
}

/// The cuts of every sheet of a layout that `report` found valid.
pub(crate) fn plan_checked(
    job: &Job,
    layout: &Layout,
    report: &Report,
    options: Options,
    known: &Known,
) -> Result<Plan> {
    options.validate()?;
    let parts: BTreeMap<_, _> = job.parts.iter().map(|p| (p.id.as_str(), p)).collect();
    let scale = job.units.to_mm();
    let gap_mm = options.gap(known.kerf_mm);
    let reach = gap_mm + known.tolerance_mm;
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
            // Outer outlines only: what lies in a window falls out by itself.
            for polygon in &part.geometry {
                shapes.push(solid(&polygon.outer, p.transform)?);
            }
        }
        let defects = (stock.defects.iter())
            .map(|d| solid(&d.outer, RigidTransform::default()))
            .collect::<Result<Vec<_>>>()?;
        let shapes = keepouts(shapes, reach, across, &at)?;
        let defects = keepouts(defects, reach, across, &at)?;
        for &at in &at {
            let y = at as f64 / UM;
            let side = |lower| -> Vec<[Um; 2]> {
                let inside = inside(&used, across, y, lower);
                inside.into_iter().map(|ends| ends.map(um)).collect()
            };
            let scrap = without(
                common(&side(true), &side(false)),
                blocked(&shapes, across, y),
            );
            let free = without(scrap.clone(), blocked(&defects, across, y));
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
        check(&cuts, &shapes, &defects, &kept, reach)?;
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
    let mut plan = Plan {
        direction: options.direction,
        pieces: options.pieces,
        gap_mm,
        kerf_range_mm: [gap_mm, 2.0 * gap_mm],
        stays_joined: known.kerf_mm > 0.0 && gap_mm >= 1.5 * known.kerf_mm - 1e-9,
        metrics: None,
        sheets,
    };
    plan.metrics = (report.metrics.as_ref()).map(|m| as_cut(m, job, layout, &plan, known));
    Ok(plan)
}

/// The finished cuts against the outlines themselves, with the independent geometry kernel:
/// each, as a band of 2 µm, keeps its distance from parts and defects and stays out of what
/// the offcut line cuts off.
fn check(
    cuts: &SheetCuts,
    parts: &[Keepout],
    defects: &[Keepout],
    kept: &[Footprint],
    reach: f64,
) -> Result<()> {
    for [a, b] in &cuts.cuts_mm {
        let half = |i: usize| if a[i] == b[i] { 0.001 } else { 0.0 };
        let [x, y] = [0, 1].map(|i| a[i].min(b[i]) - half(i));
        let [w, h] = [0, 1].map(|i| (a[i] - b[i]).abs() + 2.0 * half(i));
        let band = Footprint::new(&rectangle(x, y, w, h), Units::Mm, Default::default())?;
        for shape in parts.iter().chain(defects) {
            let pair = band.compare(&shape.drawn, reach - NOISE_MM)?;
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

/// The metrics when of each sheet with skeleton cuts only what its offcut line cuts off is
/// kept. As in the validator, one sheet's offcut counts: the largest.
fn as_cut(metrics: &Metrics, job: &Job, layout: &Layout, plan: &Plan, known: &Known) -> Metrics {
    let mut metrics = metrics.clone();
    let last = metrics.last_sheet_id.clone().unwrap_or_default();
    if !plan.breaks_up(&last) {
        return metrics;
    }
    let pieces = (layout.sheets.iter())
        .filter(|s| plan.breaks_up(&s.id))
        .filter_map(|s| {
            let line = known.offcut_lines.iter().find(|l| l.sheet_id == s.id)?;
            let area = line.pieces.iter().map(|p| p.area_mm2).sum::<f64>();
            let height = line.pieces.iter().map(|p| p.height_mm).fold(0.0, f64::max);
            (area > 0.0).then_some((s, area, height))
        });
    let largest = pieces.reduce(|a, b| if b.1 > a.1 { b } else { a });
    let (sheet, area, height) = match largest {
        Some((sheet, area, height)) => (sheet.id.clone(), area, height),
        None => (last, 0.0, 0.0),
    };
    let before = metrics.material_area;
    metrics.trailing_offcut_area = area;
    metrics.material_area = (metrics.full_stock_area - area).max(0.0);
    if before > 0.0 {
        metrics.normalized_material *= metrics.material_area / before;
    }
    if metrics.material_area > 0.0 {
        metrics.utilization = metrics.placed_area / metrics.material_area;
    }
    let stock = (layout.sheets.iter().find(|s| s.id == sheet))
        .and_then(|s| job.stocks.iter().find(|stock| stock.id == s.stock_id));
    metrics.last_sheet_used_height =
        stock.map_or(0.0, |s| (s.height - height / job.units.to_mm()).max(0.0));
    metrics.last_sheet_id = Some(sheet);
    metrics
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
            let reach = 0.2;
            let shape = keepouts(vec![drawn], reach, 1, &[30_000]).unwrap();
            let [low, high] = blocked(&shape, 1, 30.0)[0].map(|v| v as f64 / UM);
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
                let why = check(&cut(from, to), &shape, &[], &[], reach).err();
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
            check(&cut, &[], &[], &kept, 0.2)
        };
        assert!(upright(50.0).is_ok());
        let why = upright(50.1).unwrap_err().to_string();
        assert!(why.contains("runs into the offcut"), "{why}");
    }

    #[test]
    fn the_distance_follows_the_kerf() {
        let gap = |gap_mm, kerf| {
            let options = Options {
                gap_mm,
                ..Options::default()
            };
            options.gap(kerf)
        };
        assert_eq!(gap(None, 0.0), 0.2);
        assert_eq!(gap(None, 1.5), 1.125);
        assert_eq!(gap(Some(0.3), 0.2), 0.3);
        assert_eq!(gap(Some(0.3), 1.5), 0.75, "never into the part");
    }
}
