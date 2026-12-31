//! Bounding-rectangle packing for near-rectangular parts, such as finger-jointed
//! box panels, whose good layouts (rows and bands of upright panels) point-wise
//! constructors and local separation reach slowly. MaxRects places copies in a
//! deterministic first layout, then random orders, rules and orientations try
//! one sheet fewer, then ever shorter last sheets, until a deterministic budget
//! of operations is spent. The wall-clock sheet search can also stagger long
//! L sections or pair opposing tapers. Callers independently check the individual
//! outlines before using a layout.
use nestbolt_validator::{
    RigidTransform,
    job::{Job, Layout, Mode, Placement, Rotations, Sheet},
};
use rand::{RngExt, SeedableRng, rngs::Xoshiro256PlusPlus, seq::SliceRandom};

mod angles;
mod pairs;

/// Work with the short sheet axis first, regardless of stock orientation.
fn axes([x, y]: [f64; 2], swap: bool) -> [f64; 2] {
    if swap { [y, x] } else { [x, y] }
}

/// Quarter turns allowed by a part's rotation rule.
pub(crate) fn quarter_turns(rotations: &Rotations) -> Vec<f64> {
    let on_grid = |a: f64, step: f64| ((a / step).round() * step - a).abs() < 1e-9;
    [0.0, 90.0, 180.0, 270.0]
        .into_iter()
        .filter(|&a| match rotations {
            Rotations::Free => true,
            Rotations::Step { degrees } => on_grid(a, *degrees),
            Rotations::List { degrees } => degrees
                .iter()
                .any(|d| ((d - a).rem_euclid(360.0)).min((a - d).rem_euclid(360.0)) < 1e-9),
        })
        .collect()
}

/// Bounding box `[min_x, min_y, max_x, max_y]` of a part's outers rotated by `degrees`.
fn bounds(outers: &[&Vec<[f64; 2]>], degrees: f64) -> [f64; 4] {
    let (s, c) = degrees.to_radians().sin_cos();
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for &[x, y] in outers.iter().flat_map(|o| o.iter()) {
        let (u, v) = (x * c - y * s, x * s + y * c);
        b = [b[0].min(u), b[1].min(v), b[2].max(u), b[3].max(v)];
    }
    b
}

/// One part copy and its allowed orientations with distinct boxes, flattest first.
#[derive(Clone)]
struct Item<'a> {
    part: &'a str,
    copy: u32,
    orientations: Vec<(f64, [f64; 4])>,
}

impl Item<'_> {
    /// Reverse a permitted orientation, keeping the original drawing origin.
    fn half_turn(&mut self) {
        let (angle, b) = &mut self.orientations[0];
        *angle = (*angle + 180.0) % 360.0;
        *b = [-b[2], -b[3], -b[0], -b[1]];
    }

    fn size(&self, o: usize) -> (f64, f64) {
        let b = self.orientations[o].1;
        (b[2] - b[0], b[3] - b[1])
    }
}

/// A rectangle in a sheet's usable frame. Placed rectangles and the sheet are
/// both inflated by the gap on their top and right, so touching means apart.
#[derive(Clone, Copy, PartialEq)]
struct Rect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Rect {
    fn contains(&self, o: &Rect) -> bool {
        self.x <= o.x
            && self.y <= o.y
            && self.x + self.w >= o.x + o.w
            && self.y + self.h >= o.y + o.h
    }

    fn overlaps(&self, o: &Rect) -> bool {
        o.x < self.x + self.w && self.x < o.x + o.w && o.y < self.y + self.h && self.y < o.y + o.h
    }
}

#[derive(Clone, Copy)]
enum Rule<'a> {
    BottomLeft,
    ShortSide,
    Area,
    /// Fit long parts first, then fill gaps on any sheet before extending a row.
    KeepEnd {
        along_x: bool,
        expired: &'a dyn Fn() -> bool,
    },
}

/// Per item: (sheet, orientation, x, y) in the usable frame.
type Packing = Vec<(usize, usize, f64, f64)>;

struct Packer<'a> {
    items: Vec<Item<'a>>,
    gap: f64,
    width: f64,
    operations: u64,
    budget: u64,
}

