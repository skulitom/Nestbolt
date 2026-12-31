use std::collections::HashMap;

use clipper2_rust::{ClipperOffset, EndType, JoinType, Path64, Point64};
use nestbolt_core::{
    common_line::{self, Options},
    curves::{Contour, Segment},
    export::{self, Outline, ReviewPaths},
};
use nestbolt_validator::{
    Polygon, RigidTransform, Units,
    job::{Job, Layout, Margins, Mode, Part, Placement, Rotations, Sheet, Stock, rectangle},
};
use proptest::prelude::*;

fn fixture(
    width: f64,
    height: f64,
    kerf: f64,
    angle: f64,
    mirror: bool,
    y_offset: f64,
) -> (Job, Layout) {
    let job = Job {
        version: 1,
        name: "compensated pair".into(),
        units: Units::Mm,
        parts: vec![Part {
            id: "panel".into(),
            quantity: 2,
            geometry: vec![rectangle(0.0, 0.0, width, height)],
            rotations: Rotations::Free,
            allow_mirror: true,
            priority: 1.0,
        }],
        stocks: vec![Stock {
            id: "stock".into(),
            width: 500.0,
            height: 500.0,
            count: None,
            margins: Margins::default(),
            outline: vec![],
            defects: vec![],
        }],
        clearance: kerf,
        edge_clearance: 0.0,
        mode: Mode::All,
    };
    let r = angle.to_radians();
    let (s, c) = r.sin_cos();
    let dx = (width + kerf) * if mirror { -1.0 } else { 1.0 };
    let layout = Layout {
        version: 1,
        units: Units::Mm,
        sheets: vec![Sheet {
            id: "sheet".into(),
            stock_id: "stock".into(),
        }],
        placements: vec![
            Placement {
                part_id: "panel".into(),
                copy_index: 0,
                sheet_id: "sheet".into(),
                transform: RigidTransform {
                    translation: [200.0, 200.0],
                    rotation_radians: r,
                    mirrored: mirror,
                },
            },
            Placement {
                part_id: "panel".into(),
                copy_index: 1,
                sheet_id: "sheet".into(),
                transform: RigidTransform {
                    translation: [200.0 + c * dx - s * y_offset, 200.0 + s * dx + c * y_offset],
                    rotation_radians: r,
                    mirrored: mirror,
                },
            },
        ],
    };
    (job, layout)
}

fn report(job: &Job, layout: &Layout, kerf: f64) -> common_line::Report {
    common_line::analyze(
        job,
        layout,
        &HashMap::new(),
        Options {
            kerf_mm: kerf,
            search_bonus: false,
            allow_part_in_hole: false,
            tool_paths: false,
        },
    )
    .unwrap()
    .remove(0)
}

fn tool_path_report(job: &Job, layout: &Layout) -> common_line::Report {
    common_line::analyze(
        job,
        layout,
        &HashMap::new(),
        Options {
            kerf_mm: 0.0,
            search_bonus: false,
            allow_part_in_hole: false,
            tool_paths: true,
        },
    )
    .unwrap()
    .remove(0)
}

/// Independent offset oracle: direct Clipper2 integer miter offset of the
/// original polygon, transformed here without the product's export helpers.
fn offset_boundary(
    polygon: &Polygon,
    transform: &RigidTransform,
    delta: f64,
) -> Vec<Vec<[f64; 2]>> {
    let (s, c) = transform.rotation_radians.sin_cos();
    let mut points: Vec<_> = polygon
        .outer
        .iter()
        .map(|&[x, y]| {
            let x = if transform.mirrored { -x } else { x };
            [
                c * x - s * y + transform.translation[0],
                s * x + c * y + transform.translation[1],
            ]
        })
        .collect();
    let area: f64 = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .take(points.len())
        .map(|(a, b)| a[0] * b[1] - a[1] * b[0])
        .sum();
    if area < 0.0 {
        points.reverse();
    }
    let path: Path64 = points
        .iter()
        .map(|p| Point64::new((p[0] * 1e6).round() as i64, (p[1] * 1e6).round() as i64))
        .collect();
    let mut engine = ClipperOffset::new(2.0, 0.0, false, false);
    engine.add_path(&path, JoinType::Miter, EndType::Polygon);
    let mut result = vec![];
    engine.execute(delta * 1e6, &mut result);
    result
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|p| [p.x as f64 / 1e6, p.y as f64 / 1e6])
                .collect()
        })
        .collect()
}

