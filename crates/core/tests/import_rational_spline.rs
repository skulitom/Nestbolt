//! Rational DXF SPLINEs (flag 4 with group-41 weights): conics become exact
//! arcs, other spans cubic Béziers checked against a homogeneous de Boor.
use std::f64::consts::{FRAC_1_SQRT_2, PI};

use nestbolt_core::curves::{Point, Segment};
use nestbolt_core::import::{Import, ImportEntry, Options, SkipReason, import_dxf};

const HEADER: &str = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
    0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n1\n\
    0\nLAYER\n2\nCUT\n70\n0\n62\n7\n0\nENDTAB\n0\nENDSEC\n";
const ENTITIES: &str = "0\nSECTION\n2\nENTITIES\n";
const FOOTER: &str = "0\nENDSEC\n0\nEOF\n";

fn dxf(entities: &str) -> String {
    format!("{HEADER}{ENTITIES}{entities}{FOOTER}")
}

fn spline(flags: u32, degree: usize, knots: &[f64], controls: &[Point], weights: &[f64]) -> String {
    let mut s = format!(
        "0\nSPLINE\n8\nCUT\n70\n{flags}\n71\n{degree}\n72\n{}\n73\n{}\n",
        knots.len(),
        controls.len()
    );
    for k in knots {
        s += &format!("40\n{k}\n");
    }
    for w in weights {
        s += &format!("41\n{w}\n");
    }
    for p in controls {
        s += &format!("10\n{}\n20\n{}\n30\n0\n", p[0], p[1]);
    }
    s
}

fn line(a: Point, b: Point) -> String {
    format!(
        "0\nLINE\n8\nCUT\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
        a[0], a[1], b[0], b[1]
    )
}

fn dist(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn point_segment(p: Point, a: Point, b: Point) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    if len2 == 0.0 {
        return dist(p, a);
    }
    let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0);
    dist(p, [a[0] + t * d[0], a[1] + t * d[1]])
}

fn polyline_distance(p: Point, line: &[Point]) -> f64 {
    line.windows(2)
        .map(|s| point_segment(p, s[0], s[1]))
        .fold(f64::INFINITY, f64::min)
}

/// The standard NURBS circle: nine control points on a square, weight
/// sqrt(2)/2 at the corners, double interior knots.
const CIRCLE_KNOTS: [f64; 12] = [
    0.0, 0.0, 0.0, 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1.0, 1.0, 1.0,
];
const UNIT_SQUARE: [Point; 9] = [
    [1.0, 0.0],
    [1.0, 1.0],
    [0.0, 1.0],
    [-1.0, 1.0],
    [-1.0, 0.0],
    [-1.0, -1.0],
    [0.0, -1.0],
    [1.0, -1.0],
    [1.0, 0.0],
];
const CIRCLE_WEIGHTS: [f64; 9] = [
    1.0,
    FRAC_1_SQRT_2,
    1.0,
    FRAC_1_SQRT_2,
    1.0,
    FRAC_1_SQRT_2,
    1.0,
    FRAC_1_SQRT_2,
    1.0,
];

fn arcs(import: &Import) -> Vec<(Point, [f64; 2], f64, f64)> {
    import.parts[0]
        .outer
        .segments
        .iter()
        .filter_map(|s| match *s {
            Segment::Arc {
                center,
                radii,
                rotation,
                sweep,
                ..
            } => Some((center, radii, rotation, sweep)),
            _ => None,
        })
        .collect()
}

fn approximated(import: &Import) -> Vec<f64> {
    import
        .report
        .entries
        .iter()
        .filter_map(|e| match e {
            ImportEntry::RationalSplineApproximated { within_mm, .. } => Some(*within_mm),
            _ => None,
        })
        .collect()
}