impl Packer<'_> {
    /// MaxRects, first fitting sheet unless preserving end strips. `forced`
    /// restricts an item to one orientation when that fits anywhere. `None`
    /// when an item is left over or the budget runs out.
    fn pack(
        &mut self,
        order: &[usize],
        forced: &[Option<usize>],
        heights: &[f64],
        rule: Rule<'_>,
    ) -> Option<Packing> {
        let free = heights
            .iter()
            .map(|&h| {
                vec![Rect {
                    x: 0.0,
                    y: 0.0,
                    w: self.width + self.gap,
                    h: h + self.gap,
                }]
            })
            .collect();
        self.fill(order, forced, heights, rule, free)
    }

    /// Fill the given free rectangles, including their top and right gap.
    /// Only the slots named by `order` are populated.
    fn fill(
        &mut self,
        order: &[usize],
        forced: &[Option<usize>],
        heights: &[f64],
        rule: Rule<'_>,
        mut free: Vec<Vec<Rect>>,
    ) -> Option<Packing> {
        let mut placed = vec![(0, 0, 0.0, 0.0); self.items.len()];
        let mut ends = match rule {
            Rule::KeepEnd { .. } => vec![0.0_f64; heights.len()],
            _ => Vec::new(),
        };
        for &index in order {
            let item = &self.items[index];
            let across_sheets = match rule {
                Rule::KeepEnd { expired, .. } => {
                    if expired() {
                        return None;
                    }
                    let (w, h) = item.size(0);
                    w.max(h) <= self.width.min(*heights.first()?)
                }
                _ => false,
            };
            let all: Vec<usize> = (0..item.orientations.len()).collect();
            let mut spot: Option<((f64, f64), usize, usize, Rect)> = None;
            for choices in [forced[index].map(|o| vec![o]), Some(all)]
                .into_iter()
                .flatten()
            {
                for (sheet, rects) in free.iter().enumerate() {
                    for &o in &choices {
                        let (w, h) = item.size(o);
                        let (w, h) = (w + self.gap, h + self.gap);
                        for r in rects {
                            if r.w + 1e-9 < w || r.h + 1e-9 < h {
                                continue;
                            }
                            let score = match rule {
                                Rule::KeepEnd { along_x, .. } if across_sheets => {
                                    // Consume the least additional length. On a tie,
                                    // fill the sheet with less length left over.
                                    let end = if along_x { r.x + w } else { r.y + h };
                                    ((end - ends[sheet]).max(0.0), -ends[sheet])
                                }
                                Rule::BottomLeft | Rule::KeepEnd { .. } => (r.y + h, r.x),
                                Rule::ShortSide => ((r.w - w).min(r.h - h), (r.w - w).max(r.h - h)),
                                Rule::Area => (r.w * r.h - w * h, (r.w - w).min(r.h - h)),
                            };
                            if spot.is_none_or(|(s, ..)| score < s) {
                                spot = Some((
                                    score,
                                    sheet,
                                    o,
                                    Rect {
                                        x: r.x,
                                        y: r.y,
                                        w,
                                        h,
                                    },
                                ));
                            }
                        }
                    }
                    self.operations += (choices.len() * rects.len()) as u64;
                    if spot.is_some() && !across_sheets {
                        break;
                    }
                }
                if spot.is_some() {
                    break;
                }
            }
            let (_, sheet, o, used) = spot?;
            placed[index] = (sheet, o, used.x, used.y);
            if let Rule::KeepEnd { along_x, .. } = rule {
                let end = if along_x {
                    used.x + used.w
                } else {
                    used.y + used.h
                };
                ends[sheet] = ends[sheet].max(end);
            }
            let rects = &mut free[sheet];
            let mut split = Vec::with_capacity(rects.len() + 4);
            for r in rects.iter() {
                if !used.overlaps(r) {
                    split.push(*r);
                    continue;
                }
                if used.x > r.x {
                    split.push(Rect {
                        w: used.x - r.x,
                        ..*r
                    });
                }
                if used.x + used.w < r.x + r.w {
                    split.push(Rect {
                        x: used.x + used.w,
                        w: r.x + r.w - used.x - used.w,
                        ..*r
                    });
                }
                if used.y > r.y {
                    split.push(Rect {
                        h: used.y - r.y,
                        ..*r
                    });
                }
                if used.y + used.h < r.y + r.h {
                    split.push(Rect {
                        y: used.y + used.h,
                        h: r.y + r.h - used.y - used.h,
                        ..*r
                    });
                }
            }
            self.operations += (split.len() * split.len()) as u64;
            if self.operations > self.budget {
                return None;
            }
            *rects = split
                .iter()
                .enumerate()
                .filter(|&(i, r)| {
                    !split
                        .iter()
                        .enumerate()
                        .any(|(j, o)| j != i && o.contains(r) && (o != r || j < i))
                })
                .map(|(_, r)| *r)
                .collect();
        }
        Some(placed)
    }

    /// Sheets used and the last sheet's content height; lower is better.
    fn score(&self, packing: &Packing) -> (usize, f64) {
        let sheets = packing.iter().map(|p| p.0).max().map_or(0, |s| s + 1);
        let top = packing
            .iter()
            .zip(&self.items)
            .filter(|(p, _)| p.0 + 1 == sheets)
            .map(|(p, item)| p.3 + item.size(p.1).1)
            .fold(0.0, f64::max);
        (sheets, top)
    }
}

