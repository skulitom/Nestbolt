//! Closed lines of a drawing and how they lie to one another: which loose
//! lines close, where a closed line lies among the parts, and whether one
//! follows another at a small distance.
use std::collections::HashMap;

use clipper2_rust::{FillRule, intersect_64};

use super::artwork::polyline;
use super::{ImportedPart, Piece, Point, SILENT_JOIN_MM, dist, from_path, to_path};
use crate::curves::{bounds, contains, signed_area};

/// A closed line.
pub(super) struct Ring {
    /// The pieces that draw it, by their position among those given.
    pub pieces: Vec<usize>,
    pub points: Vec<Point>,
    /// How many of its joints are gaps that only an explicit repair closes.
    pub gaps: usize,
}

/// The ends of open runs as junctions: ends within `reach` share a number.
fn junctions(ends: &[Point], reach: f64) -> Vec<usize> {
    let mut group: Vec<usize> = (0..ends.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    let slot = |p: Point| [(p[0] / reach).floor() as i64, (p[1] / reach).floor() as i64];
    let mut cells: HashMap<[i64; 2], Vec<usize>> = HashMap::new();
    for (i, &p) in ends.iter().enumerate() {
        let [x, y] = slot(p);
        for dx in -1..=1 {
            for dy in -1..=1 {
                let cell = [x.saturating_add(dx), y.saturating_add(dy)];
                for &j in cells.get(&cell).into_iter().flatten() {
                    if dist(p, ends[j]) <= reach {
                        let (a, b) = (root(&mut group, i), root(&mut group, j));
                        group[a.max(b)] = a.min(b);
                    }
                }
            }
        }
        cells.entry([x, y]).or_default().push(i);
    }
    (0..ends.len()).map(|i| root(&mut group, i)).collect()
}

/// The closed lines that pieces form where their ends meet within `reach`.
/// A line that leads nowhere, such as a dimension's, does not hide the outline
/// it touches, as it can when the same pieces are chained into parts.
pub(super) fn closed(pieces: &[&Piece], reach: f64, tolerance: f64) -> Vec<Ring> {
    let mut rings = vec![];
    let mut keep = |pieces: Vec<usize>, gaps: usize, mut points: Vec<Point>| {
        points.dedup();
        while points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        if points.len() >= 3 && signed_area(&points).abs() > 0.0 {
            rings.push(Ring {
                pieces,
                points,
                gaps,
            });
        }
    };
    let mut runs: Vec<(usize, Vec<Point>)> = vec![];
    for (i, p) in pieces.iter().enumerate() {
        let Some(points) = polyline(p.start, &p.segments, tolerance) else {
            continue;
        };
        if dist(p.start, p.end()) <= SILENT_JOIN_MM {
            keep(vec![i], 0, points);
        } else {
            runs.push((i, points));
        }
    }
    let ends: Vec<Point> = runs
        .iter()
        .flat_map(|(_, points)| [points[0], points[points.len() - 1]])
        .collect();
    let at = junctions(&ends, reach.max(SILENT_JOIN_MM));
    let mut meeting: Vec<Vec<usize>> = vec![vec![]; ends.len()];
    let mut live = vec![true; runs.len()];
    let mut degree = vec![0_usize; ends.len()];
    for (r, (piece, points)) in runs.iter().enumerate() {
        let [a, b] = [at[2 * r], at[2 * r + 1]];
        if a == b {
            // It returns to its own start.
            keep(vec![*piece], 1, points.clone());
            live[r] = false;
            continue;
        }
        for end in [a, b] {
            meeting[end].push(r);
            degree[end] += 1;
        }
    }
    // Lines that lead nowhere close nothing.
    let mut loose: Vec<usize> = (0..ends.len()).filter(|&n| degree[n] == 1).collect();
    while let Some(n) = loose.pop() {
        let Some(&r) = meeting[n].iter().find(|&&r| live[r]) else {
            continue;
        };
        live[r] = false;
        for end in [at[2 * r], at[2 * r + 1]] {
            degree[end] -= 1;
            if degree[end] == 1 {
                loose.push(end);
            }
        }
    }
    // Follow the rest in drawing order, and cut a ring off the path whenever it
    // comes back to a junction it has passed.
    let mut passed = vec![None; ends.len()];
    for first in 0..runs.len() {
        if !live[first] {
            continue;
        }
        let mut path: Vec<(usize, bool)> = vec![];
        let mut stops = vec![at[2 * first]];
        passed[stops[0]] = Some(0);
        let mut next = Some(first);
        while let Some(r) = next {
            live[r] = false;
            let here = stops[stops.len() - 1];
            let forward = at[2 * r] == here;
            let there = at[2 * r + usize::from(forward)];
            path.push((r, forward));
            if let Some(from) = passed[there] {
                let (mut points, mut members, mut gaps) = (Vec::<Point>::new(), vec![], 0);
                for (r, forward) in path.drain(from..) {
                    members.push(runs[r].0);
                    let mut run = runs[r].1.clone();
                    if !forward {
                        run.reverse();
                    }
                    let last = points.last().copied();
                    gaps += usize::from(last.is_some_and(|p| dist(p, run[0]) > SILENT_JOIN_MM));
                    points.append(&mut run);
                }
                gaps += usize::from(dist(points[0], points[points.len() - 1]) > SILENT_JOIN_MM);
                keep(members, gaps, points);
                for stop in stops.drain(from + 1..) {
                    passed[stop] = None;
                }
            } else {
                passed[there] = Some(stops.len());
                stops.push(there);
            }
            next = loop {
                let here = stops[stops.len() - 1];
                if let Some(&r) = meeting[here].iter().find(|&&r| live[r]) {
                    break Some(r);
                }
                if path.pop().is_none() {
                    break None;
                }
                if let Some(stop) = stops.pop() {
                    passed[stop] = None;
                }
            };
        }
        passed[stops[0]] = None;
    }
    rings
}

/// The area that two rings share, in mm².
fn shared(a: &[Point], b: &[Point]) -> f64 {
    let paths = intersect_64(&vec![to_path(a)], &vec![to_path(b)], FillRule::NonZero);
    paths
        .iter()
        .map(|p| signed_area(&from_path(p)))
        .sum::<f64>()
        .abs()
}

/// The share of the larger of two rings that both have.
pub(super) fn overlap(a: &[Point], b: &[Point]) -> f64 {
    shared(a, b) / signed_area(a).abs().max(signed_area(b).abs())
}

/// How far two nearly equal rings are apart at most, in mm.
pub(super) fn apart(a: &[Point], b: &[Point]) -> f64 {
    let far = |from: &[Point], to: &[Point]| {
        let points = along(from, 240).into_iter();
        points.map(|p| distance_to(to, p)).fold(0.0, f64::max)
    };
    far(a, b).max(far(b, a))
}

/// Whether two rings are one line, to within `limit` mm.
pub(super) fn same(a: &[Point], b: &[Point], limit: f64) -> bool {
    // With the middle of each side: two outlines can go through the same corners.
    let on = |from: &[Point], to: &[Point]| {
        (0..from.len()).all(|i| {
            let (p, q) = (from[i], from[(i + 1) % from.len()]);
            let middle = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
            [p, middle].iter().all(|p| distance_to(to, *p) <= limit)
        })
    };
    on(a, b) && on(b, a)
}

/// Whether the box round `inner` lies in that round `outer`, but for rounding.
fn boxed(outer: &[Point], inner: &[Point]) -> bool {
    let ([a0, b0, a1, b1], [x0, y0, x1, y1]) = (bounds(outer), bounds(inner));
    let slack = 0.05 * (x1 - x0).max(y1 - y0);
    a0 <= x0 + slack && b0 <= y0 + slack && a1 >= x1 - slack && b1 >= y1 - slack
}

/// Whether a closed line lies in a larger one that does not cross it.
pub(super) fn holds(outer: &[Point], inner: &[Point]) -> bool {
    boxed(outer, inner) && contains(outer, inner[0])
}

/// Where a closed line lies among the parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// On the material of a part, along its edge or across it: a mark.
    On,
    /// Clear of every part, or in a hole of one.
    Outside,
    /// Round one part or more.
    Around,
}