/// The circle from issue #54: radius 50 about (50, 50), written as in its DXF.
#[test]
fn nurbs_circle_imports_as_four_exact_arcs() {
    let controls: Vec<Point> = UNIT_SQUARE
        .iter()
        .map(|p| [50.0 + 50.0 * p[0], 50.0 + 50.0 * p[1]])
        .collect();
    let text = dxf(&spline(12, 2, &CIRCLE_KNOTS, &controls, &CIRCLE_WEIGHTS));
    let import = import_dxf(&text, &Options::default()).unwrap();
    assert_eq!(import.parts.len(), 1, "{:?}", import.warnings);
    assert!(import.warnings.is_empty(), "{:?}", import.warnings);
    let exact = PI * 2500.0;
    let part = &import.parts[0];
    // Chords sit inside the arc by at most the 0.005 mm tolerance, as for a CIRCLE.
    assert!(
        (part.area - exact).abs() / exact < 1e-3,
        "area {}",
        part.area
    );
    let circle = import_dxf(
        &dxf("0\nCIRCLE\n8\nCUT\n10\n50\n20\n50\n40\n50\n"),
        &Options::default(),
    )
    .unwrap();
    assert!(
        (part.area - circle.parts[0].area).abs() < 0.05,
        "{} vs {}",
        part.area,
        circle.parts[0].area
    );
    // Four quarter arcs. As for a CIRCLE, a closing line may join the last
    // arc's computed end to the start where they differ by rounding.
    let found = arcs(&import);
    assert_eq!(found.len(), 4, "{:?}", part.outer);
    let mut from = part.outer.start;
    for segment in &part.outer.segments {
        if let Segment::Line { to } = segment {
            assert!(dist(from, *to) < 1e-9, "{:?}", part.outer);
        }
        from = segment.end();
    }
    let mut turn = 0.0;
    for (center, radii, _, sweep) in found {
        assert!(dist(center, [50.0, 50.0]) < 1e-9, "{center:?}");
        assert!((radii[0] - 50.0).abs() < 1e-9 && (radii[1] - 50.0).abs() < 1e-9);
        turn += sweep.abs();
    }
    assert!((turn - 2.0 * PI).abs() < 1e-9);
    assert!(part.polygon.outer.len() > 100);
    for &v in &part.polygon.outer {
        assert!((dist(v, [50.0, 50.0]) - 50.0).abs() < 1e-9, "{v:?}");
    }
}

/// An ellipse as the affine image of the NURBS circle, rotated 30 degrees,
/// with each span's weights rescaled so that no end weight is 1.
#[test]
fn rational_ellipse_imports_as_exact_elliptical_arcs() {
    let (s, c) = (PI / 6.0).sin_cos();
    let map = |p: Point| {
        let (x, y) = (60.0 * p[0], 25.0 * p[1]);
        [100.0 + c * x - s * y, 80.0 + s * x + c * y]
    };
    let controls: Vec<Point> = UNIT_SQUARE.iter().map(|&p| map(p)).collect();
    // A span (a, m, b) keeps its conic when m / sqrt(a b) is unchanged.
    let ends: [f64; 5] = [1.5, 2.0, 0.5, 3.0, 0.8];
    let mut weights = vec![];
    for k in 0..4 {
        weights.push(ends[k]);
        weights.push(FRAC_1_SQRT_2 * (ends[k] * ends[k + 1]).sqrt());
    }
    weights.push(ends[4]);
    let text = dxf(&spline(12, 2, &CIRCLE_KNOTS, &controls, &weights));
    let import = import_dxf(&text, &Options::default()).unwrap();
    assert_eq!(import.parts.len(), 1, "{:?}", import.warnings);
    assert!(approximated(&import).is_empty(), "{:?}", import.warnings);
    let exact = PI * 60.0 * 25.0;
    assert!((import.parts[0].area - exact).abs() / exact < 1e-3);
    let found = arcs(&import);
    assert_eq!(found.len(), 4);
    for (center, radii, rotation, _) in found {
        assert!(dist(center, [100.0, 80.0]) < 1e-9, "{center:?}");
        let (major, minor, axis) = if radii[0] > radii[1] {
            (radii[0], radii[1], rotation)
        } else {
            (radii[1], radii[0], rotation - PI / 2.0)
        };
        assert!((major - 60.0).abs() < 1e-9 && (minor - 25.0).abs() < 1e-9);
        let turn = (axis - PI / 6.0).rem_euclid(PI);
        assert!(turn < 1e-9 || PI - turn < 1e-9, "axis {axis}");
    }
    for &v in &import.parts[0].polygon.outer {
        let d = [v[0] - 100.0, v[1] - 80.0];
        let (x, y) = (c * d[0] + s * d[1], c * d[1] - s * d[0]);
        assert!(((x / 60.0).powi(2) + (y / 25.0).powi(2) - 1.0).abs() < 1e-9);
    }
}

