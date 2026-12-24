//! Text on a part: where it fits, and its strokes there.
use std::collections::BinaryHeap;

use crate::curves::{Affine, Contour, Point, bounds, contains};
use crate::import::{artwork::polyline, engraving::whole, lettering};

/// A part's frame around a text: what it can lie on and what it must keep off.
#[derive(Default)]
pub(crate) struct Ground {
    /// The outlines of the material and of its holes.
    pub rings: Vec<Vec<Point>>,
    /// Outlines of filled engraving, images and other text.
    pub solids: Vec<Vec<Point>>,
    /// Engraved lines.
    pub lines: Vec<Vec<Point>>,
}

/// Where a text goes: the middle of its box, the direction it is written in
/// (radians, counter-clockwise) and the height of its capitals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spot {
    pub center: Point,
    pub angle: f64,
    pub height: f64,
}

/// A text does not go to a roomier place once it could be this many times larger.
const ROOMY: f64 = 2.0;
/// How close the search comes to the largest height that fits.
const CLOSE: f64 = 0.02;

/// A square of the search with the largest text that fits around its middle, which
/// is negative beside the material.
struct Cell {
    center: Point,
    half: f64,
    fits: f64,
    /// No text around any point of the square can be larger.
    most: f64,
    /// The edges that can be the nearest to some point of the square.
    near: Vec<u32>,
}

impl PartialEq for Cell {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Cell {}
impl PartialOrd for Cell {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Cell {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.most.total_cmp(&other.most)
    }
}

/// How far a square around `c` grows, from its middle to its side, before it
/// touches the line from `a` to `b`.
fn square_distance(c: Point, [a, b]: [Point; 2]) -> f64 {
    let (a, b) = ([a[0] - c[0], a[1] - c[1]], [b[0] - c[0], b[1] - c[1]]);
    let d = [b[0] - a[0], b[1] - a[1]];
    let at = |t: f64| (a[0] + t * d[0]).abs().max((a[1] + t * d[1]).abs());
    // The larger of the two is least at an end, or where they are equal.
    let mut least = at(0.0).min(at(1.0));
    for (top, bottom) in [(a[1] - a[0], d[0] - d[1]), (-a[1] - a[0], d[0] + d[1])] {
        let t = top / bottom;
        if t > 0.0 && t < 1.0 {
            least = least.min(at(t));
        }
    }
    least
}

/// How long a level and an upright line through `c` can get before they meet one of
/// these edges, the shorter of the two.
fn free_line<'a>(c: Point, edges: impl Iterator<Item = &'a [Point; 2]>) -> f64 {
    let mut free = [[f64::INFINITY; 2]; 2];
    for [a, b] in edges {
        for (along, across) in [(0, 1), (1, 0)] {
            let (from, to) = (a[across] - c[across], b[across] - c[across]);
            if (from > 0.0) != (to > 0.0) {
                let at = a[along] - c[along] - from * (b[along] - a[along]) / (to - from);
                let side = &mut free[along][usize::from(at > 0.0)];
                *side = side.min(at.abs());
            }
        }
    }
    (free[0][0] + free[0][1]).min(free[1][0] + free[1][1])
}

/// The ground in a frame where a text and its air are a square whose half side is
/// the height of the capitals.
struct Search {
    ground: Ground,
    edges: Vec<[Point; 2]>,
}

impl Search {
    fn new(ground: &Ground, to: impl Fn(&Point) -> Point) -> Self {
        let map = |lines: &[Vec<Point>]| -> Vec<Vec<Point>> {
            lines.iter().map(|l| l.iter().map(&to).collect()).collect()
        };
        let ground = Ground {
            rings: map(&ground.rings),
            solids: map(&ground.solids),
            lines: map(&ground.lines),
        };
        let rings = ground.rings.iter().chain(&ground.solids);
        let edges = rings
            .flat_map(|r| (0..r.len()).map(move |i| [r[i], r[(i + 1) % r.len()]]))
            .chain((ground.lines.iter()).flat_map(|l| l.windows(2).map(|s| [s[0], s[1]])))
            .collect();
        Self { ground, edges }
    }