fn point_distance(p: [f64; 2], rings: &[Vec<[f64; 2]>]) -> f64 {
    rings
        .iter()
        .flat_map(|ring| {
            ring.iter()
                .zip(ring.iter().cycle().skip(1))
                .take(ring.len())
        })
        .map(|(a, b)| {
            let d = [b[0] - a[0], b[1] - a[1]];
            let len = d[0] * d[0] + d[1] * d[1];
            let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len).clamp(0.0, 1.0);
            (p[0] - a[0] - t * d[0]).hypot(p[1] - a[1] - t * d[1])
        })
        .fold(f64::INFINITY, f64::min)
}

fn check_offset(job: &Job, layout: &Layout, report: &common_line::Report) {
    let boundaries: Vec<_> = layout
        .placements
        .iter()
        .map(|p| {
            offset_boundary(
                &job.parts[0].geometry[0],
                &p.transform,
                report.kerf_mm / 2.0,
            )
        })
        .collect();
    assert_eq!(report.paths.len(), 1);
    let mut from = report.paths[0].start;
    for segment in &report.paths[0].segments {
        let to = segment.end();
        for i in 0..=32 {
            let t = i as f64 / 32.0;
            let p = [
                from[0] + t * (to[0] - from[0]),
                from[1] + t * (to[1] - from[1]),
            ];
            for boundary in &boundaries {
                assert!(point_distance(p, boundary) < 0.000003, "point {p:?}");
            }
        }
        from = to;
    }
}

#[test]
fn compensated_pair_preserves_cut_size_and_exports_one_shared_path() {
    for kerf in [0.2, 1.5] {
        let (job, layout) = fixture(40.0, 30.0, kerf, 0.0, false, 0.0);
        let r = report(&job, &layout, kerf);
        assert_eq!(r.shared_edges.len(), 1);
        assert!((r.shared_length_mm - 30.0).abs() < 1e-8);
        assert!((r.cut_length_without_common_mm - 280.0).abs() < 1e-8);
        assert!((r.cut_length_with_common_mm - 250.0).abs() < 1e-8);
        assert_eq!((r.contours_without_common, r.paths_with_common), (2, 3));
        check_offset(&job, &layout, &r);
        let review = ReviewPaths {
            common: r.paths.clone(),
            ..Default::default()
        };
        let options = export::Options {
            sheet_outline: true,
            ..Default::default()
        };
        let svg = export::svg_with_review_paths(
            &job,
            &layout,
            "sheet",
            &HashMap::new(),
            options,
            &review,
        )
        .unwrap();
        assert!(svg.contains("id=\"COMMON\""));
        assert!(svg.contains("stroke=\"#0000ff\""));
        let source =
            nestbolt_core::import::import_svg(&svg, &nestbolt_core::import::Options::default())
                .unwrap();
        assert_eq!(source.parts.len(), 2);
        for p in source.parts {
            assert!((p.bounds[2] - p.bounds[0] - 40.0).abs() < 1e-6);
            assert!((p.bounds[3] - p.bounds[1] - 30.0).abs() < 1e-6);
        }
        let dxf = export::dxf_with_review_paths(
            &job,
            &layout,
            "sheet",
            &HashMap::new(),
            options,
            &review,
        )
        .unwrap();
        let source = nestbolt_core::import::import_dxf(&dxf, &Default::default()).unwrap();
        assert_eq!(source.parts.len(), 2);
        assert!(
            source
                .report
                .layers
                .iter()
                .any(|l| l.name == "COMMON" && l.geometry_entities == 1)
        );
    }
}