/// A 120-degree elliptical arc (middle weight 1/2) closed through its
/// centre, drawn in both directions.
#[test]
fn rational_elliptical_arc_closes_a_sector() {
    let (s, c) = (PI / 6.0).sin_cos();
    for mirrored in [false, true] {
        let map = |p: Point| {
            let x = if mirrored { -60.0 * p[0] } else { 60.0 * p[0] };
            let y = 25.0 * p[1];
            [100.0 + c * x - s * y, 80.0 + s * x + c * y]
        };
        let unit = [[1.0, 0.0], [1.0, 3f64.sqrt()], [-0.5, 3f64.sqrt() / 2.0]];
        let p: Vec<Point> = unit.iter().map(|&q| map(q)).collect();
        // Standard middle weight 0.5 = 0.5 / sqrt(2 * 0.5).
        let text = dxf(&format!(
            "{}{}{}",
            spline(12, 2, &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0], &p, &[2.0, 0.5, 0.5]),
            line(p[2], [100.0, 80.0]),
            line([100.0, 80.0], p[0]),
        ));
        let import = import_dxf(&text, &Options::default()).unwrap();
        assert_eq!(import.parts.len(), 1, "{:?}", import.warnings);
        assert!(import.report.open_contours.is_empty());
        assert!(approximated(&import).is_empty());
        let exact = PI / 3.0 * 60.0 * 25.0;
        let area = import.parts[0].area;
        assert!((area - exact).abs() / exact < 1e-3, "area {area}");
        let found = arcs(&import);
        assert_eq!(found.len(), 1);
        assert!(dist(found[0].0, [100.0, 80.0]) < 1e-9);
        assert!((found[0].3.abs() - 2.0 * PI / 3.0).abs() < 1e-12);
    }
}