    fn on_material(&self, p: Point) -> bool {
        let rings = self.ground.rings.iter().filter(|r| contains(r, p));
        rings.count() % 2 == 1 && !self.ground.solids.iter().any(|s| contains(s, p))
    }

    fn cell(&self, center: Point, half: f64, within: Option<&Cell>) -> Cell {
        let distance = |&i: &u32| square_distance(center, self.edges[i as usize]);
        let all: Vec<u32>;
        let near = match within {
            Some(cell) => &cell.near,
            None => {
                all = (0..self.edges.len() as u32).collect();
                &all
            }
        };
        let distances: Vec<f64> = near.iter().map(distance).collect();
        let edge = distances.iter().copied().fold(f64::INFINITY, f64::min);
        // No edge lies between two points that are nearer to each other than to it.
        let inside = match within {
            Some(cell) if cell.fits.abs() > half => cell.fits > 0.0,
            _ => self.on_material(center),
        };
        let near: Vec<u32> = std::iter::zip(near, distances)
            .filter(|(_, d)| *d <= edge + 2.0 * half)
            .map(|(i, _)| *i)
            .collect();
        let fits = if inside { edge } else { -edge };
        let mut most = fits + half;
        if inside {
            // A text that is larger than the square of the search has its middle in it,
            // and so covers a line through it from side to side: in a long strip that
            // tells that there is no better place further along.
            let across = free_line(center, near.iter().map(|&i| &self.edges[i as usize]));
            most = most.min(half.max(across / 2.0));
        }
        Cell {
            center,
            half,
            fits,
            most,
            near,
        }
    }

    /// The place for the largest text, if `least` fits. Any with room for `enough`
    /// will do, and the middle of the part is asked first.
    fn best(&self, least: f64, enough: f64) -> Option<(Point, f64)> {
        let corners: Vec<Point> = self.ground.rings.iter().flatten().copied().collect();
        let [x0, y0, x1, y1] = bounds(&corners);
        let (w, h) = (x1 - x0, y1 - y0);
        let side = w.min(h).max(w.max(h) / 64.0);
        if !(side.is_finite() && side > 0.0) {
            return None;
        }
        let mut top = self.cell([(x0 + x1) / 2.0, (y0 + y1) / 2.0], 0.0, None);
        let half = side / 2.0;
        let steps = |length: f64| ((length / side).ceil() as usize).max(1);
        let mut queue = BinaryHeap::new();
        for i in 0..steps(w) {
            for j in 0..steps(h) {
                let center = [x0 + half + side * i as f64, y0 + half + side * j as f64];
                queue.push(self.cell(center, half, None));
            }
        }
        // The best first, until none can be better by more than a trifle.
        while let Some(next) = queue.pop() {
            let wanted = least.max(top.fits + CLOSE * top.fits.max(least));
            if top.fits >= enough || next.most < wanted {
                break;
            }
            let quarter = next.half / 2.0;
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let center = [next.center[0] + dx * quarter, next.center[1] + dy * quarter];
                queue.push(self.cell(center, quarter, Some(&next)));
            }
            if next.fits > top.fits {
                top = next;
            }
        }
        (top.fits >= least).then_some((top.center, top.fits))
    }
}

/// Directions to write in on a part: level, then upright, then along its longest
/// edge and its longer axis, for one that is slanted.
pub(crate) fn directions(rings: &[Vec<Point>]) -> [f64; 4] {
    let edges = (rings.iter()).flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])));
    let longest = edges
        .clone()
        .map(|(a, b)| [b[0] - a[0], b[1] - a[1]])
        .max_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])))
        .map_or(0.0, |d| d[1].atan2(d[0]));
    // Of the outline's points, weighted by the lengths of the edges between them.
    let (mut total, mut mean) = (0.0, [0.0; 2]);
    let mut spread = [0.0; 3];
    for pass in 0..2 {
        for (a, b) in edges.clone() {
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            if pass == 0 {
                total += length;
                mean = [mean[0] + length * middle[0], mean[1] + length * middle[1]];
            } else {
                let [x, y] = [middle[0] - mean[0], middle[1] - mean[1]];
                spread[0] += length * x * x;
                spread[1] += length * y * y;
                spread[2] += length * x * y;
            }
        }
        if pass == 0 {
            mean = mean.map(|v| v / total);
        }
    }
    let axis = (2.0 * spread[2]).atan2(spread[0] - spread[1]) / 2.0;
    [0.0, UPRIGHT, longest, axis]
}

