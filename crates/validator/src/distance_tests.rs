//! Exact-output comparison against the original exhaustive distance calculation.
use super::*;
use proptest::{
    prelude::*,
    test_runner::{Config, RngSeed, TestRunner},
};

fn exhaustive(a: &Paths64, b: &Paths64) -> f64 {
    let mut minimum = f64::INFINITY;
    for (a0, a1) in a.iter().flat_map(edges) {
        for (b0, b1) in b.iter().flat_map(edges) {
            if segments_touch(a0, a1, b0, b1) {
                return 0.0;
            }
            minimum = minimum
                .min(point_segment_distance(a0, b0, b1))
                .min(point_segment_distance(a1, b0, b1))
                .min(point_segment_distance(b0, a0, a1))
                .min(point_segment_distance(b1, a0, a1));
        }
    }
    minimum
}

#[test]
fn pruned_distances_equal_exhaustive_distances_at_all_supported_scales() {
    let mut runner = TestRunner::new(Config {
        cases: 3000,
        rng_seed: RngSeed::Fixed(0x44495354414e4345),
        ..Config::default()
    });
    let ring = proptest::collection::vec((-40i64..41, -40i64..41), 3..48);
    runner
        .run(
            &(
                ring.clone(),
                ring,
                -100i64..101,
                -100i64..101,
                prop_oneof![Just(1i64), Just(1_000_000i64), Just(10_000_000_000i64)],
            ),
            |(a, b, dx, dy, scale)| {
                let make = |points: Vec<(i64, i64)>, x: i64, y: i64| -> Paths64 {
                    vec![
                        points
                            .into_iter()
                            .map(|(px, py)| Point64::new((px + x) * scale, (py + y) * scale))
                            .collect(),
                    ]
                };
                let a = make(a, 0, 0);
                let b = make(b, dx, dy);
                prop_assert_eq!(boundary_distance(&a, &b), exhaustive(&a, &b));
                prop_assert_eq!(boundary_distance(&b, &a), exhaustive(&b, &a));
                Ok(())
            },
        )
        .unwrap();
}

#[test]
fn pruning_preserves_near_touching_curves_and_multiple_components() {
    let circle = |radius: f64, x: f64, y: f64| -> Path64 {
        (0..256)
            .map(|i| {
                let (s, c) = (f64::from(i) * std::f64::consts::TAU / 256.0).sin_cos();
                Point64::new(
                    (x + radius * c).round() as i64,
                    (y + radius * s).round() as i64,
                )
            })
            .collect()
    };
    for origin in [0.0, 9_000_000_000_000.0] {
        let a = vec![
            circle(1_000_000.0, origin, origin),
            circle(300_000.0, origin, origin),
        ];
        for gap in [-1.0, 0.0, 1.0, 2.0, 3.0, 1_000_000.0] {
            let b = vec![circle(1_000_000.0, origin + 2_000_000.0 + gap, origin)];
            assert_eq!(boundary_distance(&a, &b), exhaustive(&a, &b));
        }
        let nested = vec![circle(100_000.0, origin, origin)];
        assert_eq!(boundary_distance(&a, &nested), exhaustive(&a, &nested));
    }
}

#[test]
fn reused_clearance_envelopes_match_fresh_queries_for_different_neighbours() {
    let mut ring = job::rectangle(0.0, 0.0, 20.0, 20.0);
    ring.holes.push(job::rectangle(4.0, 4.0, 12.0, 12.0).outer);
    for units in [Units::Mm, Units::Inch, Units::Unitless] {
        let source = Footprint::from_polygons(
            &[ring.clone(), job::rectangle(30.0, 0.0, 5.0, 8.0)],
            units,
            RigidTransform::default(),
        )
        .unwrap();
        for gap in [0.0, 0.1, 1.0, 4.0] {
            let mut query = source.pair_query(gap);
            let offsets = [100.0, 20.01, 20.1, 20.000001, 19.0, 35.1, 100.0, 20.2];
            for x in offsets {
                let other = Footprint::new(
                    &job::rectangle(x, 2.0, 3.0, 3.0),
                    units,
                    RigidTransform::default(),
                )
                .unwrap();
                let fresh = source.compare(&other, gap).unwrap();
                let reused = query.compare(&other).unwrap();
                assert_eq!(
                    serde_json::to_value(fresh).unwrap(),
                    serde_json::to_value(reused).unwrap()
                );
            }
            assert_eq!(query.expanded.is_some(), gap > 0.0);
            let in_hole = Footprint::new(
                &job::rectangle(5.0, 5.0, 5.0, 5.0),
                units,
                RigidTransform::default(),
            )
            .unwrap();
            assert_eq!(
                serde_json::to_value(query.compare(&in_hole).unwrap()).unwrap(),
                serde_json::to_value(source.compare(&in_hole, gap).unwrap()).unwrap()
            );
        }
    }
}

