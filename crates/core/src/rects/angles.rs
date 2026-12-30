//! Stagger long L sections by one leg thickness plus clearance along both
//! axes. Each section has to run along the long axis of the stock. A half
//! turn exchanges the two ends of a row without changing the part's hand.
use super::{Item, Packer, Packing, Rect, Rule, axes, quarter_turns};
use nestbolt_validator::job::{Job, Part};

#[derive(Clone, Copy)]
struct Section {
    index: usize,
    w: f64,
    h: f64,
    // Corner where the two legs meet in the first allowed orientation.
    right: bool,
    top: bool,
}

/// Find the narrowest pair of perpendicular edge strips enclosing the part.
/// The maximum of min(x, y) on a segment lies at an endpoint or at x = y.
/// Checking vertices alone can miss the middle of a diagonal or a fillet.
fn cover(part: &Part, item: &Item<'_>, swap: bool) -> (f64, bool, bool) {
    let (angle, b) = item.orientations[0];
    let (s, c) = angle.to_radians().sin_cos();
    let (w, h) = item.size(0);
    let [w, h] = axes([w, h], swap);
    let mut best = (w, false, false);
    for right in [false, true] {
        for top in [false, true] {
            let local = |&[x, y]: &[f64; 2]| {
                let [u, v] = axes([x * c - y * s - b[0], x * s + y * c - b[1]], swap);
                [if right { w - u } else { u }, if top { h - v } else { v }]
            };
            let mut t = 0.0_f64;
            for poly in &part.geometry {
                let a = poly.outer.iter().map(local);
                for ([x, y], [u, v]) in a.clone().zip(a.cycle().skip(1)) {
                    t = t.max(x.min(y));
                    if (x - y) * (u - v) < 0.0 {
                        let fraction = (x - y) / ((x - y) - (u - v));
                        t = t.max(x + (u - x) * fraction);
                    }
                }
            }
            if t < best.0 {
                best = (t, right, top);
            }
        }
    }
    best
}

type Hands = [Vec<Section>; 2];

#[derive(Clone, Copy, PartialEq)]
enum Row {
    // Turn arms toward each other to fit as many legs as possible.
    Full,
    // Give the middle group space to turn without hitting the outside legs.
    Last,
    // Evenly distributed, with the shortest arms pointing out.
    Even,
}

struct Band {
    swap: bool,
    width: f64,
    height: f64,
    gap: f64,
    thick: f64,
    longest: f64,
}

impl Band {
    /// Leave a little roundoff room between adjacent legs.
    fn step(&self) -> f64 {
        self.thick + self.gap + self.height * 1e-10
    }

    /// The long legs occupy consecutive columns. Split the more common hand
    /// between the outside edges with the shortest arms furthest out. The
    /// opposite hand fills the middle, stepping in the opposite direction.
    /// Return the two side spaces and the strip beyond the whole row.
    fn row(
        &self,
        sheet: usize,
        mut groups: Hands,
        row: Row,
        out: &mut Packing,
        expired: &impl Fn() -> bool,
    ) -> Option<[Rect; 3]> {
        let reversed = groups[0].len() > groups[1].len();
        if reversed {
            groups.swap(0, 1);
        }
        let [inner, outer] = groups;
        let total = inner.len() + outer.len();
        let step = self.step();
        // On a short last row even the middle arms can stick out past
        // their group. Reserve a channel on each side for that overhang.
        let pad = if row == Row::Last {
            let reach = (inner.len() / 2 + 1) as f64 * step;
            inner
                .iter()
                .map(|s| s.w + self.gap - reach)
                .fold(0.0, f64::max)
        } else {
            0.0
        };
        let span = total.checked_sub(1)? as f64 * step + self.thick + 2.0 * pad;
        if span > self.width {
            return None;
        }
        let start = outer.len().div_ceil(2);
        let end = start + inner.len();
        let mut offset = 0.0_f64;
        let mut bottom = [0.0_f64; 2];
        let mut top = [self.height + self.gap; 2];
        let mut used = 0.0_f64;
        let mut prior = Vec::<Rect>::new();
        let order = outer
            .iter()
            .step_by(2)
            .chain(&inner)
            .chain(outer.iter().skip(1).step_by(2).rev());
        for (i, part) in order.enumerate() {
            if expired() {
                return None;
            }
            let (rise, upper, shift) = if i < start {
                (i, row != Row::Full || i >= start / 2, 0.0)
            } else if i < end {
                (end - i - 1, i - start < inner.len().div_ceil(2), pad)
            } else {
                (
                    i - end,
                    row == Row::Full && i - end >= (total - end).div_ceil(2),
                    2.0 * pad,
                )
            };
            let right = if upper == part.top {
                part.right
            } else {
                !part.right
            };
            let x = i as f64 * step + shift;
            let x = if reversed { span - self.thick - x } else { x };
            let y = rise as f64 * step + if upper { self.longest - part.h } else { 0.0 };
            let x0 = if right { x + self.thick - part.w } else { x };
            let y0 = if upper { y + part.h - self.thick } else { y };
            if y + part.h > self.height {
                return None;
            }

            // An arm can reach several columns away. Reject collisions with
            // either leg of every earlier section before filling the gaps.
            let leg = Rect {
                x,
                y,
                w: self.thick + self.gap,
                h: part.h + self.gap,
            };
            let arm = Rect {
                x: x0,
                y: y0,
                w: part.w + self.gap,
                h: self.thick + self.gap,
            };
            if prior.iter().any(|p| p.overlaps(&leg) || p.overlaps(&arm)) {
                return None;
            }
            prior.extend([leg, arm]);
            offset = offset.max(-x0);
            used = used.max(y + part.h);
            for (side, overhang) in [(0, x0 < 0.0), (1, x0 + part.w > span)] {
                if overhang {
                    if upper {
                        top[side] = top[side].min(y0);
                    } else {
                        bottom[side] = bottom[side].max(y0 + arm.h);
                    }
                }
            }
            out[part.index] = (sheet, usize::from(part.top != upper), x0, y);
        }
        if prior
            .iter()
            .any(|r| r.x + r.w + offset > self.width + self.gap + 1e-9)
        {
            return None;
        }
        for piece in inner.iter().chain(&outer) {
            let (_, _, x, y) = &mut out[piece.index];
            [*x, *y] = axes([*x + offset, *y], self.swap);
        }
        let space = |x, y, w, h| {
            let [x, y] = axes([x, y], self.swap);
            let [w, h] = axes([w, h], self.swap);
            Rect { x, y, w, h }
        };
        let edge = used + self.gap;
        let far = offset + span + self.gap;
        Some([
            space(0.0, bottom[0], offset, top[0].min(edge) - bottom[0]),
            space(
                far,
                bottom[1],
                self.width + self.gap - far,
                top[1].min(edge) - bottom[1],
            ),
            space(0.0, edge, self.width + self.gap, self.height - used),
        ])
    }
}

