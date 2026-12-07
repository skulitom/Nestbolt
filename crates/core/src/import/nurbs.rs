//! B-spline and NURBS curves split into Bézier spans by Boehm knot insertion.
//!
//! A non-rational span is an exact line, quadratic or cubic Bézier. A rational
//! span comes from the same insertion on homogeneous control points
//! `(w x, w y, w)`. A rational quadratic with end weights scaled to 1 and middle
//! weight `w` is a conic: an elliptical arc for `w < 1`, held exactly by
//! [`Segment::Arc`], and a parabola for `w = 1`, a [`Segment::Quad`]. Hyperbolas
//! (`w > 1`) and rational cubics have no exact segment; they become cubic
//! Béziers within a given distance of the curve.
use std::f64::consts::TAU;

use anyhow::{Context, Result, bail, ensure};

use crate::curves::{Affine, Point, Segment};

/// Control points of consecutive Bézier spans of a clamped or unclamped
/// B-spline over its domain `[knots[degree], knots[n]]`. Span `i` holds the
/// points `i * degree ..= i * degree + degree`; neighbours share an end.
pub(super) fn bezier_points<const N: usize>(
    degree: usize,
    knots: &[f64],
    controls: &[[f64; N]],
) -> Result<Vec<[f64; N]>> {
    ensure!(
        (1..=3).contains(&degree),
        "spline degree {degree} is not supported"
    );
    ensure!(
        controls.len() > degree && knots.len() == controls.len() + degree + 1,
        "inconsistent spline knots and control points"
    );
    let mut knots = knots.to_vec();
    let mut points = controls.to_vec();
    let (lo, hi) = (knots[degree], knots[knots.len() - degree - 1]);
    let insert = |knots: &mut Vec<f64>, points: &mut Vec<[f64; N]>, u: f64| {
        let k = (degree..knots.len() - degree - 1)
            .rev()
            .find(|&i| knots[i] <= u)
            .unwrap_or(degree);
        let mut next = points[..=k - degree].to_vec();
        for i in k - degree + 1..=k {
            let span = knots[i + degree] - knots[i];
            let a = if span == 0.0 {
                0.0
            } else {
                (u - knots[i]) / span
            };
            let (p, q) = (points[i - 1], points[i]);
            next.push(std::array::from_fn(|c| (1.0 - a) * p[c] + a * q[c]));
        }
        next.extend_from_slice(&points[k..]);
        *points = next;
        knots.insert(k + 1, u);
    };
    // Raise every knot of the domain [lo, hi], ends included, to multiplicity
    // `degree`; the control polygon then splits into Bézier spans.
    let mut distinct: Vec<f64> = knots
        .iter()
        .copied()
        .filter(|&k| k >= lo && k <= hi)
        .collect();
    distinct.dedup();
    ensure!(distinct.len() >= 2, "spline has an empty parameter domain");
    for &u in &distinct {
        while knots.iter().filter(|&&k| k == u).count() < degree {
            insert(&mut knots, &mut points, u);
        }
    }
    let first = knots.iter().position(|&k| k == lo).expect("lower knot");
    let multiplicity = knots.iter().filter(|&&k| k == lo).count();
    let skip = (first + multiplicity - 1)
        .checked_sub(degree)
        .context("spline start is not representable")?;
    let spans = distinct.len() - 1;
    ensure!(
        skip + spans * degree < points.len(),
        "inconsistent spline after knot insertion"
    );
    Ok(points[skip..=skip + spans * degree].to_vec())
}