#[test]
fn partial_matches_subdivisions_and_layout_order_preserve_shared_length() {
    let (mut job, mut layout) = fixture(40.0, 30.0, 0.2, 0.0, false, 10.0);
    let p = &mut job.parts[0].geometry[0].outer;
    *p = vec![
        [0.0, 5.0],
        [0.0, 0.0],
        [40.0, 0.0],
        [40.0, 5.0],
        [40.0, 10.0],
        [40.0, 15.0],
        [40.0, 20.0],
        [40.0, 25.0],
        [40.0, 30.0],
        [0.0, 30.0],
        [0.0, 25.0],
        [0.0, 20.0],
        [0.0, 15.0],
        [0.0, 10.0],
    ];
    let r = report(&job, &layout, 0.2);
    assert!((r.shared_length_mm - 20.0).abs() < 1e-8);
    assert_eq!(r.paths_with_common, 3);
    layout.placements.reverse();
    let replay = report(&job, &layout, 0.2);
    assert_eq!(r.paths, replay.paths);
}

#[test]
fn minimum_length_spacing_and_physical_units_are_enforced() {
    let (job, layout) = fixture(40.0, 9.9, 0.2, 0.0, false, 0.0);
    assert!(report(&job, &layout, 0.2).paths.is_empty());
    // The tool-path slack for placement noise does not apply with a kerf.
    let (job, layout) = fixture(40.0, 9.995, 0.2, 0.0, false, 0.0);
    assert!(report(&job, &layout, 0.2).paths.is_empty());
    let (mut job, layout) = fixture(40.0, 10.0, 0.2, 0.0, false, 0.0);
    assert!((report(&job, &layout, 0.2).shared_length_mm - 10.0).abs() < 1e-8);
    for kerf in [0.0, 0.049, f64::INFINITY, f64::NAN] {
        assert!(
            Options {
                kerf_mm: kerf,
                search_bonus: false,
                allow_part_in_hole: false,
                tool_paths: false,
            }
            .validate()
            .is_err()
        );
    }
    job.clearance = 0.1;
    assert!(
        common_line::analyze(
            &job,
            &layout,
            &HashMap::new(),
            Options {
                kerf_mm: 0.2,
                search_bonus: false,
                allow_part_in_hole: false,
                tool_paths: false,
            }
        )
        .unwrap_err()
        .to_string()
        .contains("spacing = kerf")
    );
    job.clearance = 0.2;
    job.units = Units::Unitless;
    assert!(
        common_line::analyze(
            &job,
            &layout,
            &HashMap::new(),
            Options {
                kerf_mm: 0.2,
                search_bonus: false,
                allow_part_in_hole: false,
                tool_paths: false,
            }
        )
        .is_err()
    );
}

#[test]
fn holes_sheet_edges_and_other_sheets_are_not_shared() {
    let (mut job, mut layout) = fixture(40.0, 30.0, 0.2, 0.0, false, 0.0);
    job.parts[0].geometry[0]
        .holes
        .push(rectangle(10.0, 10.0, 10.0, 10.0).outer);
    let r = report(&job, &layout, 0.2);
    assert!((r.shared_length_mm - 30.0).abs() < 1e-8);
    assert_eq!(r.contours_without_common, 4);
    layout.sheets.push(Sheet {
        id: "other".into(),
        stock_id: "stock".into(),
    });
    layout.placements[1].sheet_id = "other".into();
    let r = common_line::analyze(
        &job,
        &layout,
        &HashMap::new(),
        Options {
            kerf_mm: 0.2,
            search_bonus: false,
            allow_part_in_hole: false,
            tool_paths: false,
        },
    )
    .unwrap();
    assert!(r.iter().all(|r| r.paths.is_empty()));
    // A valid part inside a host hole is rejected for common-line mode.
    job.parts[0].quantity = 1;
    job.parts.push(Part {
        id: "small".into(),
        quantity: 1,
        geometry: vec![rectangle(0.0, 0.0, 5.0, 5.0)],
        rotations: Rotations::Free,
        allow_mirror: false,
        priority: 1.0,
    });
    layout.sheets.pop();
    layout.placements[1] = Placement {
        part_id: "small".into(),
        copy_index: 0,
        sheet_id: "sheet".into(),
        transform: RigidTransform {
            translation: [211.0, 211.0],
            ..Default::default()
        },
    };
    assert!(
        common_line::analyze(
            &job,
            &layout,
            &HashMap::new(),
            Options {
                kerf_mm: 0.2,
                search_bonus: false,
                allow_part_in_hole: false,
                tool_paths: false,
            }
        )
        .unwrap_err()
        .to_string()
        .contains("part-in-hole disabled")
    );
}

