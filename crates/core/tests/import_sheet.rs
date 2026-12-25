use nestbolt_core::{
    import::{ImportEntry, Options},
    project::{Library, Request, SheetImport},
};
use serde_json::json;

const SOURCE: &str = include_str!("fixtures/prearranged-sheet.svg");

#[test]
fn stock_cannot_gain_material_from_the_part_proxy_self_touch_repair() {
    let source = include_str!("fixtures/closed-retrace.svg")
        .replace("<path", "<g id=\"SHEET\"><path")
        .replace("</svg>", "</g></svg>");
    let error = SheetImport::read("retraced.svg", &source, &Options::default()).unwrap_err();
    assert!(format!("{error:#}").contains("stock boundaries cannot be expanded"));
}

#[test]
fn stock_selection_is_separate_and_normalizes_the_whole_sheet_with_holes() {
    let library =
        Library::import(&[("nest.svg".into(), SOURCE.into())], &Options::default()).unwrap();
    assert_eq!(library.parts.len(), 2);
    assert!(library.parts.iter().all(|p| p.holes.is_empty()));
    let [sheet] = library.sheet_outlines.as_slice() else {
        panic!("one sheet");
    };
    assert_eq!((sheet.width_mm, sheet.height_mm), (200.0, 100.0));
    assert_eq!(sheet.origin_mm, [20.0, -130.0]);
    assert_eq!(sheet.outline_mm[0].holes.len(), 1);
    assert_eq!(sheet.tolerance_mm, 0.0);
    assert!(
        library
            .warnings
            .iter()
            .any(|w| w.contains("sheet_outline_available"))
    );
    let request: Request =
        serde_json::from_value(json!({"sheets":[{"from_import":"nest-sheet-1","count":1}]}))
            .unwrap();
    let (job, _) = request.job(&library).unwrap();
    assert_eq!((job.stocks[0].width, job.stocks[0].height), (200.0, 100.0));
    let footprint = nestbolt_validator::Footprint::from_polygons(
        &job.stocks[0].outline,
        nestbolt_validator::Units::Mm,
        Default::default(),
    )
    .unwrap();
    assert_eq!(footprint.area(), 14975.0);
    assert_eq!(footprint.bounds(), [0.0, 0.0, 200.0, 100.0]);
    assert_eq!(job.parts.len(), 2);
    assert_eq!(
        job.edge_clearance,
        request.edge_spacing_mm + library.tolerance
    );
    let direct = SheetImport::read("nest.svg", SOURCE, &Options::default()).unwrap();
    assert_eq!(direct.outlines.len(), 1);
    assert_eq!(direct.outlines[0].width_mm, 200.0);
}