/// Issue #54: a quarter circle as a rational SPLINE and two LINEs close.
#[test]
fn quarter_circle_spline_and_two_lines_close_a_contour() {
    let p = [[50.0, 0.0], [50.0, 50.0], [0.0, 50.0]];
    let text = dxf(&format!(
        "{}{}{}",
        spline(
            12,
            2,
            &[0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            &p,
            &[1.0, FRAC_1_SQRT_2, 1.0]
        ),
        line([0.0, 50.0], [0.0, 0.0]),
        line([0.0, 0.0], [50.0, 0.0]),
    ));
    let import = import_dxf(&text, &Options::default()).unwrap();
    assert_eq!(import.parts.len(), 1, "{:?}", import.warnings);
    assert!(import.report.open_contours.is_empty());
    assert!(import.warnings.is_empty(), "{:?}", import.warnings);
    let exact = PI * 2500.0 / 4.0;
    assert!((import.parts[0].area - exact).abs() / exact < 1e-3);
    let found = arcs(&import);
    assert_eq!(found.len(), 1);
    assert!(dist(found[0].0, [0.0, 0.0]) < 1e-9);
}

/// Independent reference: de Boor's algorithm on homogeneous points.
fn de_boor(degree: usize, knots: &[f64], controls: &[Point], weights: &[f64], u: f64) -> Point {
    let n = controls.len();
    let mut k = degree;
    while k + 1 < n && knots[k + 1] <= u {
        k += 1;
    }
    let mut d: Vec<[f64; 3]> = (0..=degree)
        .map(|j| {
            let i = j + k - degree;
            let w = weights[i];
            [w * controls[i][0], w * controls[i][1], w]
        })
        .collect();
    for r in 1..=degree {
        for j in (r..=degree).rev() {
            let i = j + k - degree;
            let a = (u - knots[i]) / (knots[i + degree + 1 - r] - knots[i]);
            let (previous, current) = (d[j - 1], d[j]);
            d[j] = std::array::from_fn(|c| (1.0 - a) * previous[c] + a * current[c]);
        }
    }
    [d[degree][0] / d[degree][2], d[degree][1] / d[degree][2]]
}

/// Compare the imported spline (the contour without its closing LINE) with
/// the reference curve both ways, scaled by `scale` mm per unit.
fn check_against_de_boor(
    import: &Import,
    degree: usize,
    knots: &[f64],
    controls: &[Point],
    weights: &[f64],
    scale: f64,
    within: f64,
) {
    const FLATTEN: f64 = 1e-6;
    let (lo, hi) = (knots[degree], knots[knots.len() - degree - 1]);
    let curve = |u: f64| {
        let p = de_boor(degree, knots, controls, weights, u);
        [p[0] * scale, p[1] * scale]
    };
    let samples: Vec<(f64, Point)> = (0..=2_000)
        .map(|i| {
            let u = lo + (hi - lo) * f64::from(i) / 2_000.0;
            (u, curve(u))
        })
        .collect();
    // Distance to the reference curve: the nearest sample, then a ternary
    // search between its neighbours.
    let to_reference = |p: Point| {
        let i = (0..samples.len())
            .min_by(|&a, &b| dist(p, samples[a].1).total_cmp(&dist(p, samples[b].1)))
            .unwrap();
        let (mut a, mut b) = (
            samples[i.saturating_sub(1)].0,
            samples[(i + 1).min(samples.len() - 1)].0,
        );
        for _ in 0..80 {
            let (m1, m2) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
            if dist(p, curve(m1)) < dist(p, curve(m2)) {
                b = m2;
            } else {
                a = m1;
            }
        }
        dist(p, curve((a + b) / 2.0))
    };
    // The contour may start inside the spline, so keep each segment apart.
    let contour = &import.parts[0].outer;
    let mut pieces = vec![];
    let mut from = contour.start;
    for segment in &contour.segments {
        if !matches!(segment, Segment::Line { .. }) {
            let mut points = vec![from];
            segment.flatten(from, FLATTEN, &mut points).unwrap();
            pieces.push(points);
        }
        from = segment.end();
    }
    assert!(!pieces.is_empty());
    for &(_, p) in samples.iter().step_by(4) {
        let d = pieces
            .iter()
            .map(|line| polyline_distance(p, line))
            .fold(f64::INFINITY, f64::min);
        assert!(d <= within + FLATTEN, "reference {p:?} is {d} mm away");
    }
    let vertices: Vec<Point> = pieces.concat();
    for &p in vertices.iter().step_by(vertices.len().div_ceil(1_500)) {
        let d = to_reference(p);
        assert!(d <= within + 1e-9, "imported {p:?} is {d} mm away");
    }
}

#[test]
fn rational_cubic_spline_matches_homogeneous_de_boor() {
    let knots = [0.0, 0.0, 0.0, 0.0, 0.3, 0.55, 1.0, 1.0, 1.0, 1.0];
    let controls = [
        [0.0, 0.0],
        [20.0, 60.0],
        [60.0, 80.0],
        [100.0, 40.0],
        [140.0, 70.0],
        [180.0, 0.0],
    ];
    let weights = [1.0, 3.0, 0.5, 2.0, 0.7, 1.2];
    let text = dxf(&format!(
        "{}{}",
        spline(12, 3, &knots, &controls, &weights),
        line([180.0, 0.0], [0.0, 0.0])
    ));
    let import = import_dxf(&text, &Options::default()).unwrap();
    assert_eq!(import.parts.len(), 1, "{:?}", import.warnings);
    assert_eq!(approximated(&import), [0.005 * 0.01]);
    let message = import
        .warnings
        .iter()
        .find(|w| w.contains("rational spline imported with cubic"))
        .unwrap();
    assert!(message.starts_with("CUT:SPLINE: "), "{message}");
    assert!(
        import.parts[0]
            .outer
            .segments
            .iter()
            .all(|s| matches!(s, Segment::Cubic { .. } | Segment::Line { .. }))
    );
    check_against_de_boor(&import, 3, &knots, &controls, &weights, 1.0, 0.005 * 0.01);
}

/// A middle weight above 1 is a hyperbola: approximated, also inside a
/// block scaled tenfold, where the bound still holds in millimetres.
#[test]
fn hyperbolic_span_is_approximated_within_the_bound_in_mm() {
    let knots = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let controls = [[0.0, 0.0], [5.0, 8.0], [10.0, 0.0]];
    let weights = [1.0, 3.0, 1.0];
    let entities = format!(
        "{}{}",
        spline(12, 2, &knots, &controls, &weights),
        line([10.0, 0.0], [0.0, 0.0])
    );
    for tolerance in [0.005, 0.05] {
        let options = Options {
            tolerance,
            ..Options::default()
        };
        let within = tolerance * 0.01;
        let direct = import_dxf(&dxf(&entities), &options).unwrap();
        assert_eq!(direct.parts.len(), 1, "{:?}", direct.warnings);
        assert_eq!(approximated(&direct), [within]);
        check_against_de_boor(&direct, 2, &knots, &controls, &weights, 1.0, within);
        let blocks = format!(
            "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nB\n10\n0\n20\n0\n{entities}0\nENDBLK\n0\nENDSEC\n"
        );
        let insert = "0\nINSERT\n8\nCUT\n2\nB\n10\n0\n20\n0\n41\n10\n42\n10\n";
        let scaled = import_dxf(
            &format!("{HEADER}{blocks}{ENTITIES}{insert}{FOOTER}"),
            &options,
        )
        .unwrap();
        assert_eq!(scaled.parts.len(), 1, "{:?}", scaled.warnings);
        check_against_de_boor(&scaled, 2, &knots, &controls, &weights, 10.0, within);
    }
}

/// Middle weights just either side of 1, where the ellipse's centre runs off
/// towards infinity, still follow the curve: an inexact arc is replaced by
/// cubic Béziers rather than imported.
#[test]
fn nearly_parabolic_spans_stay_on_the_curve() {
    let knots = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let controls = [[0.0, 0.0], [50.0, 80.0], [100.0, 0.0]];
    for middle in [1.0 - 1e-6, 1.0 - 1e-9, 1.0 - 1e-13, 1.0 + 1e-9, 0.2, 5.0] {
        let weights = [1.0, middle, 1.0];
        let text = dxf(&format!(
            "{}{}",
            spline(12, 2, &knots, &controls, &weights),
            line([100.0, 0.0], [0.0, 0.0])
        ));
        let import = import_dxf(&text, &Options::default()).unwrap();
        assert_eq!(import.parts.len(), 1, "{middle}: {:?}", import.warnings);
        check_against_de_boor(&import, 2, &knots, &controls, &weights, 1.0, 0.005 * 0.01);
    }
}

/// Weights that are all 1 keep today's exact result; equal weights other than
/// 1 give the same polynomial spans.
#[test]
fn non_rational_splines_are_unchanged() {
    let knots = [0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0];
    let controls = [
        [0.0, 0.0],
        [10.0, 30.0],
        [30.0, 40.0],
        [50.0, 10.0],
        [60.0, 0.0],
    ];
    let close = line([60.0, 0.0], [0.0, 0.0]);
    let read = |flags: u32, weights: &[f64]| {
        let text = dxf(&format!(
            "{}{close}",
            spline(flags, 3, &knots, &controls, weights)
        ));
        import_dxf(&text, &Options::default()).unwrap()
    };
    let plain = read(8, &[]);
    assert!(plain.warnings.is_empty(), "{:?}", plain.warnings);
    let ones = read(12, &[1.0; 5]);
    assert_eq!(ones.parts[0].outer, plain.parts[0].outer);
    assert_eq!(ones.parts[0].polygon.outer, plain.parts[0].polygon.outer);
    assert_eq!(ones.warnings, plain.warnings);
    // Weights without the rational flag are ignored, as before.
    let unflagged = read(8, &[1.0, 2.0, 3.0, 2.0, 1.0]);
    assert_eq!(unflagged.parts[0].outer, plain.parts[0].outer);
    let uniform = read(12, &[2.5; 5]);
    assert!(uniform.warnings.is_empty(), "{:?}", uniform.warnings);
    let (a, b) = (&uniform.parts[0].outer, &plain.parts[0].outer);
    assert_eq!(a.segments.len(), b.segments.len());
    assert!(dist(a.start, b.start) < 1e-9);
    for (x, y) in a.segments.iter().zip(&b.segments) {
        match (x, y) {
            (Segment::Cubic { controls: c, to: t }, Segment::Cubic { controls: d, to: u }) => {
                assert!(dist(c[0], d[0]) < 1e-9 && dist(c[1], d[1]) < 1e-9 && dist(*t, *u) < 1e-9);
            }
            (Segment::Line { to: t }, Segment::Line { to: u }) => assert!(dist(*t, *u) < 1e-9),
            other => panic!("segment kinds differ: {other:?}"),
        }
    }
}

#[test]
fn invalid_weights_still_skip_the_spline() {
    let p = [[50.0, 0.0], [50.0, 50.0], [0.0, 50.0]];
    let knots = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
    let square = format!(
        "{}{}{}{}",
        line([100.0, 0.0], [110.0, 0.0]),
        line([110.0, 0.0], [110.0, 10.0]),
        line([110.0, 10.0], [100.0, 10.0]),
        line([100.0, 10.0], [100.0, 0.0])
    );
    for (weights, problem) in [
        (
            vec![1.0, 0.0, 1.0],
            "its weights must be finite and positive",
        ),
        (
            vec![1.0, -0.5, 1.0],
            "its weights must be finite and positive",
        ),
        (
            vec![1.0, 0.5],
            "its weights (2) don't match its control points (3)",
        ),
    ] {
        let text = dxf(&format!("{}{square}", spline(12, 2, &knots, &p, &weights)));
        let import = import_dxf(&text, &Options::default()).unwrap();
        assert_eq!(import.parts.len(), 1);
        let i = import
            .warnings
            .iter()
            .position(|w| w == &format!("CUT:SPLINE: rational spline skipped; {problem}"))
            .unwrap_or_else(|| panic!("{:?}", import.warnings));
        assert!(matches!(
            import.report.entries[i],
            ImportEntry::Skipped {
                reason: SkipReason::RationalSpline,
                ..
            }
        ));
    }
}