#[test]
fn queries_keep_input_checks_after_warming_and_do_not_allocate_for_distant_pairs() {
    let make = |x, units| {
        Footprint::new(
            &job::rectangle(x, 0.0, 1.0, 1.0),
            units,
            RigidTransform::default(),
        )
        .unwrap()
    };
    let source = make(0.0, Units::Mm);
    let mut query = source.pair_query(0.1);
    assert!(
        !query
            .compare(&make(100.0, Units::Mm))
            .unwrap()
            .clearance_violation
    );
    assert!(query.expanded.is_none());
    assert!(
        query
            .compare(&make(1.05, Units::Mm))
            .unwrap()
            .clearance_violation
    );
    assert!(query.expanded.is_some());
    assert!(query.compare(&make(1.05, Units::Inch)).is_err());
    assert!(
        !query
            .compare(&make(1.2, Units::Mm))
            .unwrap()
            .clearance_violation
    );
    for invalid in [-0.1, f64::NAN, f64::INFINITY, MAX_COORDINATE + 1.0] {
        assert!(
            source
                .pair_query(invalid)
                .compare(&make(100.0, Units::Mm))
                .is_err()
        );
    }
}

/// A plate with a grid of round holes, and a small square at a place.
fn plate_and_square(holes: i32, x: f64, y: f64, half: f64) -> (Footprint, Footprint) {
    let circle = |cx: f64, cy: f64| -> Vec<[f64; 2]> {
        (0..90)
            .map(|i| {
                let (s, c) = (f64::from(i) * std::f64::consts::TAU / 90.0).sin_cos();
                [cx + 4.0 * c, cy + 4.0 * s]
            })
            .collect()
    };
    let size = 10.0 * f64::from(holes);
    let plate = Polygon {
        outer: vec![[0.0, 0.0], [size, 0.0], [size, size], [0.0, size]],
        holes: (0..holes * holes)
            .map(|i| {
                circle(
                    5.0 + 10.0 * f64::from(i % holes),
                    5.0 + 10.0 * f64::from(i / holes),
                )
            })
            .collect(),
    };
    let square = Polygon {
        outer: vec![
            [x - half, y - half],
            [x + half, y - half],
            [x + half, y + half],
            [x - half, y + half],
        ],
        holes: vec![],
    };
    let shape = |p: &Polygon| Footprint::new(p, Units::Mm, RigidTransform::default()).unwrap();
    (shape(&plate), shape(&square))
}

#[test]
fn a_lead_is_compared_with_the_rings_near_it_only() {
    let (plate, lead) = plate_and_square(10, 45.0, 45.0, 1.0);
    assert_eq!(plate.paths.len(), 101);
    assert_eq!(plate.near(&lead).len(), 2, "the outline and its own hole");
    assert!(!plate.overlaps(&lead).unwrap());
    // On the web between four holes, and off the plate.
    assert!(
        plate
            .overlaps(&plate_and_square(10, 50.0, 50.0, 1.0).1)
            .unwrap()
    );
    let (_, away) = plate_and_square(10, 120.0, 50.0, 1.0);
    assert!(plate.near(&away).is_empty() && !plate.overlaps(&away).unwrap());
}

#[test]
fn overlaps_gives_the_answer_of_compare() {
    let mut runner = TestRunner::new(Config {
        cases: 1500,
        rng_seed: RngSeed::Fixed(0x4c454144),
        ..Config::default()
    });
    let place = (-30i32..430, -30i32..430, 1i32..60);
    runner
        .run(&place, |(x, y, half)| {
            let at = |v: i32| f64::from(v) / 10.0;
            let (plate, small) = plate_and_square(4, at(x), at(y), at(half));
            let whole = plate.compare(&small, 0.0).unwrap().overlap_area > 0.0;
            prop_assert_eq!(plate.overlaps(&small).unwrap(), whole);
            Ok(())
        })
        .unwrap();
    // Any rings at all, also some that cross themselves and each other.
    let ring = proptest::collection::vec((-40i64..41, -40i64..41), 3..12);
    let rings = proptest::collection::vec((ring.clone(), -90i64..91, -90i64..91), 1..8);
    runner
        .run(&(rings, ring), |(many, one)| {
            let path = |points: &[(i64, i64)], dx: i64, dy: i64| -> Path64 {
                (points.iter())
                    .map(|(x, y)| Point64::new((x + dx) * 1_000_000, (y + dy) * 1_000_000))
                    .collect()
            };
            let many = many.iter().map(|(r, dx, dy)| path(r, *dx, *dy)).collect();
            let (Some(many), Some(one)) = (
                Footprint::from_paths(many, Units::Mm),
                Footprint::from_paths(vec![path(&one, 0, 0)], Units::Mm),
            ) else {
                return Ok(());
            };
            let whole = many.compare(&one, 0.0).unwrap().overlap_area > 0.0;
            prop_assert_eq!(many.overlaps(&one).unwrap(), whole);
            Ok(())
        })
        .unwrap();
}

#[test]
fn many_shapes_united_at_once_are_the_same_shape() {
    let (plate, _) = plate_and_square(4, 0.0, 0.0, 1.0);
    let leads: Vec<_> = (0..16)
        .map(|i| {
            plate_and_square(
                1,
                1.0 + 10.0 * f64::from(i % 4),
                5.0 + 10.0 * f64::from(i / 4),
                0.5,
            )
            .1
        })
        .collect();
    let one_by_one = (leads.iter()).fold(plate.clone(), |sum, lead| sum.union(lead).unwrap());
    let at_once = plate.union_all(&leads).unwrap();
    assert_eq!(at_once.area(), one_by_one.area());
    assert_eq!(at_once.bounds(), one_by_one.bounds());
    assert_eq!(
        at_once.subtract(&one_by_one).unwrap().map(|s| s.area()),
        None
    );
    assert_eq!(
        one_by_one.subtract(&at_once).unwrap().map(|s| s.area()),
        None
    );
    assert_eq!(plate.union_all([]).unwrap().paths, plate.paths);
}
