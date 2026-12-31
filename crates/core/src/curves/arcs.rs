//! Splines and elliptical arcs as circular arcs, for software that reads no others.
use std::f64::consts::{PI, TAU};

use super::{Contour, Point, Segment};

/// Farthest that `dxf_arcs` files are from the drawn curve, in mm.
pub(crate) const WITHIN_MM: f64 = 0.01;
/// Points compared along each piece.
const SAMPLES: usize = 24;
/// Halvings of one segment before a chord has to do.
const DEPTH: u32 = 14;

/// The same outline in lines and circular arcs, within `tolerance`. What is a
/// line or a circular arc already stays exactly as it is.
pub(crate) fn lines_and_arcs(contour: &Contour, tolerance: f64) -> Contour {
    let mut from = contour.start;
    let mut segments = Vec::with_capacity(contour.segments.len());
    for segment in &contour.segments {
        let to = segment.end();
        if segment.is_plain() {
            segments.push(segment.clone());
        } else {
            let at = |t: f64| match t {
                0.0 => from,
                1.0 => to,
                t => segment.at(from, t),
            };
            fit(&at, [0.0, 1.0], tolerance, 0, &mut segments);
        }
        from = to;
    }
    Contour {
        start: contour.start,
        segments,
    }
}

fn fit(
    at: &dyn Fn(f64) -> Point,
    [t0, t1]: [f64; 2],
    tolerance: f64,
    depth: u32,
    out: &mut Vec<Segment>,
) {
    let points: Vec<Point> = (0..=SAMPLES)
        .map(|k| at(t0 + (t1 - t0) * k as f64 / SAMPLES as f64))
        .collect();
    // The curve may bulge a little more between the points.
    let near = 0.8 * tolerance;
    let to = points[SAMPLES];
    if depth == DEPTH || straight(&points, near) {
        out.push(Segment::Line { to });
    } else if let Some(arc) = through(&points, near) {
        out.push(arc);
    } else {
        let middle = (t0 + t1) / 2.0;
        fit(at, [t0, middle], tolerance, depth + 1, out);
        fit(at, [middle, t1], tolerance, depth + 1, out);
    }
}

fn straight(points: &[Point], near: f64) -> bool {
    let (a, b) = (points[0], points[points.len() - 1]);
    let d = [b[0] - a[0], b[1] - a[1]];
    let length = d[0].hypot(d[1]);
    let mut before = 0.0;
    length > 0.0
        && points.iter().all(|p| {
            let v = [p[0] - a[0], p[1] - a[1]];
            let along = (v[0] * d[0] + v[1] * d[1]) / length;
            let across = (v[0] * d[1] - v[1] * d[0]) / length;
            // A curve that turns back is no line, however close.
            let onward = along >= before - near;
            before = along;
            onward && across.abs() <= near
        })
}