#[test]
fn opted_in_inserts_share_only_their_outer_edges_and_keep_wall_clearance() {
    for kerf in [0.2, 1.5] {
        let (mut job, mut layout) = fixture(90.0, 55.0, kerf, 0.0, false, 0.0);
        job.parts[0].quantity = 1;
        job.parts[0].geometry[0]
            .holes
            .push(rectangle(8.0, 8.0, 64.0, 35.0).outer);
        let mut insert = job.parts[0].clone();
        insert.id = "insert".into();
        insert.quantity = 2;
        insert.geometry = vec![rectangle(0.0, 0.0, 18.0, 18.0)];
        job.parts.push(insert);
        layout.placements.truncate(1);
        for copy in 0..2 {
            let mut placed = layout.placements[0].clone();
            placed.part_id = "insert".into();
            placed.copy_index = copy;
            placed.transform.translation =
                [208.0 + kerf + f64::from(copy) * (18.0 + kerf), 208.0 + kerf];
            layout.placements.push(placed);
        }
        let options = Options {
            kerf_mm: kerf,
            search_bonus: false,
            allow_part_in_hole: true,
            tool_paths: false,
        };
        let r = common_line::analyze(&job, &layout, &HashMap::new(), options)
            .unwrap()
            .remove(0);
        assert_eq!(
            (
                r.contours_without_common,
                r.shared_edges.len(),
                r.paths.len()
            ),
            (4, 1, 1)
        );
        assert!((r.cut_length_without_common_mm - 632.0).abs() < 1e-8);
        assert!((r.saved_length_mm - 18.0).abs() < 1e-8);
        let edge = &r.shared_edges[0];
        for owner in &edge.owners {
            assert!(owner.part_copy.starts_with("insert#"));
        }
        for insert in &layout.placements[1..] {
            let boundary =
                offset_boundary(&job.parts[1].geometry[0], &insert.transform, kerf / 2.0);
            for endpoint in [edge.from_mm, edge.to_mm] {
                assert!(point_distance(endpoint, &boundary) < 0.000003);
            }
        }
        layout.placements[1].transform.translation[0] -= kerf / 2.0;
        let error = common_line::analyze(&job, &layout, &HashMap::new(), options).unwrap_err();
        assert!(error.to_string().contains("independently valid layout"));
    }
}

#[test]
fn curved_portions_are_counted_but_never_polygonized_into_common_lines() {
    let (job, layout) = fixture(40.0, 30.0, 0.2, 0.0, false, 0.0);
    // Round the top inward; the common vertical edge still ends at y=30.
    let contour = Contour {
        start: [0.0, 0.0],
        segments: vec![
            Segment::Line { to: [40.0, 0.0] },
            Segment::Line { to: [40.0, 30.0] },
            Segment::Cubic {
                controls: [[30.0, 20.0], [10.0, 20.0]],
                to: [0.0, 30.0],
            },
            Segment::Line { to: [0.0, 0.0] },
        ],
    };
    let curves = HashMap::from([(
        "panel".into(),
        Outline {
            outer: contour,
            holes: vec![],
            artwork: None,
        },
    )]);
    let r = common_line::analyze(
        &job,
        &layout,
        &curves,
        Options {
            kerf_mm: 0.2,
            search_bonus: false,
            allow_part_in_hole: false,
            tool_paths: false,
        },
    )
    .unwrap()
    .remove(0);
    assert!((r.shared_length_mm - 30.0).abs() < 1e-8);
    assert!(r.cut_length_without_common_mm > 280.0);
    assert!((r.saved_length_mm - 30.0).abs() < 1e-8);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn analytic_common_offsets_match_independent_clipper(
        w in 12.0..80.0_f64,h in 12.0..80.0_f64,kerf in 0.05..2.0_f64,
        angle in 0.0..360.0_f64,mirror in any::<bool>(),
    ) {
        let (job,layout)=fixture(w,h,kerf,angle,mirror,0.0);
        let r=report(&job,&layout,kerf);
        prop_assert!((r.shared_length_mm-h).abs()<1e-7);
        check_offset(&job,&layout,&r);
    }
}