/// Segments of a rational B-spline with positive `weights`, one per control
/// point. Curves without an exact segment are approximated by cubic Béziers
/// that stay within `tolerance` of the curve at sampled parameters; the flag
/// says whether any span needed that.
pub(super) fn rational_bspline(
    degree: usize,
    knots: &[f64],
    controls: &[Point],
    weights: &[f64],
    tolerance: f64,
) -> Result<(Point, Vec<Segment>, bool)> {
    ensure!(
        weights.len() == controls.len(),
        "rational spline has {} weights for {} control points",
        weights.len(),
        controls.len()
    );
    ensure!(
        weights.iter().all(|w| w.is_finite() && *w > 0.0),
        "rational spline weights must be finite and positive"
    );
    ensure!(
        controls.iter().flatten().all(|c| c.is_finite()),
        "spline control points must be finite"
    );
    // Work in a frame centred on the control points, so a spline far from the
    // drawing origin is converted to the same accuracy as one near it; the
    // segments are translated back at the end.
    let (lo, hi) = controls.iter().fold(
        ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
        |(lo, hi), p| {
            (
                [lo[0].min(p[0]), lo[1].min(p[1])],
                [hi[0].max(p[0]), hi[1].max(p[1])],
            )
        },
    );
    let origin = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    let homogeneous: Vec<[f64; 3]> = controls
        .iter()
        .zip(weights)
        .map(|(p, &w)| [w * (p[0] - origin[0]), w * (p[1] - origin[1]), w])
        .collect();
    let points = bezier_points(degree, knots, &homogeneous)?;
    // The spline's own extent limits how closely a curve can be checked.
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    let tolerance = tolerance.max(size * 1e-12);
    let mut segments = vec![];
    let mut approximated = false;
    for i in 0..(points.len() - 1) / degree {
        let h = &points[i * degree..=i * degree + degree];
        approximated |= rational_span(h, tolerance, &mut segments)?;
        ensure!(
            segments.len() <= 100_000,
            "rational spline needs too many segments"
        );
    }
    let back = Affine {
        m: Affine::IDENTITY.m,
        t: origin,
    };
    let segments = segments.iter().map(|s| s.transformed(&back)).collect();
    Ok((back.apply(cartesian(points[0])), segments, approximated))
}

fn cartesian(h: [f64; 3]) -> Point {
    [h[0] / h[2], h[1] / h[2]]
}

/// Append the segments of one rational Bézier span; true if approximated.
fn rational_span(h: &[[f64; 3]], tolerance: f64, out: &mut Vec<Segment>) -> Result<bool> {
    let p: Vec<Point> = h.iter().map(|&q| cartesian(q)).collect();
    let w: Vec<f64> = h.iter().map(|q| q[2]).collect();
    ensure!(
        w.iter().all(|w| w.is_finite() && *w > 0.0) && p.iter().flatten().all(|c| c.is_finite()),
        "rational spline span is not finite"
    );
    let polynomial = w.iter().all(|&x| (x - w[0]).abs() <= 1e-12 * w[0]);
    match p.len() {
        2 => out.push(Segment::Line { to: p[1] }),
        3 => {
            // Standard form: end weights 1, middle weight w1 / sqrt(w0 w2).
            let middle = w[1] / (w[0] * w[2]).sqrt();
            if polynomial || (middle - 1.0).abs() <= 1e-12 {
                out.push(Segment::Quad {
                    control: p[1],
                    to: p[2],
                });
            } else if let Some(arc) = elliptical_arc(&p, middle)
                .filter(|arc| arc_in_proportion(arc, &p) && arc_matches(arc, h, tolerance))
            {
                out.push(arc);
            } else {
                approximate(h, 0.0, 1.0, tolerance, 0, out)?;
                return Ok(true);
            }
        }
        4 if polynomial => out.push(Segment::Cubic {
            controls: [p[1], p[2]],
            to: p[3],
        }),
        4 => {
            approximate(h, 0.0, 1.0, tolerance, 0, out)?;
            return Ok(true);
        }
        n => bail!("rational spline span of {n} points is not supported"),
    }
    Ok(false)
}