#[test]
fn custom_stock_layers_and_disabled_discovery_do_not_change_cut_parts() {
    let source = SOURCE.replace("id=\"SHEET\"", "id=\"MATERIAL\"");
    let options = Options {
        sheet_layers: Some(vec!["material".into()]),
        ..Default::default()
    };
    let library = Library::import(&[("nest.svg".into(), source)], &options).unwrap();
    assert_eq!(library.parts.len(), 2);
    assert_eq!(library.sheet_outlines.len(), 1);
    let disabled = Library::import(
        &[("nest.svg".into(), SOURCE.into())],
        &Options {
            sheet_layers: Some(vec![]),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(disabled.sheet_outlines.is_empty());
    assert_eq!(disabled.parts.len(), 2);
}

/// Automatic SHEET discovery lists the SHEET layer it finds, so a DXF SHEET
/// layer is offered as stock even when it is off or frozen, whichever
/// entities draw it. The cut selection still skips the hidden layer, and the
/// cut part is unchanged.
#[test]
fn off_or_frozen_dxf_sheet_layer_is_offered_as_stock() {
    let polyline = "0\nPOLYLINE\n8\nSHEET\n66\n1\n70\n1\n\
        0\nVERTEX\n8\nSHEET\n10\n0\n20\n0\n0\nVERTEX\n8\nSHEET\n10\n200\n20\n0\n\
        0\nVERTEX\n8\nSHEET\n10\n200\n20\n100\n0\nVERTEX\n8\nSHEET\n10\n0\n20\n100\n\
        0\nSEQEND\n8\nSHEET\n";
    let lwpolyline = "0\nLWPOLYLINE\n8\nSHEET\n90\n4\n70\n1\n\
        10\n0\n20\n0\n10\n200\n20\n0\n10\n200\n20\n100\n10\n0\n20\n100\n";
    let lines: String = [
        [0, 0, 200, 0],
        [200, 0, 200, 100],
        [200, 100, 0, 100],
        [0, 100, 0, 0],
    ]
    .iter()
    .map(|[x0, y0, x1, y1]| format!("0\nLINE\n8\nSHEET\n10\n{x0}\n20\n{y0}\n11\n{x1}\n21\n{y1}\n"))
    .collect();
    for (kind, count, sheet) in [
        ("POLYLINE", 1, polyline),
        ("LWPOLYLINE", 1, lwpolyline),
        ("LINE", 4, lines.as_str()),
    ] {
        // The SHEET layer is off (a negative colour) or frozen (flag 1).
        for (color, flags) in [(-7, 0), (7, 1)] {
            let case = format!("{kind} {color} {flags}");
            let source = format!(
                "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
                0\nSECTION\n2\nTABLES\n0\nLAYER\n2\nCUT\n70\n0\n62\n7\n\
                0\nLAYER\n2\nSHEET\n70\n{flags}\n62\n{color}\n0\nENDSEC\n\
                0\nSECTION\n2\nENTITIES\n\
                0\nLWPOLYLINE\n8\nCUT\n90\n4\n70\n1\n\
                10\n20\n20\n20\n10\n70\n20\n20\n10\n70\n20\n45\n10\n20\n20\n45\n\
                {sheet}0\nENDSEC\n0\nEOF\n"
            );
            let library =
                Library::import(&[("nest.dxf".into(), source)], &Options::default()).unwrap();
            assert_eq!(library.parts.len(), 1, "{case}: {:?}", library.warnings);
            assert_eq!(library.parts[0].bounds_mm, [20.0, 20.0, 70.0, 45.0]);
            let [sheet] = library.sheet_outlines.as_slice() else {
                panic!("{case}: {:?}", library.warnings)
            };
            assert_eq!((sheet.width_mm, sheet.height_mm), (200.0, 100.0));
            let hidden = format!(
                "nest.dxf: ignored {count} {kind} on layer \"SHEET\": hidden DXF entity or layer"
            );
            for expected in [hidden.as_str(), "sheet_outline_available"] {
                assert!(
                    library.warnings.iter().any(|w| w.contains(expected)),
                    "{case}: {expected:?} in {:?}",
                    library.warnings
                );
            }
            assert!(
                !library
                    .warnings
                    .iter()
                    .any(|w| w.contains("could not be used as stock")),
                "{case}: {:?}",
                library.warnings
            );
        }
    }
}

#[test]
fn references_do_not_silently_resize_stock_or_accept_conflicting_geometry() {
    let library =
        Library::import(&[("nest.svg".into(), SOURCE.into())], &Options::default()).unwrap();
    for (stock, message) in [
        (json!({"from_import":"missing"}), "unknown sheet outline"),
        (
            json!({"from_import":"nest-sheet-1","width_mm":42}),
            "not rescaled",
        ),
        (
            json!({"from_import":"nest-sheet-1","outline_tolerance_mm":0.1}),
            "not both",
        ),
    ] {
        let request: Request = serde_json::from_value(json!({"sheets":[stock]})).unwrap();
        assert!(
            request
                .job(&library)
                .unwrap_err()
                .to_string()
                .contains(message)
        );
    }
}

#[test]
fn curved_stock_error_is_reserved_at_edges_and_explicit_gap_repair_is_required() {
    let source = r#"<svg width="200mm" viewBox="0 0 200 200"><g id="SHEET"><circle cx="100" cy="100" r="70"/><circle cx="100" cy="100" r="10"/></g><g id="CUT"><rect x="40" y="40" width="5" height="5"/></g></svg>"#;
    let library =
        Library::import(&[("ring.svg".into(), source.into())], &Options::default()).unwrap();
    let request: Request = serde_json::from_value(
        json!({"sheets":[{"from_import":"ring-sheet-1"}],"edge_spacing_mm":0.0}),
    )
    .unwrap();
    assert_eq!(request.job(&library).unwrap().0.edge_clearance, 0.01);
    let broken = r#"<svg width="100mm" viewBox="0 0 100 100"><g id="SHEET"><path d="M0 0 H100 V100 H0 V0.2"/></g><g id="CUT"><rect x="20" y="20" width="10" height="10"/></g></svg>"#;
    assert!(
        format!(
            "{:#}",
            SheetImport::read("gap.svg", broken, &Options::default()).unwrap_err()
        )
        .contains("Close gaps")
    );
    let default_parts =
        Library::import(&[("gap.svg".into(), broken.into())], &Options::default()).unwrap();
    assert_eq!(default_parts.parts.len(), 1);
    assert!(default_parts.sheet_outlines.is_empty());
    assert!(
        default_parts
            .warnings
            .iter()
            .any(|w| w.contains("SHEET outline could not"))
    );
    let repaired = SheetImport::read(
        "gap.svg",
        broken,
        &Options {
            close_gaps_mm: Some(0.2),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(repaired.outlines.len(), 1);
    assert_eq!(repaired.imports[0].report.closed_gaps.len(), 1);
}

/// A hide of 300 x 200 mm with two bad spots, by the names of its layers.
fn hide(layers: [&str; 2], spots: &str) -> String {
    let group = |name: &str, shapes: &str| {
        format!(
            r#"<g inkscape:groupmode="layer" inkscape:label="{name}" fill="none" stroke="black">{shapes}</g>"#
        )
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="320mm" height="220mm" viewBox="0 0 320 220">{}{}</svg>"#,
        group(
            layers[0],
            r#"<path id="hide" d="M10 10L310 15L300 205L160 210L15 200Z"/>"#
        ),
        group(layers[1], spots)
    )
}

const SPOTS: &str =
    r#"<circle id="scar" cx="80" cy="60" r="12"/><path id="brand" d="M200 120h30v25h-30z"/>"#;

fn read_sheet(text: &str) -> SheetImport {
    SheetImport::read("hide.svg", text, &Options::default()).unwrap()
}

#[test]
fn bad_spots_on_another_layer_are_holes_in_the_sheet_whatever_the_layers_are_called() {
    for layers in [
        ["Hide outline", "Bad spots"],
        ["Outline", "Defects"],
        ["Outline", "Layer 2"],
        ["SHEET", "Scars"],
        ["Skin", "Marks"],
        ["Cut", "Engrave"],
    ] {
        let sheet = read_sheet(&hide(layers, SPOTS));
        let [outline] = &sheet.outlines[..] else {
            panic!("{layers:?}: {:?}", sheet.warnings);
        };
        assert_eq!(outline.outline_mm[0].holes.len(), 2, "{layers:?}");
        assert_eq!(sheet.warnings, [""; 0], "{layers:?}");
    }
    // One layer whose shapes alone have names.
    let text = hide(["Layer 1", "Layer 1"], SPOTS).replace(r#"id="hide""#, r#"id="hide outline""#);
    assert_eq!(read_sheet(&text).outlines[0].outline_mm[0].holes.len(), 2);
}

#[test]
fn a_dxf_hide_keeps_its_bad_spots() {
    let circle =
        |layer: &str, x: f64, r: f64| format!("0\nCIRCLE\n8\n{layer}\n10\n{x}\n20\n0\n40\n{r}\n");
    let text = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}{}{}0\nENDSEC\n0\nEOF\n",
        circle("Outline", 0.0, 100.0),
        circle("Flaws", 30.0, 10.0),
        circle("Flaws", -30.0, 10.0),
    );
    let sheet = SheetImport::read("hide.dxf", &text, &Options::default()).unwrap();
    assert_eq!(sheet.outlines[0].outline_mm[0].holes.len(), 2);
}

#[test]
fn a_line_round_a_bad_spot_that_does_not_close_stops_the_import_of_its_sheet() {
    let open = r#"<path id="scar" d="M80 60h20v20h-20v-14"/>"#;
    let text = hide(["Hide outline", "Defects"], open);
    let error = SheetImport::read("hide.svg", &text, &Options::default()).unwrap_err();
    let error = format!("{error:#}");
    assert!(error.contains("scar") && error.contains("open"), "{error}");
}

#[test]
fn a_choice_of_layers_for_a_sheet_says_which_closed_lines_it_leaves_out() {
    let text = hide(["Hide", "Holes"], SPOTS);
    let chosen = |layers: &[&str]| {
        let options = Options {
            layers: Some(layers.iter().map(|l| l.to_string()).collect()),
            ..Default::default()
        };
        SheetImport::read("hide.svg", &text, &options).unwrap()
    };
    let sheet = chosen(&["Hide"]);
    assert_eq!(sheet.outlines[0].outline_mm[0].holes.len(), 0);
    let left_out = sheet.imports[0]
        .report
        .entries
        .iter()
        .find_map(|e| match e {
            ImportEntry::LeftOutOfSheet { layers, lines } => Some((layers.clone(), *lines)),
            _ => None,
        });
    assert_eq!(
        left_out,
        Some((vec!["Holes".into()], 2)),
        "{:?}",
        sheet.warnings
    );
    assert!(sheet.warnings.iter().any(|w| w.contains(r#""Holes""#)));
    let sheet = chosen(&["Hide", "Holes"]);
    assert_eq!(sheet.outlines[0].outline_mm[0].holes.len(), 2);
    assert_eq!(sheet.warnings, [""; 0]);
}

/// Beside parts, the layers SHEET and Defects make the sheet.
#[test]
fn a_sheet_among_parts_keeps_its_bad_spots() {
    let with = |spots: &str| {
        hide(["SHEET", spots], SPOTS).replace(
            "</svg>",
            r#"<g id="CUT" fill="none" stroke="red"><rect x="100" y="90" width="40" height="30"/></g></svg>"#,
        )
    };
    let import = |text: &str| {
        Library::import(&[("hide.svg".into(), text.into())], &Options::default()).unwrap()
    };
    let library = import(&with("Defects"));
    assert_eq!(library.parts.len(), 1, "{:?}", library.warnings);
    let holes = library.sheet_outlines[0].outline_mm[0].holes.len();
    assert_eq!(holes, 2, "{:?}", library.warnings);
    // Nothing says what the lines on this layer are, so they are parts, and said to be.
    let library = import(&with("Layer 7"));
    assert_eq!(library.parts.len(), 3, "{:?}", library.warnings);
    assert_eq!(library.sheet_outlines[0].outline_mm[0].holes.len(), 0);
    let taken = r#"2 closed outlines on "Layer 7" lie outside those parts"#;
    assert!(
        library.warnings.iter().any(|w| w.contains(taken)),
        "{:?}",
        library.warnings
    );
}

#[test]
fn an_outline_drawn_twice_makes_no_ring_of_a_sheet() {
    let twice = r#"<path d="M10.5 10.5L309.5 15.5L299.5 204.5L160 209.5L15.5 199.5Z"/>"#;
    let sheet = read_sheet(&hide(["Hide outline", "Hide outline"], twice));
    let [outline] = &sheet.outlines[..] else {
        panic!("{:?}", sheet.warnings);
    };
    assert!(outline.outline_mm[0].holes.is_empty());
    assert!(
        sheet.warnings[0].contains("the outline of the sheet is drawn twice"),
        "{:?}",
        sheet.warnings
    );
}

#[test]
fn a_scale_reaches_the_outline_of_a_sheet() {
    let options = Options {
        scale: Some(10.0),
        ..Default::default()
    };
    let text = hide(["Outline", "Defects"], SPOTS);
    let sheet = SheetImport::read("hide.svg", &text, &options).unwrap();
    assert!((sheet.outlines[0].width_mm - 3000.0).abs() < 1e-6);
    assert_eq!(sheet.imports[0].report.scale, Some(10.0));
}

/// A tear in a hide is drawn from outside to where it ends.
#[test]
fn a_bad_spot_that_runs_over_the_edge_is_cut_off_the_sheet() {
    // Drawn from the end of the tear, from outside, and mostly outside.
    let (from_its_end, from_outside, far) = (
        "M280 90L340 80V120L280 110Z",
        "M310 80V120L280 110V90Z",
        "M400 0L280 90V110L400 200Z",
    );
    for (layers, tear) in [
        (["Layer 1", "Layer 1"], from_its_end),
        (["Layer 1", "Layer 1"], from_outside),
        (["Layer 1", "Layer 1"], far),
        (["SHEET", "Defects"], from_its_end),
        (["SHEET", "Defects"], from_outside),
    ] {
        let tear = format!(r#"{SPOTS}<path id="tear" d="{tear}"/>"#);
        let sheet = read_sheet(&hide(layers, &tear));
        let [outline] = &sheet.outlines[..] else {
            panic!("{layers:?}: {:?}", sheet.warnings);
        };
        let [left] = &outline.outline_mm[..] else {
            panic!("{layers:?}: {} pieces", outline.outline_mm.len());
        };
        assert_eq!(left.holes.len(), 2, "{layers:?}");
        // The tear ends 280 mm from the drawing's left, and the hide begins at 10.
        assert!(
            (left.outer.iter()).any(|[x, _]| (x - 270.0).abs() < 1e-3),
            "{layers:?}: {:?}",
            left.outer
        );
        assert_eq!(
            sheet.warnings,
            [
                "hide.svg: a bad spot runs over the edge of the sheet outline, and what it covers is not used"
            ],
            "{layers:?}"
        );
    }
}

#[test]
fn a_line_inside_a_bad_spot_belongs_to_it() {
    let ring = r#"<circle cx="80" cy="60" r="12"/><circle cx="80" cy="60" r="9"/>"#;
    let sheet = read_sheet(&hide(["Outline", "Outline"], ring));
    let [outline] = &sheet.outlines[..] else {
        panic!("{:?}", sheet.warnings);
    };
    assert_eq!(outline.outline_mm[0].holes.len(), 1);
}

#[test]
fn two_sheets_stay_two_even_when_one_was_drawn_a_little_into_the_other() {
    for (x, height) in [(112.0, 60), (109.5, 60), (70.0, 200)] {
        let two = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="320mm" height="220mm" viewBox="0 0 320 220"><path d="M10 10h100v200h-100z"/><path d="M{x} 14h100v{height}h-100z"/></svg>"#
        );
        let sheet = read_sheet(&two);
        assert_eq!(sheet.outlines.len(), 2, "{x}: {:?}", sheet.warnings);
    }
}