fn better(a: (usize, f64), b: (usize, f64)) -> bool {
    a.0 < b.0 || (a.0 == b.0 && a.1 < b.1 - 1e-9)
}

/// Copies with at least one permitted box inside the given usable frame.
fn fitting_items(job: &Job, width: f64, height: f64) -> Option<Vec<Item<'_>>> {
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let mut items = vec![];
    for part in job.parts.iter().filter(|p| p.quantity > 0) {
        let outers: Vec<_> = part.geometry.iter().map(|g| &g.outer).collect();
        let mut orientations: Vec<(f64, [f64; 4])> = vec![];
        for a in quarter_turns(&part.rotations) {
            let b = bounds(&outers, a);
            let (w, h) = (b[2] - b[0], b[3] - b[1]);
            let same = |o: &(f64, [f64; 4])| {
                ((o.1[2] - o.1[0]) - w).abs() < 1e-9 && ((o.1[3] - o.1[1]) - h).abs() < 1e-9
            };
            // Match Packer::pack's tolerance for quarter-turn roundoff.
            if w <= width + 1e-9 && h <= height + 1e-9 && !orientations.iter().any(same) {
                orientations.push((a, b));
            }
        }
        if orientations.is_empty() {
            return None;
        }
        orientations.sort_by(|a, b| (a.1[3] - a.1[1]).total_cmp(&(b.1[3] - b.1[1])));
        for copy in 0..part.quantity {
            items.push(Item {
                part: &part.id,
                copy,
                orientations: orientations.clone(),
            });
        }
    }
    Some(items)
}

/// Packer, usable bottom left and height for clear, single-size stock.
fn prepare(job: &Job, budget: u64) -> Option<(Packer<'_>, [f64; 2], f64)> {
    if job.mode != Mode::All || job.stocks.len() != 1 {
        return None;
    }
    let stock = &job.stocks[0];
    if !stock.outline.is_empty() || !stock.defects.is_empty() {
        return None;
    }
    let m = stock.margins;
    let scale = stock.width.max(stock.height);
    let gap = job.clearance + 1e-7 * scale;
    let frame = |edge: f64| {
        let (x0, y0) = (m.left + edge, m.bottom + edge);
        let width = stock.width - m.right - edge - x0;
        let height = stock.height - m.top - edge - y0;
        let items = fitting_items(job, width, height)?;
        Some((x0, y0, width, height, items))
    };
    // Keep the usual rounding reserve whenever every part has a fitting
    // orientation. An exact fit may need all the width inside the requested
    // edges. Decide this before packing, without changing the inter-part gap.
    let (x0, y0, width, height, items) =
        frame(job.edge_clearance + 1e-7 * scale).or_else(|| frame(job.edge_clearance))?;
    let packer = Packer {
        items,
        gap,
        width,
        operations: 0,
        budget,
    };
    Some((packer, [x0, y0], height))
}

/// Whether each part can fit individually at an allowed quarter turn.
/// Use the same margins and edge clearance as the rectangle start.
pub(crate) fn each_fits(job: &Job) -> bool {
    prepare(job, 0).is_some()
}