/// From the bottom up.
pub(crate) const UPRIGHT: f64 = std::f64::consts::FRAC_PI_2;

/// A text to find a place for. Its lengths are per height of its capitals.
#[derive(Clone, Copy)]
pub(crate) struct Text {
    /// Width and height of its box.
    pub size: [f64; 2],
    /// Room to keep free around it.
    pub air: f64,
    /// The height that its capitals should have, and the least they can.
    pub height: f64,
    pub least: f64,
}

/// A place on the ground for a text. It gets its full height if that fits
/// somewhere, less if it must, and no place under its least height. An earlier one
/// of `directions` is taken unless a later one gives a larger text.
pub(crate) fn spot(ground: &Ground, directions: &[f64], text: &Text) -> Option<Spot> {
    let &Text {
        size,
        air,
        height,
        least,
    } = text;
    let half = size.map(|s| s / 2.0 + air);
    let mut angles: Vec<f64> = vec![];
    for angle in directions {
        // From left to right, or from the bottom up.
        let angle = match angle.rem_euclid(std::f64::consts::PI) {
            a if a > UPRIGHT + 1e-9 => a - std::f64::consts::PI,
            a => a,
        };
        if angle.is_finite() && !angles.iter().any(|t| (t - angle).abs() < 0.02) {
            angles.push(angle);
        }
    }
    let find = |angle: f64, least: f64| {
        let (sin, cos) = angle.sin_cos();
        let search = Search::new(ground, |p| {
            [
                (p[0] * cos + p[1] * sin) / half[0],
                (p[1] * cos - p[0] * sin) / half[1],
            ]
        });
        let (at, fits) = search.best(least, ROOMY * height)?;
        let (x, y) = (at[0] * half[0], at[1] * half[1]);
        Some(Spot {
            center: [x * cos - y * sin, x * sin + y * cos],
            angle,
            height: fits.min(height),
        })
    };
    // To look for a large text takes less time than to find the largest: where a text
    // has to shrink, it is known from one direction what the others have to beat.
    if let Some(full) = angles.iter().find_map(|a| find(*a, height)) {
        return Some(full);
    }
    let mut best: Option<Spot> = None;
    for angle in angles.into_iter().rev() {
        let least = best.map_or(least, |b| least.max(b.height / 1.05));
        best = find(angle, least).or(best);
    }
    best
}

/// A line of text as strokes around the middle of its box, with capitals of
/// height 1 and Y up.
pub(crate) struct Strokes {
    paths: Vec<Contour>,
    /// Width and height of the box.
    pub size: [f64; 2],
}

impl Strokes {
    /// `underlined` tells a 6 from a 9 whichever way up it lies. An error is the
    /// first character that the alphabet lacks.
    pub fn new(text: &str, underlined: bool) -> Result<Self, char> {
        let mut paths = lettering::contours(text)?;
        let extent = |paths: &[Contour]| {
            let points: Vec<Point> = (paths.iter())
                .filter_map(|c| polyline(c.start, &c.segments, 0.01))
                .flatten()
                .collect();
            bounds(&points)
        };
        let [mut x0, mut y0, mut x1, mut y1] = extent(&paths);
        if underlined {
            let under = |x: f64| [x, 2.5];
            paths.push(Contour {
                start: under(x0),
                segments: vec![crate::curves::Segment::Line { to: under(x1) }],
            });
            [x0, y0, x1, y1] = extent(&paths);
        }
        let scale = 1.0 / lettering::CAPITAL;
        let middle = Affine {
            m: [[scale, 0.0], [0.0, -scale]],
            t: [-scale * (x0 + x1) / 2.0, scale * (y0 + y1) / 2.0],
        };
        Ok(Self {
            paths: (paths.into_iter())
                .map(|c| whole(c).transformed(&middle))
                .collect(),
            size: [scale * (x1 - x0), scale * (y1 - y0)],
        })
    }