/// The share of an area by which two outlines may differ and still count as
/// lying clear of each other, or one inside the other: neighbours that share
/// an edge overlap by rounding.
const SLIVER: f64 = 0.01;

/// An outline drawn twice is this close to itself all round, in mm: a pasted
/// copy a little off, or both edges of a traced pen line.
pub(super) const TWICE_MM: f64 = 1.5;

/// Where `ring` lies among `parts`, and the part it lies on or those it goes
/// round, by their positions.
pub(super) fn place(ring: &[Point], parts: &[ImportedPart]) -> (Place, Vec<usize>) {
    let area = signed_area(ring).abs();
    let [x0, y0, x1, y1] = bounds(ring);
    let twice = |outer: &[Point], inner: &[Point]| {
        follows(outer, inner, TWICE_MM).is_some_and(|band| band.widest <= TWICE_MM)
    };
    let mut around = vec![];
    for (i, part) in parts.iter().enumerate() {
        let outer = &part.polygon.outer;
        let [a0, b0, a1, b1] = part.bounds;
        if a0 >= x1 || a1 <= x0 || b0 >= y1 || b1 <= y0 {
            continue;
        }
        let whole = signed_area(outer).abs();
        let common = shared(ring, outer);
        if common <= SLIVER * area.min(whole) {
            continue;
        }
        if common >= (1.0 - SLIVER) * whole && area > whole {
            if twice(ring, outer) {
                return (Place::On, vec![i]);
            }
            around.push(i);
            continue;
        }
        let in_hole = |hole: &Vec<Point>| {
            boxed(hole, ring) && shared(ring, hole) >= (1.0 - SLIVER) * area && !twice(hole, ring)
        };
        if common < (1.0 - SLIVER) * area || !part.polygon.holes.iter().any(in_hole) {
            return (Place::On, vec![i]);
        }
    }
    let place = if around.is_empty() {
        Place::Outside
    } else {
        Place::Around
    };
    (place, around)
}

