//! Two long tapered parts can share a narrower box when one faces the other.
//! Pack that box with MaxRects, then restore both copies for validation.
use super::{Item, Rule, layout, prepare, quarter_turns};
use nestbolt_validator::job::{Job, Layout, Part};
use rand::{RngExt, SeedableRng, rngs::Xoshiro256PlusPlus};

#[derive(Clone, Copy)]
struct Pair {
    size: [f64; 2],
    // Bottom left of the second box relative to the first in sheet axes.
    step: [f64; 2],
}

fn axes([x, y]: [f64; 2], swap: bool) -> [f64; 2] {
    if swap { [y, x] } else { [x, y] }
}

fn facing(
    part: &Part,
    item: &Item<'_>,
    sheet: [f64; 2],
    gap: f64,
    expired: &impl Fn() -> bool,
) -> Option<Pair> {
    let swap = sheet[0] > sheet[1];
    let [width, height] = axes(sheet, swap);
    let (w, h) = item.size(0);
    let [w, h] = axes([w, h], swap);
    // Both copies have to stand along the long dimension and overlap in height.
    if h <= width || h * 2.0 <= height {
        return None;
    }
    let (angle, b) = item.orientations[0];
    if !quarter_turns(&part.rotations).contains(&((angle + 180.0) % 360.0)) {
        return None;
    }
    let (s, c) = angle.to_radians().sin_cos();
    let local = |&[x, y]: &[f64; 2]| axes([c * x - s * y - b[0], s * x + c * y - b[1]], swap);
    let edges: Vec<_> = part
        .geometry
        .iter()
        .flat_map(|p| {
            let points = p.outer.iter().map(local);
            points.clone().zip(points.cycle().skip(1))
        })
        .collect();
    let mut best = None;
    let mut narrowest = w;
    let shift = (height - h).max(0.0);
    for dy in [shift, -shift] {
        // The mate turns (u,v) into (w + dx - u, h + dy - v). Where the
        // vertical separation is below the gap, insist on the full gap in
        // x. For either left/right order we need the extrema of x + u.
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for &([x, y], _) in &edges {
            if expired() {
                return None;
            }
            // On two segments x + u is linear in their parameters. Clipping
            // the parameter square by |y + v - h - dy| <= gap leaves extrema
            // with at least one original endpoint. Both use the same edges,
            // so it suffices to fix an endpoint of the first and clip the second.
            let center = h + dy - y;
            for &([u, v], [a, b]) in &edges {
                if v.max(b) < center - gap || v.min(b) > center + gap {
                    continue;
                }
                let at = |level: f64| u + (a - u) * ((level - v) / (b - v)).clamp(0.0, 1.0);
                let (left, right) = if b == v {
                    (u, a)
                } else {
                    (at(center - gap), at(center + gap))
                };
                lo = lo.min(x + left.min(right));
                hi = hi.max(x + left.max(right));
            }
            if lo <= gap && hi >= 2.0 * w - gap {
                break;
            }
        }
        for (dx, sign) in [(hi + gap - w, 1.0), (w + gap - lo, -1.0)] {
            let dx = dx.max(0.0);
            if dx < narrowest && w + dx <= width {
                narrowest = dx;
                best = Some(Pair {
                    size: axes([w + dx, height], swap),
                    step: axes([sign * dx, dy], swap),
                });
            }
        }
    }
    best
}

