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

/// The original check of a ring against itself, segment by segment.
fn exhaustively_touches_itself(path: &Path64) -> bool {
    let segments: Vec<_> = edges(path).collect();
    segments.iter().enumerate().any(|(i, &(a, b))| {
        segments.iter().enumerate().skip(i + 1).any(|(j, &(c, d))| {
            let neighbours = j == i + 1 || (i == 0 && j == path.len() - 1);
            !neighbours && segments_touch(a, b, c, d)
        })
    })
}

#[test]
fn a_ring_touches_itself_exactly_where_two_of_its_segments_do() {
    let mut runner = TestRunner::new(Config {
        cases: 3000,
        rng_seed: RngSeed::Fixed(0x52494e4753),
        ..Config::default()
    });
    // A many-sided star, a few of whose points are moved: some rings stay simple.
    let found = std::cell::RefCell::new([0; 2]);
    let moved = proptest::collection::vec((0..90usize, -900i64..900, -900i64..900), 0..3);
    runner
        .run(&(3..90usize, moved), |(count, moved)| {
            let mut ring: Path64 = (0..count)
                .map(|i| {
                    let radius = if i % 2 == 0 { 1000.0 } else { 800.0 };
                    let (s, c) = (i as f64 * std::f64::consts::TAU / count as f64).sin_cos();
                    Point64::new((radius * c).round() as i64, (radius * s).round() as i64)
                })
                .collect();
            for (index, x, y) in moved {
                ring[index % count] = Point64::new(x, y);
            }
            let expected = exhaustively_touches_itself(&ring);
            prop_assert_eq!(touches_itself(&ring), expected);
            found.borrow_mut()[usize::from(expected)] += 1;
            Ok(())
        })
        .unwrap();
    assert!(found.borrow().iter().all(|n| *n > 500), "{found:?}");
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
                for limit in [f64::INFINITY, 5.0, 1e-5, GRID] {
                    for (a, b) in [(&a, &b), (&b, &a)] {
                        let expected = exhaustive(a, b).min(limit);
                        prop_assert_eq!(boundary_distance(a, b, limit), expected);
                    }
                }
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
            for limit in [f64::INFINITY, 2.5 * GRID, GRID] {
                let expected = exhaustive(&a, &b).min(limit);
                assert_eq!(boundary_distance(&a, &b, limit), expected);
            }
        }
        let nested = vec![circle(100_000.0, origin, origin)];
        let distance = exhaustive(&a, &nested);
        assert_eq!(boundary_distance(&a, &nested, f64::INFINITY), distance);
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