    /// The strokes at a place on a part. For a copy that is placed as its mirror
    /// image they are reversed, and so read the right way round there.
    pub fn at(&self, spot: &Spot, mirrored: bool) -> Vec<Contour> {
        let (sin, cos) = spot.angle.sin_cos();
        let (h, across) = (
            spot.height,
            if mirrored { -spot.height } else { spot.height },
        );
        let place = Affine {
            m: [[across * cos, -h * sin], [across * sin, h * cos]],
            t: spot.center,
        };
        self.paths.iter().map(|c| c.transformed(&place)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::{FRAC_PI_2, PI, TAU};

    fn rectangle(x: f64, y: f64, w: f64, h: f64) -> Vec<Point> {
        vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
    }

    fn turned(ring: &[Point], degrees: f64) -> Vec<Point> {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let turn = |p: &Point| [p[0] * cos - p[1] * sin, p[0] * sin + p[1] * cos];
        ring.iter().map(turn).collect()
    }

    fn circle(r: f64, points: usize) -> Vec<Point> {
        let at = |i: usize| (TAU * i as f64 / points as f64).sin_cos();
        (0..points).map(|i| [r * at(i).1, r * at(i).0]).collect()
    }

    /// `super::spot` in any direction that suits the part.
    fn spot(ground: &Ground, size: [f64; 2], height: f64, least: f64) -> Option<Spot> {
        let text = Text {
            size,
            air: 0.35,
            height,
            least,
        };
        super::spot(ground, &directions(&ground.rings), &text)
    }

    fn rings(rings: Vec<Vec<Point>>) -> Ground {
        Ground {
            rings,
            ..Default::default()
        }
    }

    /// The smallest distance from a text's box, without its air, to any edge, with
    /// a check that the box is on the material.
    fn clear(ground: &Ground, s: Spot, size: [f64; 2]) -> f64 {
        let half = size.map(|v| v / 2.0 * s.height);
        let corners: Vec<Point> =
            rectangle(-half[0], -half[1], size[0] * s.height, size[1] * s.height);
        let corners: Vec<Point> = (turned(&corners, s.angle.to_degrees()).iter())
            .map(|p| [p[0] + s.center[0], p[1] + s.center[1]])
            .collect();
        let search = Search::new(ground, |p| *p);
        assert!(search.on_material(s.center), "{s:?} is off the material");
        let mut least = f64::INFINITY;
        for [a, b] in &search.edges {
            for i in 0..=200 {
                let t = i as f64 / 200.0;
                let p = [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])];
                let q = turned(
                    &[[p[0] - s.center[0], p[1] - s.center[1]]],
                    -s.angle.to_degrees(),
                )[0];
                let out = (q[0].abs() - half[0]).max(q[1].abs() - half[1]);
                assert!(out > 0.0, "{p:?} is under the text of {s:?}, {corners:?}");
                least = least.min(out);
            }
        }
        least
    }

    #[test]
    fn a_text_goes_to_the_middle_of_a_plain_part() {
        for (w, h) in [(100.0, 60.0), (2400.0, 30.0)] {
            let ground = rings(vec![rectangle(10.0, 20.0, w, h)]);
            let s = spot(&ground, [3.0, 1.0], 5.0, 2.0).unwrap();
            let off = [s.center[0] - 10.0 - w / 2.0, s.center[1] - 20.0 - h / 2.0];
            assert!(off[0].hypot(off[1]) < 1e-9, "{s:?}");
            assert_eq!((s.angle, s.height), (0.0, 5.0));
        }
    }