/// Whether a ring is a plain upright rectangle, as the border of a page is.
pub(super) fn is_upright_rectangle(ring: &[Point]) -> bool {
    let [x0, y0, x1, y1] = bounds(ring);
    let area = (x1 - x0) * (y1 - y0);
    area > 0.0 && signed_area(ring).abs() >= 0.999 * area
}

/// The strip between a line and the one it follows, in mm.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Band {
    pub width: f64,
    pub widest: f64,
    pub narrowest: f64,
}

/// Points along a closed ring, at most `count` of them and evenly spread.
fn along(ring: &[Point], count: usize) -> Vec<Point> {
    let length: f64 = (0..ring.len())
        .map(|i| dist(ring[i], ring[(i + 1) % ring.len()]))
        .sum();
    let step = length / count as f64;
    let (mut points, mut next) = (vec![], 0.0);
    let mut travelled = 0.0;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let edge = dist(a, b);
        while next < travelled + edge && points.len() < count {
            let t = (next - travelled) / edge;
            points.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
            next += step;
        }
        travelled += edge;
    }
    points
}

fn distance_to(ring: &[Point], p: Point) -> f64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let d = [b[0] - a[0], b[1] - a[1]];
            let length = d[0] * d[0] + d[1] * d[1];
            let t = if length > 0.0 {
                (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            dist(p, [a[0] + t * d[0], a[1] + t * d[1]])
        })
        .fold(f64::INFINITY, f64::min)
}