#[test]
fn tool_paths_cut_a_shared_edge_once_on_the_drawn_line() {
    // A vertical offset leaves part of each shared edge unshared, so the rest
    // of both outlines runs through their starts.
    for y_offset in [0.0, -5.0] {
        let (job, layout) = fixture(40.0, 30.0, 0.0, 0.0, false, y_offset);
        let r = tool_path_report(&job, &layout);
        let shared = 30.0 + y_offset;
        assert_eq!(r.shared_edges.len(), 1);
        assert!((r.shared_length_mm - shared).abs() < 1e-8);
        assert!((r.saved_length_mm - shared).abs() < 1e-8);
        assert_eq!(r.paths.len(), 1);
        let line = [r.paths[0].start, r.paths[0].end()];
        // The first copy's right edge, as drawn: no kerf offset.
        for p in line {
            assert!((p[0] - 240.0).abs() < 1e-8);
        }
        let cuts = r.cuts.as_ref().unwrap();
        assert_eq!(cuts.len(), 2);
        for paths in cuts.values() {
            assert_eq!(paths.len(), 1);
            let piece = &paths[0];
            assert!(!piece.closed);
            assert!((piece.curve.length() - (140.0 - shared)).abs() < 1e-8);
            for end in [piece.curve.start, piece.curve.end()] {
                assert!(
                    line.iter()
                        .any(|p| (p[0] - end[0]).hypot(p[1] - end[1]) < 1e-8)
                );
            }
        }
        let review = ReviewPaths {
            common: r.paths.clone(),
            original_cuts: cuts.clone(),
            outlines_on_cut: true,
            ..Default::default()
        };
        let options = export::Options {
            sheet_outline: false,
            ..Default::default()
        };
        let svg = export::svg_with_review_paths(
            &job,
            &layout,
            "sheet",
            &HashMap::new(),
            options,
            &review,
        )
        .unwrap();
        let cut = svg.split(r#"<g id="CUT""#).nth(1).unwrap();
        let cut = cut.split("</g>").next().unwrap();
        assert_eq!(cut.matches("<path").count(), 2);
        assert!(!cut.contains('Z'));
        assert!(svg.contains(r#"<g id="COMMON""#));
        let dxf = export::dxf_with_review_paths(
            &job,
            &layout,
            "sheet",
            &HashMap::new(),
            options,
            &review,
        )
        .unwrap();
        assert!(dxf.contains("COMMON"));
        let cut_mm = dxf_line_length(&dxf, "CUT");
        let expected_mm = r.cut_length_with_common_mm - r.shared_length_mm;
        assert!(
            (cut_mm - expected_mm).abs() < 1e-6,
            "{cut_mm} vs {expected_mm}"
        );
    }
}

/// Total length of the lines on `layer` of a DXF, alone or in open polylines.
fn dxf_line_length(dxf: &str, layer: &str) -> f64 {
    let lines: Vec<&str> = dxf.lines().collect();
    let pairs: Vec<(&str, &str)> = lines.chunks(2).map(|p| (p[0].trim(), p[1])).collect();
    pairs
        .split(|&(code, _)| code == "0")
        .filter(|entity| {
            entity
                .iter()
                .any(|&(code, value)| code == "8" && value == layer)
        })
        .filter(|entity| {
            entity
                .iter()
                .any(|&(code, value)| code == "100" && matches!(value, "AcDbLine" | "AcDbPolyline"))
        })
        .map(|entity| {
            let all = |x: &str, line_end: &str| -> Vec<f64> {
                let coordinates = entity.iter().filter(|(c, _)| *c == x || *c == line_end);
                coordinates
                    .map(|(_, value)| value.parse().unwrap())
                    .collect()
            };
            assert!(!entity.contains(&("70", "1")), "a closed cut: {entity:?}");
            let points: Vec<_> = std::iter::zip(all("10", "11"), all("20", "21")).collect();
            let steps = points.windows(2);
            steps
                .map(|p| (p[1].0 - p[0].0).hypot(p[1].1 - p[0].1))
                .sum::<f64>()
        })
        .sum()
}

#[test]
fn tool_paths_take_no_kerf() {
    let parse = |value| serde_json::from_value::<Options>(value).unwrap();
    assert!(
        parse(serde_json::json!({"tool_paths": true}))
            .validate()
            .is_ok()
    );
    assert!(
        parse(serde_json::json!({"tool_paths": true, "kerf_mm": 0.2}))
            .validate()
            .is_err()
    );
    assert!(parse(serde_json::json!({})).validate().is_err());
}

#[test]
fn tool_paths_leave_no_slivers_where_shared_edges_meet() {
    // A 2 x 2 grid of touching squares, the top row 0.000002 mm to the right:
    // each square's two shared sides meet at a corner without a gap to cut.
    let job = Job {
        version: 1,
        name: "tool-path grid".into(),
        units: Units::Mm,
        parts: vec![Part {
            id: "square".into(),
            quantity: 4,
            geometry: vec![rectangle(0.0, 0.0, 30.0, 30.0)],
            rotations: Rotations::Free,
            allow_mirror: false,
            priority: 1.0,
        }],
        stocks: vec![Stock {
            id: "stock".into(),
            width: 200.0,
            height: 200.0,
            count: None,
            margins: Margins::default(),
            outline: vec![],
            defects: vec![],
        }],
        clearance: 0.0,
        edge_clearance: 0.0,
        mode: Mode::All,
    };
    let corners = [
        [50.0, 50.0],
        [80.0, 50.0],
        [50.000002, 80.0],
        [80.000002, 80.0],
    ];
    let layout = Layout {
        version: 1,
        units: Units::Mm,
        sheets: vec![Sheet {
            id: "sheet".into(),
            stock_id: "stock".into(),
        }],
        placements: (0..)
            .zip(corners)
            .map(|(i, translation)| Placement {
                part_id: "square".into(),
                copy_index: i,
                sheet_id: "sheet".into(),
                transform: RigidTransform {
                    translation,
                    rotation_radians: 0.0,
                    mirrored: false,
                },
            })
            .collect(),
    };
    let r = tool_path_report(&job, &layout);
    let cuts = r.cuts.as_ref().unwrap();
    assert_eq!(cuts.len(), 4);
    for paths in cuts.values() {
        // Only the two outer sides are left, as one open path.
        assert_eq!(paths.len(), 1);
        assert!(!paths[0].closed);
        assert!((paths[0].curve.length() - 60.0).abs() < 0.001);
    }
    assert_eq!(r.paths_with_common, 4 + r.paths.len());
}

#[test]
fn tool_paths_share_an_edge_that_ends_at_a_contour_start_at_any_angle() {
    // The narrow part's whole bottom edge, which starts at its contour start,
    // lies on the wide part. The wide part's ID sorts first, so the narrow
    // part's stretch is projected onto it, and rounding puts its ends a few
    // ulps either side of that start.
    let part = |id: &str, width: f64| Part {
        id: id.into(),
        quantity: 1,
        geometry: vec![rectangle(0.0, 0.0, width, 20.0)],
        rotations: Rotations::Free,
        allow_mirror: false,
        priority: 1.0,
    };
    let job = Job {
        version: 1,
        name: "edge at a start".into(),
        units: Units::Mm,
        parts: vec![part("a-wide", 60.0), part("b-narrow", 30.0)],
        stocks: vec![Stock {
            id: "stock".into(),
            width: 1000.0,
            height: 1000.0,
            count: None,
            margins: Margins::default(),
            outline: vec![],
            defects: vec![],
        }],
        clearance: 0.0,
        edge_clearance: 0.0,
        mode: Mode::All,
    };
    for degrees in 0..360 {
        let angle = (degrees as f64 + 0.3).to_radians();
        let (s, c) = angle.sin_cos();
        let at = |x: f64, y: f64| [500.0 + c * x - s * y, 500.0 + s * x + c * y];
        let placement = |id: &str, translation| Placement {
            part_id: id.into(),
            copy_index: 0,
            sheet_id: "sheet".into(),
            transform: RigidTransform {
                translation,
                rotation_radians: angle,
                mirrored: false,
            },
        };
        let layout = Layout {
            version: 1,
            units: Units::Mm,
            sheets: vec![Sheet {
                id: "sheet".into(),
                stock_id: "stock".into(),
            }],
            placements: vec![
                placement("a-wide", at(0.0, 0.0)),
                placement("b-narrow", at(13.7, 20.0)),
            ],
        };
        let r = tool_path_report(&job, &layout);
        assert_eq!(r.shared_edges.len(), 1, "{degrees} degrees");
        let cuts = r.cuts.as_ref().unwrap();
        for (id, rest) in [("a-wide#0", 130.0), ("b-narrow#0", 70.0)] {
            assert_eq!(cuts[id].len(), 1, "{id} at {degrees} degrees");
            assert!((cuts[id][0].curve.length() - rest).abs() < 1e-6);
        }
    }
}

#[test]
fn tool_paths_share_a_ten_millimetre_contact_despite_placement_noise() {
    let (job, layout) = fixture(40.0, 10.0, 0.0, 0.0, false, 0.00002);
    let r = tool_path_report(&job, &layout);
    assert_eq!(r.shared_edges.len(), 1);
    assert!((r.shared_length_mm - 9.99998).abs() < 1e-8);
}

#[test]
fn an_insert_touching_its_hole_wall_is_still_inside_the_hole() {
    // Turned half a turn, the insert's contour starts on the hole's top right
    // corner, which an even-odd test of that point puts outside the hole.
    let frame = Polygon {
        outer: rectangle(0.0, 0.0, 100.0, 100.0).outer,
        holes: vec![rectangle(20.0, 20.0, 60.0, 60.0).outer],
    };
    let part = |id: &str, geometry| Part {
        id: id.into(),
        quantity: 1,
        geometry: vec![geometry],
        rotations: Rotations::Free,
        allow_mirror: false,
        priority: 1.0,
    };
    let job = Job {
        version: 1,
        name: "insert on a hole wall".into(),
        units: Units::Mm,
        parts: vec![
            part("frame", frame),
            part("insert", rectangle(0.0, 0.0, 30.0, 60.0)),
        ],
        stocks: vec![Stock {
            id: "stock".into(),
            width: 300.0,
            height: 300.0,
            count: None,
            margins: Margins::default(),
            outline: vec![],
            defects: vec![],
        }],
        clearance: 0.0,
        edge_clearance: 0.0,
        mode: Mode::All,
    };
    let placement = |id: &str, translation, rotation_radians| Placement {
        part_id: id.into(),
        copy_index: 0,
        sheet_id: "sheet".into(),
        transform: RigidTransform {
            translation,
            rotation_radians,
            mirrored: false,
        },
    };
    // Placement noise may push the insert slightly into the hole's wall.
    let layout = |noise_mm: f64| Layout {
        version: 1,
        units: Units::Mm,
        sheets: vec![Sheet {
            id: "sheet".into(),
            stock_id: "stock".into(),
        }],
        placements: vec![
            placement("frame", [100.0, 100.0], 0.0),
            placement("insert", [180.0 + noise_mm, 180.0], std::f64::consts::PI),
        ],
    };
    let analyze = |noise_mm, allow_part_in_hole| {
        common_line::analyze(
            &job,
            &layout(noise_mm),
            &HashMap::new(),
            Options {
                kerf_mm: 0.0,
                search_bonus: false,
                allow_part_in_hole,
                tool_paths: true,
            },
        )
    };
    for noise_mm in [0.0, 0.00003] {
        let refused = analyze(noise_mm, false).unwrap_err().to_string();
        assert!(refused.contains("inside holes"), "{noise_mm}: {refused}");
        assert!(analyze(noise_mm, true).is_ok());
    }
}