/// The elliptical arc of a standard-form rational quadratic with middle
/// weight `w` in (0, 1). The tangents at the ends meet at `p[1]`, and in the
/// affine image of a unit circle the arc sweeps `2 acos(w)`.
fn elliptical_arc(p: &[Point], w: f64) -> Option<Segment> {
    if !(w > 0.0 && w < 1.0) {
        return None;
    }
    let [p0, p1, p2] = [p[0], p[1], p[2]];
    let mid = [(p0[0] + p2[0]) / 2.0, (p0[1] + p2[1]) / 2.0];
    let k = 1.0 / (1.0 - w * w);
    let center = [p1[0] + (mid[0] - p1[0]) * k, p1[1] + (mid[1] - p1[1]) * k];
    let half = w.acos();
    // Conjugate semi-diameters: E(t) = center + u cos t + v sin t, t in [0, 2 half].
    let u = [p0[0] - center[0], p0[1] - center[1]];
    let v = [(p1[0] - p0[0]) / half.tan(), (p1[1] - p0[1]) / half.tan()];
    let dot = |a: Point, b: Point| a[0] * b[0] + a[1] * b[1];
    let sweep = 2.0 * half;
    let (ru, rv) = (dot(u, u).sqrt(), dot(v, v).sqrt());
    let cross = u[0] * v[1] - u[1] * v[0];
    if (ru - rv).abs() <= 1e-12 * ru && dot(u, v).abs() <= 1e-12 * ru * rv {
        // A circle has no principal axes; start from the first control point.
        let arc = Segment::Arc {
            center,
            radii: [ru, ru],
            rotation: 0.0,
            start: u[1].atan2(u[0]),
            sweep: if cross > 0.0 { sweep } else { -sweep },
        };
        return (center.iter().all(|x| x.is_finite()) && ru > 0.0).then_some(arc);
    }
    // Principal axes at the parameter where |E - center| is greatest.
    let t0 = 0.5 * (2.0 * dot(u, v)).atan2(dot(u, u) - dot(v, v));
    let (s0, c0) = t0.sin_cos();
    let major = [u[0] * c0 + v[0] * s0, u[1] * c0 + v[1] * s0];
    let minor = [v[0] * c0 - u[0] * s0, v[1] * c0 - u[1] * s0];
    let radii = [major[0].hypot(major[1]), minor[0].hypot(minor[1])];
    let rotation = major[1].atan2(major[0]);
    let counter_clockwise = major[0] * minor[1] - major[1] * minor[0] > 0.0;
    let arc = Segment::Arc {
        center,
        radii,
        rotation,
        start: if counter_clockwise { -t0 } else { t0 },
        sweep: if counter_clockwise { sweep } else { -sweep },
    };
    let finite = center.iter().chain(&radii).all(|x| x.is_finite()) && rotation.is_finite();
    (finite && radii[1] > 1e-9 * radii[0]).then_some(arc)
}

/// Whether an arc is a sensible stand-in for a span with these control
/// points. A middle weight close to 1 puts a nearly parabolic span on an
/// ellipse that is huge beside it, which cubic Béziers follow more simply;
/// arcs of a circle down to about half a degree are kept.
fn arc_in_proportion(arc: &Segment, p: &[Point]) -> bool {
    let Segment::Arc { radii, .. } = arc else {
        return false;
    };
    let size = [(0, 1), (1, 2), (0, 2)]
        .iter()
        .map(|&(i, j)| distance(p[i], p[j]))
        .fold(0.0, f64::max);
    radii[0].max(radii[1]) <= 100.0 * size
}

/// Check an exact arc against the rational curve, at its start and at points
/// along the span, so that rounding in the conversion cannot pass unnoticed.
fn arc_matches(arc: &Segment, h: &[[f64; 3]], tolerance: f64) -> bool {
    let Segment::Arc {
        center,
        radii,
        rotation,
        start,
        sweep,
    } = *arc
    else {
        return false;
    };
    let (s, c) = rotation.sin_cos();
    let at = |t: f64| {
        let (x, y) = (radii[0] * t.cos(), radii[1] * t.sin());
        [center[0] + c * x - s * y, center[1] + s * x + c * y]
    };
    if distance(at(start), cartesian(h[0])) > tolerance
        || distance(at(start + sweep), cartesian(h[2])) > tolerance
    {
        return false;
    }
    (1..SAMPLES).all(|i| {
        let q = evaluate(h, i as f64 / SAMPLES as f64).0;
        let d = [q[0] - center[0], q[1] - center[1]];
        let local = [c * d[0] + s * d[1], c * d[1] - s * d[0]];
        let t = (local[1] / radii[1]).atan2(local[0] / radii[0]);
        let mut along = ((t - start) * sweep.signum()).rem_euclid(TAU);
        if along > TAU - 1e-9 {
            along -= TAU;
        }
        along <= sweep.abs() + 1e-9 && distance(at(t), q) <= tolerance
    })
}

const SAMPLES: usize = 16;

fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Point and derivative of a rational Bézier span at `t`, by de Casteljau on
/// the homogeneous points: B = H / W and B' = (H' - B W') / W.
fn evaluate(h: &[[f64; 3]], t: f64) -> (Point, Point) {
    let mut level = h.to_vec();
    while level.len() > 2 {
        level = level
            .windows(2)
            .map(|q| std::array::from_fn(|c| (1.0 - t) * q[0][c] + t * q[1][c]))
            .collect();
    }
    let n = (h.len() - 1) as f64;
    let value: [f64; 3] = std::array::from_fn(|c| (1.0 - t) * level[0][c] + t * level[1][c]);
    let slope: [f64; 3] = std::array::from_fn(|c| n * (level[1][c] - level[0][c]));
    let point = cartesian(value);
    (
        point,
        [
            (slope[0] - point[0] * slope[2]) / value[2],
            (slope[1] - point[1] * slope[2]) / value[2],
        ],
    )
}

/// Cubic Hermite pieces matching the span's points and tangents at their
/// ends, halved in parameter until every sample is within `tolerance` of the
/// curve point at the same parameter (which bounds the distance to the curve).
fn approximate(
    h: &[[f64; 3]],
    a: f64,
    b: f64,
    tolerance: f64,
    depth: u32,
    out: &mut Vec<Segment>,
) -> Result<()> {
    let (p0, d0) = evaluate(h, a);
    let (p3, d3) = evaluate(h, b);
    let k = (b - a) / 3.0;
    let c1 = [p0[0] + k * d0[0], p0[1] + k * d0[1]];
    let c2 = [p3[0] - k * d3[0], p3[1] - k * d3[1]];
    let fits = (1..SAMPLES).all(|i| {
        let f = i as f64 / SAMPLES as f64;
        let g = 1.0 - f;
        let weights = [g * g * g, 3.0 * g * g * f, 3.0 * g * f * f, f * f * f];
        let cubic: Point = std::array::from_fn(|c| {
            weights[0] * p0[c] + weights[1] * c1[c] + weights[2] * c2[c] + weights[3] * p3[c]
        });
        distance(cubic, evaluate(h, a + (b - a) * f).0) <= tolerance
    });
    if fits {
        out.push(Segment::Cubic {
            controls: [c1, c2],
            to: p3,
        });
        return Ok(());
    }
    ensure!(depth < 24, "rational spline approximation did not converge");
    let m = (a + b) / 2.0;
    approximate(h, a, m, tolerance, depth + 1, out)?;
    approximate(h, m, b, tolerance, depth + 1, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn points(segment: &Segment) -> Vec<Point> {
        match segment {
            Segment::Line { to } => vec![*to],
            Segment::Quad { control, to } => vec![*control, *to],
            Segment::Cubic { controls, to } => vec![controls[0], controls[1], *to],
            Segment::Arc { center, .. } => vec![*center],
        }
    }

    #[test]
    fn a_spline_far_from_the_origin_keeps_the_requested_bound() {
        // A hyperbolic span is approximated; far from the drawing origin it
        // must be split exactly as near it, not to a looser bound.
        let (knots, weights) = ([0.0, 0.0, 0.0, 1.0, 1.0, 1.0], [1.0, 3.0, 1.0]);
        let near = [[0.0, 0.0], [5.0, 8.0], [10.0, 0.0]];
        let offset = 1e9;
        let far = near.map(|p| [p[0] + offset, p[1] + offset]);
        let (start, here, approximated) =
            rational_bspline(2, &knots, &near, &weights, 5e-5).unwrap();
        let (far_start, there, far_approximated) =
            rational_bspline(2, &knots, &far, &weights, 5e-5).unwrap();
        assert!(approximated && far_approximated);
        assert_eq!(here.len(), there.len());
        let close = |a: Point, b: Point| {
            (a[0] + offset - b[0]).abs() < 1e-5 && (a[1] + offset - b[1]).abs() < 1e-5
        };
        assert!(close(start, far_start));
        for (a, b) in here.iter().zip(&there) {
            for (p, q) in points(a).into_iter().zip(points(b)) {
                assert!(close(p, q), "{p:?} {q:?}");
            }
        }
    }
}
