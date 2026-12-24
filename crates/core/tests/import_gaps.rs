use nestbolt_core::import::{Options, import_svg};

fn drawing(gap: f64) -> String {
    format!(
        r#"<svg width="100mm" height="100mm" viewBox="0 0 100 100">
        <path id="broken" d="M0 0 H20 V20 H0 V{gap}"/>
        <rect id="complete" x="40" width="10" height="10"/>
    </svg>"#
    )
}

#[test]
fn curve_precision_does_not_enable_gap_healing() {
    for tolerance in [0.0005, 0.005, 0.1] {
        let result = import_svg(
            &drawing(0.05),
            &Options {
                tolerance,
                ..Options::default()
            },
        )
        .unwrap();
        assert_eq!(result.parts.len(), 1);
        assert_eq!(result.report.silent_join_mm, 0.005);
        assert!(result.report.closed_gaps.is_empty());
        let open = &result.report.open_contours[0];
        assert_eq!(open.source, "broken");
        assert!((open.end_gap_mm - 0.05).abs() < 1e-10);
        assert_eq!(open.suggested_close_gaps_mm, Some(0.05));
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.contains("Close gaps up to 0.050000 mm"))
        );
    }
}

#[test]
fn explicit_gap_repair_keeps_original_curve_endpoints() {
    let result = import_svg(
        &drawing(0.05),
        &Options {
            close_gaps_mm: Some(0.05),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(result.parts.len(), 2);
    assert!(result.report.open_contours.is_empty());
    assert_eq!(result.report.closed_gaps.len(), 1);
    let gap = &result.report.closed_gaps[0];
    assert_eq!(gap.from_mm, [0.0, -0.05]);
    assert_eq!(gap.to_mm, [0.0, 0.0]);
    let part = result.parts.iter().find(|p| p.source == "broken").unwrap();
    assert_eq!(part.outer.segments.len(), 5);
    assert!((part.area - 400.0).abs() < 1e-8);
}

#[test]
fn repair_limit_is_one_mm_and_default_join_is_silent() {
    for limit in [-0.1, 1.0001, f64::NAN, f64::INFINITY] {
        let err = import_svg(
            &drawing(0.01),
            &Options {
                close_gaps_mm: Some(limit),
                ..Options::default()
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("between 0 and 1 mm"));
    }
    let silent = import_svg(
        &drawing(0.004),
        &Options {
            tolerance: 0.0001,
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(silent.parts.len(), 2);
    assert!(silent.report.closed_gaps.is_empty());
    let large = import_svg(
        &drawing(1.1),
        &Options {
            close_gaps_mm: Some(1.0),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(large.parts.len(), 1);
    assert_eq!(large.report.open_contours[0].suggested_close_gaps_mm, None);
}

#[test]
fn empty_import_error_names_the_location_and_fix() {
    let svg = r#"<svg width="30mm" viewBox="0 0 30 30"><path id="outline" d="M0 0 H20 V20 H0 V0.2"/></svg>"#;
    let err = import_svg(svg, &Options::default())
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("outline: open path from (0.000000, 0.000000)"),
        "{err}"
    );
    assert!(err.contains("Close gaps up to 0.200000 mm"), "{err}");
}

#[cfg(feature = "search")]
#[test]
fn library_rejects_partial_geometry_until_repaired_or_excluded() {
    use nestbolt_core::project::Library;
    let files = vec![("gap.svg".into(), drawing(0.05))];
    let err = Library::import(&files, &Options::default())
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("gap.svg: 1 selected contour(s) remain open"),
        "{err}"
    );
    assert!(err.contains("no partial library was created"), "{err}");
    assert!(err.contains("Close gaps up to 0.050000 mm"), "{err}");
    let repaired = Library::import(
        &files,
        &Options {
            close_gaps_mm: Some(0.05),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(repaired.parts.len(), 2);
    let layered = vec![("layers.svg".into(), r#"<svg width="100mm" viewBox="0 0 100 100"><g id="CUT"><rect width="20" height="20"/></g><g id="SCORE"><path d="M40 0 H60"/></g></svg>"#.into())];
    assert_eq!(
        Library::import(&layered, &Options::default())
            .unwrap()
            .parts
            .len(),
        1
    );
    assert!(
        Library::import(
            &layered,
            &Options {
                layers: Some(vec!["CUT".into(), "SCORE".into()]),
                ..Options::default()
            }
        )
        .unwrap_err()
        .to_string()
        .contains("exclude their layer/colour")
    );
}

/// An outline in several strokes, each `(from, to)` along a 60 x 40 mm rectangle,
/// measured round it from its corner.
fn strokes(runs: &[(f64, f64)]) -> String {
    let at = |s: f64| match s {
        s if s < 60.0 => (s, 0.0),
        s if s < 100.0 => (60.0, s - 60.0),
        s if s < 160.0 => (160.0 - s, 40.0),
        s => (0.0, 200.0 - s),
    };
    let path = |&(from, to): &(f64, f64)| {
        let corners = [60.0, 100.0, 160.0]
            .into_iter()
            .filter(|c| from < *c && *c < to);
        let points = [from].into_iter().chain(corners).chain([to]).map(at);
        let points: Vec<_> = points.map(|(x, y)| format!("{x} {y}")).collect();
        format!(r#"<path d="M{}"/>"#, points.join("L"))
    };
    format!(
        r#"<svg width="100mm" height="100mm" viewBox="0 0 100 100" fill="none" stroke="black">{}</svg>"#,
        runs.iter().map(path).collect::<String>()
    )
}

fn close(svg: &str, gaps: f64) -> nestbolt_core::import::Import {
    let options = Options {
        close_gaps_mm: Some(gaps),
        ..Options::default()
    };
    import_svg(svg, &options).unwrap()
}

/// The two halves of a letter: their own ends are 50 mm apart, those of the other
/// half less than half a millimetre.
#[test]
fn an_outline_in_two_halves_says_what_closes_it() {
    let svg = strokes(&[(0.35, 90.0), (90.4, 200.0)]);
    let error = import_svg(&svg, &Options::default())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains(
            "the next lines begin up to 0.400000 mm away; enable Close gaps up to 0.400000 mm"
        ),
        "{error}"
    );
    assert!(!error.contains("limited to 1 mm"), "{error}");
    let import = close(&svg, 0.4);
    assert_eq!(import.parts.len(), 1);
    assert_eq!(import.report.closed_gaps.len(), 2);
}

#[test]
fn a_single_line_has_a_gap_between_its_own_ends() {
    // 10.4 - 10 is a little more than 0.4 in floating point.
    let svg = r#"<svg width="90mm" viewBox="0 0 90 90"><path id="outline" d="M80 10.4V60H0V0H80V10"/></svg>"#;
    let error = import_svg(svg, &Options::default()).unwrap_err();
    let error = error.to_string();
    assert!(
        error.contains("end gap 0.400000 mm; enable Close gaps up to 0.400000 mm"),
        "{error}"
    );
}

#[test]
fn a_gap_is_too_wide_only_if_it_is() {
    // One gap of 0.4 mm and one of 1.5 mm in the same outline.
    let svg = strokes(&[(0.4, 90.0), (91.5, 200.0)]);
    let error = import_svg(&svg, &Options::default())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("automatic repair is limited to 1 mm"),
        "{error}"
    );
    assert!(!error.contains("enable Close gaps"), "{error}");
}

/// Whatever is suggested closes the outline, and nothing much smaller does.
#[test]
fn the_suggested_gap_is_the_one_that_closes_the_outline() {
    let mut seed = 7_u64;
    let mut random = |from: f64, to: f64| {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        from + (to - from) * ((seed >> 40) as f64 / (1_u64 << 24) as f64)
    };
    for _ in 0..200 {
        let count = 1 + random(0.0, 6.0) as usize;
        let each = 200.0 / count as f64;
        let mut runs = vec![];
        let mut widest = 0.0_f64;
        for n in 0..count {
            // Clear of the corners, where a gap would be shorter than along the edge.
            let gap = random(0.02, 0.98);
            let start = 7.0 + each * n as f64;
            let end = start + each - gap;
            widest = widest.max(gap);
            runs.push((start, end));
        }
        if runs.iter().any(|(a, b)| {
            [60.0, 100.0, 160.0, 200.0]
                .iter()
                .any(|c| (a - c).abs() < 2.0 || (b - c).abs() < 2.0)
        }) {
            continue;
        }
        // Beyond the first corner it goes on from the start.
        let runs: Vec<_> = runs
            .into_iter()
            .flat_map(|(a, b)| {
                if b > 200.0 {
                    vec![(a, 200.0), (0.0, b - 200.0)]
                } else {
                    vec![(a, b)]
                }
            })
            .collect();
        let svg = strokes(&runs);
        let error = import_svg(&svg, &Options::default())
            .unwrap_err()
            .to_string();
        let suggested: f64 = error
            .split("enable Close gaps up to ")
            .nth(1)
            .and_then(|rest| rest.split(' ').next()?.parse().ok())
            .unwrap_or_else(|| panic!("{runs:?}: {error}"));
        assert!(
            (suggested - widest).abs() < 2e-6,
            "{runs:?}: {suggested} for {widest}"
        );
        assert_eq!(close(&svg, suggested).parts.len(), 1, "{runs:?}");
    }
}

#[cfg(feature = "search")]
#[test]
fn many_open_lines_give_one_limit_and_the_layers_that_are_left() {
    use nestbolt_core::project::Library;
    let import = |lines: &str| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100" fill="none" stroke="black"><g id="0"><rect width="50" height="40"/></g><g id="Dimensions">{lines}</g></svg>"#
        );
        // Both are taken when neither is named like a cut.
        let options = Options {
            layers: Some(vec!["0".into(), "Dimensions".into()]),
            ..Options::default()
        };
        Library::import(&[("plate.svg".into(), svg)], &options)
            .unwrap_err()
            .to_string()
    };
    let shapes = |gap: f64| -> String {
        (0..6)
            .map(|n| {
                let x = 60.0 + 20.0 * f64::from(n);
                format!(
                    r#"<path d="M{x} 0h10v10h-10v-{}"/>"#,
                    10.0 - gap * f64::from(n + 1)
                )
            })
            .collect()
    };
    let error = import(&shapes(0.1));
    assert!(
        error.contains("6 selected contour(s) remain open"),
        "{error}"
    );
    assert!(
        error.contains("; and 2 more: enable Close gaps up to 0.600000 mm"),
        "{error}"
    );
    assert!(
        error.contains(
            r#"They are on "Dimensions": if that is not cut, choose the layers to cut: "0""#
        ),
        "{error}"
    );
    let error = import(&shapes(0.3));
    assert!(
        error.contains("; and 2 more, not all of which can be closed"),
        "{error}"
    );
}