/// The strip between `outer` and an `inner` ring inside it, if the inner one
/// follows the outer all the way round at a nearly constant distance of at
/// most `limit` mm.
pub(super) fn follows(outer: &[Point], inner: &[Point], limit: f64) -> Option<Band> {
    const SAMPLES: usize = 240;
    let length = |ring: &[Point]| -> f64 {
        (0..ring.len())
            .map(|i| dist(ring[i], ring[(i + 1) % ring.len()]))
            .sum()
    };
    let (outside, inside) = (signed_area(outer).abs(), signed_area(inner).abs());
    // The strip's area over its length is its mean width, which rules out nearly
    // every hole at once.
    let mean = (outside - inside) / ((length(outer) + length(inner)) / 2.0);
    if !(mean > 0.0 && mean <= 1.25 * limit) {
        return None;
    }
    let from_inner: Vec<f64> = along(inner, SAMPLES)
        .into_iter()
        .map(|p| distance_to(outer, p))
        .collect();
    let widest = from_inner.iter().copied().fold(0.0, f64::max);
    let narrowest = from_inner.iter().copied().fold(f64::INFINITY, f64::min);
    let width = from_inner.iter().sum::<f64>() / from_inner.len() as f64;
    if width > limit || (widest > TWICE_MM && widest - narrowest > 0.25 * width + 0.2) {
        return None;
    }
    // From the edge the line is further away only at corners: at the tip of a
    // pennant by ten widths. Elsewhere it is not all the way round.
    let far = along(outer, SAMPLES)
        .into_iter()
        .map(|p| distance_to(inner, p))
        .collect::<Vec<_>>();
    let near = |d: f64| d <= 1.6 * widest + 0.2;
    let reaches = far.iter().all(|&d| d <= 12.0 * widest + 0.2)
        && far.iter().filter(|&&d| near(d)).count() * 10 >= far.len() * 9;
    reaches.then_some(Band {
        width,
        widest,
        narrowest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curves::Segment;
    use crate::import::{Origin, SILENT_JOIN_MM};

    fn run(points: &[Point]) -> Piece {
        Piece {
            start: points[0],
            segments: points[1..].iter().map(|&to| Segment::Line { to }).collect(),
            source: Origin::dxf("0", "LINE"),
        }
    }

    fn rings(pieces: &[Piece], reach: f64) -> Vec<(Vec<usize>, f64)> {
        let pieces: Vec<&Piece> = pieces.iter().collect();
        let mut found: Vec<_> = closed(&pieces, reach, 0.005)
            .into_iter()
            .map(|mut r| {
                r.pieces.sort_unstable();
                (r.pieces, signed_area(&r.points).abs())
            })
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    }

    fn rectangle([x0, y0, x1, y1]: [f64; 4]) -> Vec<Point> {
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    }

    #[test]
    fn outlines_through_the_same_corners_are_the_same_only_if_their_sides_are() {
        let below = [
            [0.0, 0.0],
            [5.0, 5.0],
            [10.0, 0.0],
            [10.0, 10.0],
            [0.0, 10.0],
        ];
        let above = [
            [0.0, 0.0],
            [10.0, 0.0],
            [10.0, 10.0],
            [5.0, 5.0],
            [0.0, 10.0],
        ];
        assert!(!same(&below, &above, 0.015));
        // From another corner, the other way round and with a corner more on a side.
        let again = [
            [10.0, 0.0],
            [5.0, 5.0],
            [0.0, 0.0],
            [0.0, 7.0],
            [0.0, 10.0],
            [10.0, 10.0],
        ];
        assert!(same(&below, &again, 0.015));
    }

    #[test]
    fn lines_in_any_order_and_direction_close_into_their_outline() {
        let square = [
            run(&[[0.0, 0.0], [10.0, 0.0]]),
            run(&[[0.0, 10.0], [10.0, 10.0]]),
            run(&[[0.0, 0.0], [0.0, 10.0]]),
            run(&[[10.0, 10.0], [10.0, 0.0]]),
        ];
        assert_eq!(rings(&square, SILENT_JOIN_MM), [(vec![0, 1, 2, 3], 100.0)]);
        assert_eq!(rings(&square[..3], SILENT_JOIN_MM), []);
    }

    #[test]
    fn a_line_that_leads_nowhere_does_not_hide_the_outline_it_touches() {
        let drawn = [
            run(&[[-5.0, 0.0], [0.0, 0.0]]),
            run(&[[0.0, 0.0], [10.0, 0.0]]),
            run(&[[10.0, 0.0], [20.0, 0.0], [20.0, 5.0]]),
            run(&[[10.0, 0.0], [10.0, 10.0]]),
            run(&[[10.0, 10.0], [0.0, 10.0], [0.0, 0.0]]),
        ];
        assert_eq!(rings(&drawn, SILENT_JOIN_MM), [(vec![1, 3, 4], 100.0)]);
    }

    #[test]
    fn outlines_that_meet_at_a_corner_or_share_a_line_are_found() {
        let corner = [
            run(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]),
            run(&[[10.0, 10.0], [20.0, 10.0], [20.0, 20.0], [10.0, 10.0]]),
            run(&[[10.0, 10.0], [0.0, 10.0], [0.0, 0.0]]),
        ];
        assert_eq!(
            rings(&corner, SILENT_JOIN_MM),
            [(vec![0, 2], 100.0), (vec![1], 50.0)]
        );
        // Two rooms and the wall between them: the wall belongs to one of them.
        let rooms = [
            run(&[[10.0, 0.0], [0.0, 0.0], [0.0, 10.0], [10.0, 10.0]]),
            run(&[[10.0, 0.0], [10.0, 10.0]]),
            run(&[[10.0, 0.0], [20.0, 0.0], [20.0, 10.0], [10.0, 10.0]]),
        ];
        assert_eq!(rings(&rooms, SILENT_JOIN_MM), [(vec![0, 1], 100.0)]);
    }

    #[test]
    fn a_gap_is_bridged_only_within_the_reach() {
        let drawn = [
            run(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]]),
            run(&[[0.0, 0.3], [0.0, 10.0], [10.4, 10.0]]),
        ];
        assert_eq!(rings(&drawn, SILENT_JOIN_MM), []);
        assert_eq!(rings(&drawn, 0.35), []);
        assert_eq!(rings(&drawn, 0.5).len(), 1);
        assert_eq!(
            rings(
                &[run(&[[0.0, 0.0], [9.0, 0.0], [9.0, 9.0], [0.0, 0.4]])],
                0.5
            )
            .len(),
            1
        );
    }

    #[test]
    fn a_line_inside_the_edge_is_told_from_a_window() {
        let plate = rectangle([0.0, 0.0, 200.0, 100.0]);
        let inset = |d: f64| rectangle([d, d, 200.0 - d, 100.0 - d]);
        for d in [0.1, 1.0, 5.0] {
            let band = follows(&plate, &inset(d), 6.0).unwrap();
            assert!((band.width - d).abs() < 1e-6, "{d}: {band:?}");
            assert!((band.widest - d).abs() < 1e-6, "{d}: {band:?}");
        }
        assert_eq!(follows(&plate, &inset(10.0), 6.0), None);
        // A slot along one edge, a hole, and a window that is off centre.
        for hole in [
            [1.0, 1.0, 199.0, 2.0],
            [90.0, 40.0, 110.0, 60.0],
            [2.0, 2.0, 198.0, 92.0],
        ] {
            assert_eq!(follows(&plate, &rectangle(hole), 6.0), None, "{hole:?}");
        }
        // A copy scaled by hand is not evenly inside, but right beside the edge.
        let scaled = rectangle([1.0, 0.5, 199.0, 99.5]);
        assert!(follows(&plate, &scaled, 6.0).is_some());
        // A pennant's tip: the line is several widths from the point.
        let pennant = [[0.0, 0.0], [300.0, 30.0], [0.0, 60.0]];
        let line = [[3.0, 3.315], [269.85, 30.0], [3.0, 56.685]];
        let band = follows(&pennant, &line, 6.0).unwrap();
        assert!((band.width - 3.0).abs() < 0.05, "{band:?}");
    }
}