/// The arc through the first, middle and last point, if the others are near it.
fn through(points: &[Point], near: f64) -> Option<Segment> {
    let [a, m, b] = [0, points.len() / 2, points.len() - 1].map(|i| points[i]);
    let (u, v) = ([m[0] - a[0], m[1] - a[1]], [b[0] - a[0], b[1] - a[1]]);
    let cross = 2.0 * (u[0] * v[1] - u[1] * v[0]);
    let (uu, vv) = (u[0] * u[0] + u[1] * u[1], v[0] * v[0] + v[1] * v[1]);
    if cross.abs() <= 1e-9 * (uu + vv) {
        return None;
    }
    let c = [
        (v[1] * uu - u[1] * vv) / cross,
        (u[0] * vv - v[0] * uu) / cross,
    ];
    let radius = c[0].hypot(c[1]);
    let center = [a[0] + c[0], a[1] + c[1]];
    let angle = |p: Point| (p[1] - center[1]).atan2(p[0] - center[0]);
    let start = angle(a);
    let turn = cross.signum();
    let mut sweep = 0.0;
    let mut from = start;
    for &p in &points[1..] {
        let r = (p[0] - center[0]).hypot(p[1] - center[1]);
        let step = (turn * (angle(p) - from)).rem_euclid(TAU);
        if (r - radius).abs() > near || step > PI / 2.0 {
            return None;
        }
        sweep += step;
        from = angle(p);
    }
    (sweep <= 1.5 * PI).then_some(Segment::Arc {
        center,
        radii: [radius, radius],
        rotation: 0.0,
        start,
        sweep: turn * sweep,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn distance(p: Point, line: &[Point]) -> f64 {
        line.windows(2)
            .map(|w| {
                let d = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
                let v = [p[0] - w[0][0], p[1] - w[0][1]];
                let along = (v[0] * d[0] + v[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-300);
                let t = along.clamp(0.0, 1.0);
                (v[0] - t * d[0]).hypot(v[1] - t * d[1])
            })
            .fold(f64::INFINITY, f64::min)
    }

    fn fine(contour: &Contour) -> Vec<Point> {
        let (mut points, mut from) = (vec![contour.start], contour.start);
        for s in &contour.segments {
            s.flatten(from, 1e-4, &mut points).unwrap();
            from = s.end();
        }
        points
    }

    /// Fits the segment, checks both ways that it is near, and gives the arcs.
    fn fitted(start: Point, segment: Segment) -> Vec<Segment> {
        let drawn = Contour {
            start,
            segments: vec![segment],
        };
        let plain = lines_and_arcs(&drawn, WITHIN_MM);
        assert!(plain.segments.iter().all(Segment::is_plain));
        let (a, b) = (fine(&drawn), fine(&plain));
        for (points, line) in [(&a, &b), (&b, &a)] {
            for p in points {
                let off = distance(*p, line);
                assert!(off <= WITHIN_MM + 2e-4, "{off} mm off at {p:?}");
            }
        }
        let [end, wanted] = [&plain, &drawn].map(|c| c.segments.last().unwrap().end());
        assert!((end[0] - wanted[0]).hypot(end[1] - wanted[1]) < 1e-9);
        plain.segments
    }

    #[test]
    fn curves_become_few_arcs_close_to_them() {
        let cubic = |controls, to| Segment::Cubic { controls, to };
        // A quarter circle as programs draw it is one arc.
        let k = 0.552_284_75 * 20.0;
        let quarter = fitted([20.0, 0.0], cubic([[20.0, k], [k, 20.0]], [0.0, 20.0]));
        assert_eq!(quarter.len(), 1);
        // An S, a loop, a cusp and a hairpin.
        let s = fitted(
            [0.0, 0.0],
            cubic([[80.0, 0.0], [20.0, 60.0]], [100.0, 60.0]),
        );
        assert!((2..40).contains(&s.len()), "{}", s.len());
        fitted(
            [0.0, 0.0],
            cubic([[120.0, 80.0], [-60.0, 80.0]], [60.0, 0.0]),
        );
        fitted([0.0, 0.0], cubic([[60.0, 60.0], [0.0, 60.0]], [60.0, 0.0]));
        fitted([0.0, 0.0], cubic([[90.0, 0.0], [90.0, 0.0]], [10.0, 0.0]));
        fitted(
            [0.0, 0.0],
            Segment::Quad {
                control: [50.0, 300.0],
                to: [100.0, 0.0],
            },
        );
        // Whole ellipses, one of them very flat, both ways round.
        for (radii, sweep) in [([60.0, 25.0], TAU), ([200.0, 3.0], -TAU)] {
            let whole = Segment::Arc {
                center: [5.0, 5.0],
                radii,
                rotation: 0.4,
                start: 1.0,
                sweep,
            };
            let start = whole.at([0.0; 2], 0.0);
            let arcs = fitted(start, whole).len();
            assert!((4..130).contains(&arcs), "{arcs}");
        }
    }

    #[test]
    fn lines_and_circular_arcs_stay_as_drawn() {
        let circle = Segment::Arc {
            center: [0.0, 0.0],
            radii: [5.0, 5.0],
            rotation: 0.0,
            start: 0.0,
            sweep: TAU,
        };
        let drawn = Contour {
            start: [5.0, 0.0],
            segments: vec![circle, Segment::Line { to: [9.0, 0.0] }],
        };
        assert_eq!(lines_and_arcs(&drawn, WITHIN_MM), drawn);
    }
}