    #[test]
    fn a_text_keeps_off_edges_holes_lines_and_pictures() {
        // A frame, 20 wide all round, with a line across its lower side, a picture
        // over its upper one and lines along the right.
        let ground = Ground {
            rings: vec![
                rectangle(0.0, 0.0, 200.0, 200.0),
                rectangle(20.0, 20.0, 160.0, 160.0),
            ],
            solids: vec![rectangle(0.0, 178.0, 200.0, 22.0)],
            lines: vec![
                vec![[0.0, 10.0], [200.0, 10.0]],
                vec![[190.0, 0.0], [190.0, 200.0]],
            ],
        };
        let s = spot(&ground, [2.0, 1.0], 6.0, 2.0).unwrap();
        assert_eq!(s.height, 6.0);
        assert!(s.center[0] < 20.0, "{s:?} is not on the left side");
        assert!(clear(&ground, s, [2.0, 1.0]) >= 0.35 * 6.0 - 1e-6);
    }

    #[test]
    fn a_text_turns_or_shrinks_to_fit() {
        let size = [6.0, 1.0];
        let strip = rectangle(0.0, 0.0, 8.0, 100.0);
        let upright = spot(&rings(vec![strip]), size, 4.0, 2.0).unwrap();
        assert_eq!((upright.angle, upright.height), (FRAC_PI_2, 4.0));
        for degrees in [30.0, 120.0] {
            let strip = turned(&rectangle(0.0, 0.0, 100.0, 8.0), degrees);
            let ground = rings(vec![strip]);
            let slanted = spot(&ground, size, 4.0, 2.0).unwrap();
            let angle = if degrees > 90.0 {
                degrees - 180.0
            } else {
                degrees
            };
            assert!(
                (slanted.angle.to_degrees() - angle).abs() < 1e-6 && slanted.height == 4.0,
                "{slanted:?}"
            );
            clear(&ground, slanted, size);
        }
        // A bow without a straight edge along it: its longer axis shows the way.
        let bow = |r: f64, i: usize| {
            let (sin, cos) = (PI / 180.0 * (25.0 + i as f64)).sin_cos();
            [r * cos, r * sin]
        };
        let ring = (0..=40)
            .map(|i| bow(100.0, i))
            .chain((0..=40).rev().map(|i| bow(110.0, i)))
            .collect();
        let ground = rings(vec![ring]);
        let along = spot(&ground, size, 4.0, 2.0).unwrap();
        assert!(
            (along.angle.to_degrees() + 45.0).abs() < 3.0 && along.height == 4.0,
            "{along:?}"
        );
        clear(&ground, along, size);

        let small = spot(
            &rings(vec![rectangle(0.0, 0.0, 10.0, 10.0)]),
            [2.0, 1.0],
            5.0,
            1.0,
        )
        .unwrap();
        assert!(
            small.height > 3.6 && small.height <= 10.0 / 2.7,
            "{small:?}"
        );
        assert_eq!(
            spot(
                &rings(vec![rectangle(0.0, 0.0, 3.0, 3.0)]),
                [4.0, 1.0],
                5.0,
                2.0
            ),
            None
        );
        assert_eq!(spot(&rings(vec![]), [1.0, 1.0], 5.0, 2.0), None);
    }

    #[test]
    fn a_text_finds_the_widest_place_of_a_ring() {
        // A washer whose hole is off its middle, so that the right side is widest.
        let hole = circle(30.0, 400)
            .iter()
            .map(|p| [p[0] - 8.0, p[1]])
            .collect();
        let ground = rings(vec![circle(50.0, 400), hole]);
        let s = spot(&ground, [1.2, 1.0], 40.0, 2.0).unwrap();
        assert!(s.center[0] > 30.0 && s.center[1].abs() < 6.0, "{s:?}");
        // Its box with air spans the 28 mm there, less for the bend of the edges.
        assert!(s.height > 12.0 && s.height < 28.0 / 1.7, "{s:?}");
        clear(&ground, s, [1.2, 1.0]);
    }