/// The best rectangle layout found within `budget` operations, and the
/// operations used. Single-stock, all-parts jobs on full rectangles only; `None`
/// when the job is outside this model, a part fits no sheet, stock runs out, or
/// the budget cannot finish even the first layout.
pub fn pack(job: &Job, seed: u64, budget: u64) -> Option<(Layout, u64)> {
    let (mut packer, origin, height) = prepare(job, budget)?;
    let stock = &job.stocks[0];
    let width = packer.width;
    let n = packer.items.len();
    let area: f64 = packer.items.iter().map(|i| i.size(0).0 * i.size(0).1).sum();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        let (wa, ha) = packer.items[a].size(0);
        let (wb, hb) = packer.items[b].size(0);
        (wb * hb).total_cmp(&(wa * ha)).then(a.cmp(&b))
    });
    let limit = stock.count.map_or(n, |c| (c as usize).min(n));
    let mut forced = vec![None; n];
    let first = packer.pack(&order, &forced, &vec![height; limit], Rule::BottomLeft)?;
    let mut best = (packer.score(&first), first);
    let lower = ((area / (width * height)).ceil() as usize).max(1);
    let mut reducing = best.0.0 > lower;
    let mut step = 0.05_f64;
    let mut misses = 0;
    let patience = 1000 + 100 * n.min(50);
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(seed);
    while packer.operations < packer.budget && step >= 0.002 {
        let (sheets, top) = best.0;
        let heights = if reducing {
            vec![height; sheets - 1]
        } else {
            let mut h = vec![height; sheets];
            h[sheets - 1] = top * (1.0 - step);
            h
        };
        order.shuffle(&mut rng);
        for (f, item) in forced.iter_mut().zip(&packer.items) {
            *f = (item.orientations.len() > 1 && rng.random_bool(0.2))
                .then(|| rng.random_range(0..item.orientations.len()));
        }
        // Short-side fit packs tight targets best; the others add variety.
        let rule = [
            Rule::ShortSide,
            Rule::ShortSide,
            Rule::ShortSide,
            Rule::Area,
            Rule::BottomLeft,
        ][rng.random_range(0..5)];
        match packer.pack(&order, &forced, &heights, rule) {
            Some(found) if better(packer.score(&found), best.0) => {
                best = (packer.score(&found), found);
                reducing &= best.0.0 > lower;
                misses = 0;
            }
            _ => {
                misses += 1;
                if misses >= patience {
                    misses = 0;
                    if reducing {
                        reducing = false;
                    } else {
                        step /= 2.0;
                    }
                }
            }
        }
    }
    Some((
        layout(job, origin, &packer.items, &best.1),
        packer.operations,
    ))
}

/// Only this additional wall-clock candidate can overlap the boxes of long
/// parts. Spend a single budget on the two ways they can fit together.
pub(crate) fn pack_long(
    job: &Job,
    seed: u64,
    limit: usize,
    budget: u64,
    expired: impl Fn() -> bool,
) -> Option<Layout> {
    if limit == 0 || expired() || !job.parts.iter().any(|p| p.quantity >= 2) {
        return None;
    }
    let (mut packer, origin, height) = prepare(job, budget)?;
    if let Some(packed) = angles::pack(job, &mut packer, height, limit, &expired) {
        return Some(layout(job, origin, &packer.items, &packed));
    }
    pairs::pack(job, packer, origin, height, seed, limit, expired)
}