/// Try to remove a sheet. Only the extra wall-clock candidate can overlap
/// bounding boxes. The ordinary rectangle packer stays available unchanged.
pub(crate) fn pack_pairs(
    job: &Job,
    seed: u64,
    mut limit: usize,
    budget: u64,
    expired: impl Fn() -> bool,
) -> Option<Layout> {
    if limit == 0 || expired() || !job.parts.iter().any(|p| p.quantity >= 2) {
        return None;
    }
    let (mut packer, origin, height) = prepare(job, budget)?;
    let sheet = [packer.width, height];
    let swap = sheet[0] > height;
    let mut pairs = Vec::new();
    let mut first = 0;
    for part in &job.parts {
        if expired() {
            return None;
        }
        let end = first + part.quantity as usize;
        if part.quantity >= 2
            && let Some(pair) = facing(part, &packer.items[first], sheet, packer.gap, &expired)
        {
            for i in (first..end - 1).step_by(2) {
                pairs.push((i, pair));
            }
        }
        first = end;
    }
    if pairs.is_empty() {
        return None;
    }

    let mut source = std::mem::take(&mut packer.items);
    let mut steps = Vec::new();
    let mut pairs = pairs.into_iter().peekable();
    let mut i = 0;
    while i < source.len() {
        if let Some((_, pair)) = pairs.next_if(|&(j, _)| j == i) {
            let [w, h] = pair.size;
            packer.items.push(Item {
                part: source[i].part,
                copy: source[i].copy,
                orientations: vec![(0.0, [0.0, 0.0, w, h])],
            });
            steps.push(Some(pair.step));
            // Retain the second copy's real angle and rotated source origin.
            let (angle, b) = &mut source[i + 1].orientations[0];
            *angle = (*angle + 180.0) % 360.0;
            *b = [-b[2], -b[3], -b[0], -b[1]];
            i += 2;
        } else {
            packer.items.push(source[i].clone());
            steps.push(None);
            i += 1;
        }
    }
    let [width, length] = axes(sheet, swap);
    let n = packer.items.len();
    let forced = vec![None; n];
    limit = limit
        .min(job.stocks[0].count.map_or(n, |count| count as usize))
        .min(n);
    let mut rng = Xoshiro256PlusPlus::seed_from_u64(seed);
    let mut best = None;
    let mut best_score = (usize::MAX, f64::INFINITY, f64::INFINITY);
    let rule = Rule::KeepEnd {
        along_x: swap,
        expired: &expired,
    };
    // First lay the long pieces side by side. Vary their order to fill narrow
    // gaps, keeping shorter parts for the space above each row.
    for attempt in 0..32 {
        if limit == 0 || packer.operations >= budget || expired() {
            break;
        }
        let mut order = (0..n).collect::<Vec<_>>();
        let ranks = packer
            .items
            .iter()
            .map(|item| {
                let (w, h) = item.size(0);
                let [w, h] = axes([w, h], swap);
                if h > width && h * 2.0 > length {
                    let jitter = if attempt == 0 {
                        0.0
                    } else {
                        rng.random_range(-0.25..0.25)
                    };
                    (true, w + width * jitter)
                } else {
                    (false, w.max(h))
                }
            })
            .collect::<Vec<_>>();
        order.sort_by(|&a, &b| {
            ranks[b]
                .0
                .cmp(&ranks[a].0)
                .then_with(|| ranks[b].1.total_cmp(&ranks[a].1))
        });
        if let Some(found) = packer.pack(&order, &forced, &vec![height; limit], rule) {
            limit = packer.score(&found).0;
            // Score the largest trailing offcut like the validator. For
            // equal scores, preserve as much of the other sheets as possible.
            let mut tops = vec![0.0_f64; limit];
            for (&(k, o, _, y), item) in found.iter().zip(&packer.items) {
                tops[k] = tops[k].max(y + item.size(o).1);
            }
            let last = tops.iter().copied().fold(f64::INFINITY, f64::min);
            let score = (limit, last, tops.iter().sum());
            if score < best_score {
                best_score = score;
                best = Some(found);
            }
        }
    }
    let mut expanded = Vec::with_capacity(source.len());
    for (step, (k, o, x, y)) in steps.into_iter().zip(best?) {
        if let Some([dx, dy]) = step {
            expanded.push((k, 0, x + (-dx).max(0.0), y + (-dy).max(0.0)));
            expanded.push((k, 0, x + dx.max(0.0), y + dy.max(0.0)));
        } else {
            expanded.push((k, o, x, y));
        }
    }
    Some(layout(job, origin, &source, &expanded))
}