    #[test]
    fn no_place_is_better_than_the_one_that_is_found() {
        // Stars with a hole somewhere, some of them stretched into strips.
        let mut seed = 7_u64;
        let mut random = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1_u64 << 31) as f64
        };
        for i in 0..40 {
            let (points, stretch) = (5 + i % 9, [1.0, 4.0, 40.0][i % 3]);
            let star = |r: f64, [x, y]: Point, random: &mut dyn FnMut() -> f64| -> Vec<Point> {
                let at = |k: usize, r: f64| (TAU * k as f64 / points as f64, r);
                (0..points)
                    .map(|k| at(k, r * (0.3 + 0.7 * random())))
                    .map(|(a, r)| [stretch * (x + r * a.cos()), y + r * a.sin()])
                    .collect()
            };
            let hole = [random() - 0.5, random() - 0.5].map(|v| 8.0 * v);
            let ground = rings(vec![
                star(20.0, [0.0; 2], &mut random),
                star(3.0, hole, &mut random),
            ]);
            let search = Search::new(&ground, |p| *p);
            let (at, fits) = search.best(0.1, f64::INFINITY).unwrap();
            assert_eq!(search.cell(at, 0.0, None).fits, fits);
            let [x0, y0, x1, y1] = bounds(&ground.rings.concat());
            for k in 0..120 * 120 {
                let [u, v] = [k % 120, k / 120].map(|v| v as f64 / 119.0);
                let other = [x0 + u * (x1 - x0), y0 + v * (y1 - y0)];
                let there = search.cell(other, 0.0, None).fits;
                assert!(
                    there <= 1.0201 * fits,
                    "{i}: {there} at {other:?}, {fits} at {at:?}"
                );
            }
        }
    }

    #[test]
    fn a_long_strip_takes_no_longer_than_another_part() {
        let strip = |length: f64, width: f64, degrees: f64| {
            rings(vec![turned(&rectangle(3.0, 5.0, length, width), degrees)])
        };
        // Room for the text, for a smaller one, and for none.
        for (width, height) in [(20.0, 5.0), (6.0, 6.0 / 1.7), (0.01, 0.0)] {
            for degrees in [0.0, 90.0, 33.0] {
                let ground = strip(3000.0, width, degrees);
                let found = spot(&ground, [4.0, 1.0], 5.0, 0.2).map_or(0.0, |s| s.height);
                assert!(
                    (found - height).abs() < 0.02 * height + 1e-9,
                    "{width} {degrees}: {found}"
                );
            }
        }
    }

    #[test]
    fn a_text_reads_the_right_way_round_on_a_mirrored_copy() {
        let strokes = Strokes::new("L", false).unwrap();
        assert!((strokes.size[0] - 0.55).abs() < 1e-9 && (strokes.size[1] - 1.0).abs() < 1e-9);
        let spot = Spot {
            center: [30.0, 40.0],
            angle: 0.0,
            height: 10.0,
        };
        let ends = |mirrored: bool, flip: f64| {
            let line = strokes.at(&spot, mirrored).remove(0);
            [line.start, line.end()].map(|p| [flip * p[0], p[1]])
        };
        // Down, then to the right: also once the whole copy is mirrored.
        let [top, corner] = ends(false, 1.0);
        assert!(top[1] > corner[1] && corner[0] > top[0]);
        let [top, corner] = ends(true, -1.0);
        assert!(top[1] > corner[1] && corner[0] > top[0]);
    }

    #[test]
    fn a_line_under_a_number_is_part_of_its_box() {
        let [plain, under] = [false, true].map(|u| Strokes::new("6", u).unwrap());
        assert_eq!(plain.size[0], under.size[0]);
        assert!((under.size[1] - plain.size[1] - 0.25).abs() < 1e-9);
        assert_eq!(Strokes::new("A 棚", false).err(), Some('棚'));
    }
}