fn layout(job: &Job, [x0, y0]: [f64; 2], items: &[Item<'_>], packing: &Packing) -> Layout {
    let count = packing.iter().map(|p| p.0 + 1).max().unwrap_or(0);
    Layout {
        version: 1,
        units: job.units,
        sheets: (0..count)
            .map(|i| Sheet {
                id: format!("sheet-{i}"),
                stock_id: job.stocks[0].id.clone(),
            })
            .collect(),
        placements: items
            .iter()
            .zip(packing)
            .map(|(item, &(sheet, o, x, y))| {
                let (degrees, b) = item.orientations[o];
                Placement {
                    part_id: item.part.to_owned(),
                    copy_index: item.copy,
                    sheet_id: format!("sheet-{sheet}"),
                    transform: RigidTransform {
                        translation: [x0 + x - b[0], y0 + y - b[1]],
                        rotation_radians: degrees.to_radians(),
                        mirrored: false,
                    },
                }
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nestbolt_validator::{
        Polygon, Units,
        job::{Margins, Part, Stock, validate},
    };

    fn rectangle(id: &str, w: f64, h: f64, quantity: u32, rotations: Rotations) -> Part {
        Part {
            id: id.into(),
            quantity,
            geometry: vec![Polygon {
                outer: vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]],
                holes: vec![],
            }],
            rotations,
            allow_mirror: false,
            priority: 1.0,
        }
    }

    fn job(parts: Vec<Part>, count: Option<u32>) -> Job {
        Job {
            version: 1,
            name: "rectangles".into(),
            units: Units::Mm,
            clearance: 0.8,
            edge_clearance: 0.8,
            mode: Mode::All,
            parts,
            stocks: vec![Stock {
                id: "sheet".into(),
                width: 300.0,
                height: 200.0,
                count,
                margins: Margins {
                    left: 5.0,
                    right: 5.0,
                    bottom: 5.0,
                    top: 5.0,
                },
                outline: vec![],
                defects: vec![],
            }],
        }
    }

    fn quarters() -> Rotations {
        Rotations::List {
            degrees: vec![0.0, 90.0, 180.0, 270.0],
        }
    }

    fn taper_example() -> Job {
        serde_json::from_str(include_str!("../../../examples/taper-job.json")).unwrap()
    }

    fn tapered_order(quantity: u32) -> Job {
        let mut part = taper_example()
            .parts
            .into_iter()
            .find(|p| p.id == "taper")
            .unwrap();
        part.quantity = quantity;
        part.rotations = quarters();
        job(vec![part], None)
    }

    #[test]
    fn a_short_filler_can_use_the_second_sheet_without_spending_the_first_offcut() {
        for (width, height) in [(300.0, 200.0), (200.0, 300.0)] {
            let mut job = job(
                vec![
                    rectangle("wide", 180.0, 210.0, 1, quarters()),
                    rectangle("long", 144.0, 275.0, 1, quarters()),
                    rectangle("filler", 36.0, 45.0, 1, quarters()),
                ],
                None,
            );
            job.stocks[0].width = width;
            job.stocks[0].height = height;
            let (mut packer, origin, h) = prepare(&job, 10_000).unwrap();
            let mut run = |rule| packer.pack(&[0, 1, 2], &[None; 3], &[h; 2], rule).unwrap();
            let first_fit = run(Rule::BottomLeft);
            assert_eq!(first_fit[2].0, 0);
            let saved = run(Rule::KeepEnd {
                along_x: width > height,
                expired: &|| false,
            });
            assert_eq!(saved[2].0, 1);
            let result = layout(&job, origin, &packer.items, &saved);
            assert!(validate(&job, &result).unwrap().valid);
        }
    }

    #[test]
    fn seven_piece_order_needs_two_fewer_sheets_with_opposing_tapers() {
        let job = taper_example();
        assert_eq!(pack(&job, 0, 100_000).unwrap().0.sheets.len(), 5);
        let paired = pack_long(&job, 0, 4, 100_000, || false).unwrap();
        assert_eq!(paired.sheets.len(), 3);
        assert_eq!(paired.placements.len(), 7);
        let report = validate(&job, &paired).unwrap();
        assert!(report.valid, "{:?}", report.violations);
    }

    #[test]
    fn opposite_tapers_share_a_sheet_without_reflecting_either_copy() {
        for (w, h) in [(300.0, 200.0), (200.0, 300.0)] {
            let mut job = tapered_order(2);
            job.stocks[0].width = w;
            job.stocks[0].height = h;
            // Filling the notch at the flat tip with a convex hull would
            // leave too little space for the bar.
            job.parts.push(rectangle("bar", 35.0, 215.0, 1, quarters()));
            assert_eq!(pack(&job, 0, 10_000).unwrap().0.sheets.len(), 2);
            let paired = pack_long(&job, 0, 1, 10_000, || false).unwrap();
            assert_eq!(paired.sheets.len(), 1);
            assert_eq!(paired.placements.len(), 3);
            assert!(paired.placements.iter().all(|p| !p.transform.mirrored));
            let report = validate(&job, &paired).unwrap();
            assert!(report.valid, "{:?}", report.violations);
        }
    }

    #[test]
    fn pairing_keeps_odd_copies_and_respects_stock_rotation_and_budget() {
        let mut job = tapered_order(3);
        let paired = pack_long(&job, 0, 2, 10_000, || false).unwrap();
        assert_eq!(paired.sheets.len(), 2);
        assert!(validate(&job, &paired).unwrap().valid);
        assert!(pack_long(&job, 0, 2, 1, || false).is_none());
        assert!(pack_long(&job, 0, 2, 10_000, || true).is_none());
        job.stocks[0].count = Some(1);
        assert!(pack_long(&job, 0, 2, 10_000, || false).is_none());
        job.parts[0].quantity = 2;
        job.parts[0].rotations = Rotations::List {
            degrees: vec![90.0],
        };
        assert!(pack_long(&job, 0, 1, 10_000, || false).is_none());
        job.parts[0].rotations = quarters();
        job.clearance = 40.0;
        assert!(pack_long(&job, 0, 1, 10_000, || false).is_none());
    }

    #[test]
    fn pairing_keeps_every_component_and_avoids_reserved_stock() {
        let mut job = tapered_order(2);
        job.parts[0].geometry.push(Polygon {
            outer: vec![
                [215.0, 190.0],
                [225.0, 190.0],
                [225.0, 200.0],
                [215.0, 200.0],
            ],
            holes: vec![],
        });
        // The second component closes off the space near the tapered tip.
        assert!(pack_long(&job, 0, 1, 10_000, || false).is_none());
        job.parts[0].geometry.pop();
        assert!(pack_long(&job, 0, 1, 10_000, || false).is_some());
        job.stocks[0]
            .defects
            .push(nestbolt_validator::job::rectangle(50.0, 50.0, 10.0, 10.0));
        assert!(pack_long(&job, 0, 1, 10_000, || false).is_none());
    }

    /// Box panels whose best layout stands some panels upright: shelves and a
    /// tall-sheet MaxRects stop at 0.72; a shorter target finds 0.667.
    #[test]
    fn shorter_targets_find_upright_bands() {
        let job = job(
            vec![
                rectangle("a", 60.0, 30.0, 8, quarters()),
                rectangle("b", 60.0, 40.0, 4, quarters()),
                rectangle("c", 40.0, 30.0, 8, quarters()),
            ],
            None,
        );
        let (layout, used) = pack(&job, 0, 50_000_000).unwrap();
        let report = validate(&job, &layout).unwrap();
        assert!(report.valid, "{:?}", report.violations);
        let metrics = report.metrics.unwrap();
        assert_eq!(metrics.sheets_used, 1);
        assert!(
            metrics.normalized_material < 0.70,
            "{}",
            metrics.normalized_material
        );
        // Deterministic for a seed and budget.
        assert_eq!(
            serde_json::to_value(pack(&job, 0, 50_000_000).unwrap().0).unwrap(),
            serde_json::to_value(&layout).unwrap()
        );
        assert!(used <= 50_000_000 + 1_000_000);
    }

    #[test]
    fn exact_fit_at_the_requested_edges_retains_the_gap_between_copies() {
        // 300 - 2 * (5 + 0.8) = 288.4. Only the quarter turn fits.
        let mut job = job(
            vec![rectangle("panel", 60.0, 288.4, 2, quarters())],
            Some(1),
        );
        let (layout, _) = pack(&job, 0, 100_000).unwrap();
        assert!(validate(&job, &layout).unwrap().valid);
        job.edge_clearance += 0.001;
        assert!(pack(&job, 0, 100_000).is_none());
    }

    #[test]
    fn rules_limits_and_budgets_are_respected() {
        let fixed = Rotations::List { degrees: vec![0.0] };
        let many = job(
            vec![rectangle("p", 140.0, 90.0, 20, fixed.clone())],
            Some(2),
        );
        assert!(pack(&many, 0, 1_000_000).is_none());
        let few = job(vec![rectangle("p", 140.0, 90.0, 4, fixed)], Some(1));
        let (layout, _) = pack(&few, 0, 1_000_000).unwrap();
        assert!(
            layout
                .placements
                .iter()
                .all(|p| p.transform.rotation_radians == 0.0)
        );
        assert!(validate(&few, &layout).unwrap().valid);
        let wide = job(vec![rectangle("p", 400.0, 20.0, 1, Rotations::Free)], None);
        assert!(pack(&wide, 0, 1_000_000).is_none());
        let several = job(vec![rectangle("p", 100.0, 90.0, 9, quarters())], None);
        let (layout, _) = pack(&several, 3, 2_000_000).unwrap();
        let report = validate(&several, &layout).unwrap();
        assert!(report.valid, "{:?}", report.violations);
        // Four fit a sheet in any orientation mix, so nine need three.
        assert_eq!(report.metrics.unwrap().sheets_used, 3);
        assert!(pack(&several, 3, 10).is_none());
    }
}