/// Fill earlier sheets to capacity, using each hand in proportion to
/// its count in the order. If this fails, spread both hands evenly.
fn distribute(hands: &Hands, n: usize, capacity: Option<usize>) -> Vec<(Hands, Row)> {
    let mut bins = vec![(Hands::default(), Row::Even); n];
    if let Some(cap) = capacity {
        let total = hands[0].len() + hands[1].len();
        let mut start = [0, 0];
        for (i, (group, row)) in bins.iter_mut().enumerate() {
            let end = ((i + 1) * cap).min(total);
            let left = end * hands[0].len() / total;
            let stop = [left, end - left];
            for hand in 0..2 {
                group[hand].extend_from_slice(&hands[hand][start[hand]..stop[hand]]);
            }
            start = stop;
            *row = if end == total { Row::Last } else { Row::Full };
        }
    } else {
        let mut next = 0;
        for (hand, parts) in hands.iter().enumerate() {
            for &part in parts {
                bins[next].0[hand].push(part);
                next = (next + 1) % n;
            }
        }
    }
    bins
}

/// Try one row per sheet, keeping all the small pieces for MaxRects. Change
/// a source orientation only after the entire order has a place.
pub(super) fn pack(
    job: &Job,
    packer: &mut Packer<'_>,
    h: f64,
    limit: usize,
    expired: &impl Fn() -> bool,
) -> Option<Packing> {
    let swap = packer.width > h;
    let [width, height] = axes([packer.width, h], swap);
    let gap = packer.gap;
    let mut band = Band {
        swap,
        width,
        height,
        gap,
        thick: 0.0,
        longest: 0.0,
    };
    let mut hands = Hands::default();
    let mut small = vec![];
    let mut start = 0;
    for part in job.parts.iter().filter(|p| p.quantity > 0) {
        if expired() {
            return None;
        }
        let end = start + part.quantity as usize;
        let item = &packer.items[start];
        let (x, y) = item.size(0);
        let [w, len] = axes([x, y], swap);
        if len > width && 2.0 * len > height {
            let opposite = (item.orientations[0].0 + 180.0) % 360.0;
            if !quarter_turns(&part.rotations).contains(&opposite) {
                return None;
            }
            let (t, right, top) = cover(part, item, swap);
            if 2.0 * (t + gap) >= w {
                return None;
            }
            band.thick = band.thick.max(t);
            band.longest = band.longest.max(len);
            hands[usize::from(top == right)].extend((start..end).map(|index| Section {
                index,
                w,
                h: len,
                right,
                top,
            }));
        } else {
            small.extend(start..end);
        }
        start = end;
    }
    let total = hands[0].len() + hands[1].len();
    if total < 2 {
        return None;
    }
    for hand in &mut hands {
        hand.sort_by(|a, b| a.w.total_cmp(&b.w));
    }
    let area = |i: usize| {
        let (x, y) = packer.items[i].size(0);
        x * y
    };
    small.sort_by(|&a, &b| area(b).total_cmp(&area(a)));
    let max = limit
        .min(total)
        .min(job.stocks[0].count.unwrap_or(u32::MAX) as usize);
    let capacity = ((width + gap) / band.step()).floor() as usize;
    if capacity == 0 {
        return None;
    }
    let first = total.div_ceil(capacity);
    let rule = Rule::KeepEnd {
        along_x: swap,
        expired,
    };
    let forced = vec![None; packer.items.len()];
    // If the outside arms overhang, freeing one column can be enough.
    let dense = [capacity, capacity - 1]
        .into_iter()
        .filter(|&cap| first > 1 && first <= max && cap * first >= total)
        .map(|cap| (first, Some(cap)));
    for (n, cap) in dense.chain((first..=max).map(|n| (n, None))) {
        if expired() || packer.operations >= packer.budget {
            return None;
        }
        let bins = distribute(&hands, n, cap);
        // Each pair of sections requires at most four leg comparisons.
        for ([a, b], _) in &bins {
            let count = (a.len() + b.len()) as u64;
            packer.operations += 2 * count * count;
        }
        if packer.operations > packer.budget {
            return None;
        }
        let mut fixed = vec![(0, 0, 0.0, 0.0); packer.items.len()];
        let free: Option<Vec<_>> = bins
            .into_iter()
            .enumerate()
            .map(|(k, (groups, row))| band.row(k, groups, row, &mut fixed, expired))
            .collect();
        let Some(free) = free else { continue };
        // Try the two side spaces before consuming the strip at the end.
        let heights = vec![h; n];
        for spaces in [2, 3] {
            let slots = free.iter().map(|s| s[..spaces].to_vec()).collect();
            if let Some(mut filled) = packer.fill(&small, &forced, &heights, rule, slots) {
                for section in hands.iter().flatten() {
                    let i = section.index;
                    let (sheet, turn, x, y) = fixed[i];
                    if turn != 0 {
                        packer.items[i].half_turn();
                    }
                    filled[i] = (sheet, 0, x, y);
                }
                return Some(filled);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rects::{pack_long, prepare};
    use nestbolt_validator::job::{Rotations, validate};

    fn example() -> Job {
        serde_json::from_str(include_str!("../../../../examples/angle-job.json")).unwrap()
    }

    #[test]
    fn diagonal_inside_corner_needs_more_than_the_vertex_width() {
        let mut job = example();
        let (packer, _, _) = prepare(&job, 10_000).unwrap();
        // Vertices fit two strips of width 5. The 45° chamfer reaches (6, 6).
        assert_eq!(
            cover(&job.parts[0], &packer.items[0], false),
            (6.0, false, false)
        );
        drop(packer);
        // A triangle with its vertices on the axes still occupies the middle.
        job.parts[0].geometry[0].outer = vec![[0.0, 0.0], [36.0, 0.0], [0.0, 218.0]];
        let (mut packer, _, h) = prepare(&job, 10_000).unwrap();
        assert!(pack(&job, &mut packer, h, 1, &|| false).is_none());
    }

    #[test]
    fn stagger_both_hands_and_fit_tabs_alongside_on_either_stock_orientation() {
        for (w, h) in [(200.0, 300.0), (300.0, 200.0)] {
            let mut job = example();
            job.stocks[0].width = w;
            job.stocks[0].height = h;
            let result = pack_long(&job, 0, 1, 100_000, || false).unwrap();
            assert_eq!(result.sheets.len(), 1);
            assert_eq!(result.placements.len(), 30);
            assert!(result.placements.iter().all(|p| !p.transform.mirrored));
            let report = validate(&job, &result).unwrap();
            assert!(report.valid, "{:?}", report.violations);
        }
    }

    #[test]
    fn load_the_first_sheet_and_leave_room_at_the_end_of_the_second() {
        let mut job = example();
        for p in &mut job.parts {
            p.quantity *= 2;
        }
        // Both of these widths accept 27 columns, but at 200 mm the
        // two outside arms need the extra space from using only 26.
        for (width, count) in [(205.0, 27), (200.0, 26)] {
            job.stocks[0].width = width;
            let result = pack_long(&job, 0, 2, 100_000, || false).unwrap();
            let report = validate(&job, &result).unwrap();
            assert!(report.valid, "{:?}", report.violations);
            assert_eq!(result.sheets.len(), 2);
            let angles = result
                .placements
                .iter()
                .filter(|p| p.sheet_id == result.sheets[0].id && p.part_id != "tab")
                .count();
            assert_eq!(angles, count);
            assert!(report.metrics.unwrap().last_sheet_used_height < 250.0);
        }
    }

    #[test]
    fn keep_stock_limit_rotation_rule_and_deadline() {
        let mut job = example();
        for p in &mut job.parts {
            p.quantity *= 2;
        }
        let run = |j: &Job| pack_long(j, 0, 2, 100_000, || false);
        let layout = run(&job).unwrap();
        assert_eq!(layout.sheets.len(), 2);
        assert_eq!(layout.placements.len(), 60);
        assert!(validate(&job, &layout).unwrap().valid);
        assert!(pack_long(&job, 0, 2, 1, || false).is_none());
        assert!(pack_long(&job, 0, 2, 100_000, || true).is_none());
        job.stocks[0].count = Some(1);
        assert!(run(&job).is_none());
        job.stocks[0].count = Some(2);
        for p in &mut job.parts {
            p.rotations = Rotations::List { degrees: vec![0.0] };
        }
        assert!(run(&job).is_none());
    }
}
