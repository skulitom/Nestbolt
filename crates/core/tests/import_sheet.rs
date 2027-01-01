use nestbolt_core::{
    import::Options,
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

#[test]
fn a_drawing_without_a_sheet_layer_can_be_the_sheet() {
    // An L-shaped leftover with a hole, away from the origin, and a part to cut.
    let leftover = r#"<svg width="300mm" height="200mm" viewBox="0 0 300 200"><path d="M10 10H210V60H110V160H10Z"/><circle cx="40" cy="40" r="5"/></svg>"#;
    let tag = r#"<svg width="50mm" height="50mm" viewBox="0 0 50 50"><rect width="40" height="20"/></svg>"#;
    let files = [
        ("leftover.svg".into(), leftover.into()),
        ("tag.svg".into(), tag.into()),
    ];
    let library = Library::import(&files, &Options::default()).unwrap();
    assert!(library.sheet_outlines.is_empty());
    let request = |sheet| -> Request {
        serde_json::from_value(json!({"sheets": [sheet], "edge_spacing_mm": 1})).unwrap()
    };
    let (job, _) = request(json!({"id": "scrap", "from_import": "leftover-1", "count": 1}))
        .job(&library)
        .unwrap();
    // The sheet is not cut out of itself.
    assert_eq!(job.parts.len(), 1);
    assert_eq!(job.parts[0].id, "tag-1");
    // Nor does a request that names the other part leave it out.
    let left_out = |library: &Library, sheet, part| {
        let mut naming: Request = request(sheet);
        naming.parts = serde_json::from_value(json!([{"id": part}])).unwrap();
        library.left_out(&naming)
    };
    let scrap = json!({"from_import": "leftover-1", "count": 1});
    assert!(left_out(&library, scrap, "tag-1").is_empty());
    let plain = json!({"width_mm": 300, "height_mm": 200});
    assert_eq!(left_out(&library, plain.clone(), "tag-1"), ["leftover-1"]);
    assert_eq!(left_out(&library, plain, "leftover-1"), ["tag-1"]);
    // A leftover on a SHEET layer has an id of its own as a sheet.
    let on_sheet = leftover
        .replace("<path", r#"<g id="SHEET"><path"#)
        .replace("</svg>", "</g></svg>");
    let files = [("scrap.svg".into(), on_sheet), files[1].clone()];
    let library = Library::import(&files, &Options::default()).unwrap();
    assert_eq!((library.parts.len(), library.sheet_outlines.len()), (2, 1));
    let scrap = json!({"from_import": "scrap-sheet-1", "count": 1});
    assert!(left_out(&library, scrap, "tag-1").is_empty());
    let stock = &job.stocks[0];
    assert!((stock.width - 200.0).abs() < 1e-9 && (stock.height - 150.0).abs() < 1e-9);
    assert_eq!(stock.outline[0].holes.len(), 1);
    let low = |axis: usize| (stock.outline[0].outer.iter().map(|p| p[axis])).fold(9.0, f64::min);
    assert_eq!((low(0), low(1)), (0.0, 0.0));

    // Typed corners give the size of the rectangle around them.
    let corners =
        json!([{"outer": [[0, 0], [200, 0], [200, 50], [100, 50], [100, 150], [0, 150]]}]);
    let (job, _) = request(json!({"outline_mm": corners}))
        .job(&library)
        .unwrap();
    assert_eq!((job.stocks[0].width, job.stocks[0].height), (200.0, 150.0));
}

#[test]
fn a_drawn_sheet_can_be_turned_to_line_up_its_grain() {
    let corners =
        json!([{"outer": [[0, 0], [200, 0], [200, 50], [100, 50], [100, 150], [0, 150]]}]);
    let tag = r#"<svg width="50mm" height="50mm" viewBox="0 0 50 50"><rect width="40" height="20"/></svg>"#;
    let leftover = r#"<svg width="300mm" height="200mm" viewBox="0 0 300 200"><path d="M10 160V10H110V110H210V160Z"/></svg>"#;
    let files = [
        ("leftover.svg".into(), leftover.into()),
        ("tag.svg".into(), tag.into()),
    ];
    let library = Library::import(&files, &Options::default()).unwrap();
    let stock = |sheet: serde_json::Value| {
        let request: Request = serde_json::from_value(json!({"sheets": [sheet]})).unwrap();
        request
            .job(&library)
            .map(|(mut job, _)| job.stocks.remove(0))
    };
    let mut typed = json!({"outline_mm": corners});
    let mut drawn = json!({"from_import": "leftover-1"});
    let area = |s: &nestbolt_validator::job::Stock| {
        (s.outline.iter())
            .map(nestbolt_core::curves::polygon_area)
            .sum::<f64>()
    };
    // Where the missing 100 x 100 corner is after each turn: it starts at the upper right.
    for (degrees, size, missing) in [
        (0, (200.0, 150.0), [200.0, 150.0]),
        (90, (150.0, 200.0), [0.0, 200.0]),
        (180, (200.0, 150.0), [0.0, 0.0]),
        (270, (150.0, 200.0), [150.0, 0.0]),
    ] {
        for sheet in [&mut typed, &mut drawn] {
            sheet["turn_degrees"] = json!(degrees);
            let stock = stock(sheet.clone()).unwrap();
            assert_eq!((stock.width, stock.height), size);
            assert!((area(&stock) - 20_000.0).abs() < 1e-6);
            let corners = [[0.0, 0.0], [size.0, 0.0], [size.0, size.1], [0.0, size.1]];
            for corner in corners {
                let drawn = stock.outline[0].outer.contains(&corner);
                assert_eq!(drawn, corner != missing, "{degrees}: {corner:?}");
            }
        }
    }
    // A given size is the turned sheet's.
    typed["turn_degrees"] = json!(90);
    (typed["width_mm"], typed["height_mm"]) = (json!(150), json!(200));
    assert_eq!(
        stock(typed.clone()).unwrap().outline[0].outer[0],
        [150.0, 0.0]
    );
    for (sheet, why) in [
        (
            json!({"width_mm": 100, "height_mm": 50, "turn_degrees": 90}),
            "swap width_mm",
        ),
        (
            json!({"from_import": "leftover-1", "turn_degrees": 45}),
            "0, 90, 180 or 270",
        ),
    ] {
        let error = format!("{:#}", stock(sheet).unwrap_err());
        assert!(error.contains(why), "{error}");
    }
}

/// A library says once which holes come from another layer, with the file's
/// name. In a sheet they are where no part may lie, whatever their layer.
#[test]
fn the_note_on_holes_from_another_layer_is_for_parts_and_not_for_a_sheet() {
    use nestbolt_core::{import::Options, project::Library, project::SheetImport};
    let square = |layer: &str, x: f64, side: f64| {
        let (a, b) = (x, x + side);
        format!(
            "0\nLWPOLYLINE\n8\n{layer}\n90\n4\n70\n1\n10\n{a}\n20\n{a}\n10\n{b}\n20\n{a}\n10\n{b}\n20\n{b}\n10\n{a}\n20\n{b}\n"
        )
    };
    let text = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}{}0\nENDSEC\n0\nEOF\n",
        square("1", 0.0, 100.0),
        square("2", 10.0, 20.0)
    );
    let options = Options::default();
    let library = Library::import(&[("a.dxf".into(), text.clone())], &options).unwrap();
    let note = "a.dxf: 1 closed outline on layer \"2\" is cut out of parts";
    let said = library.warnings.iter().filter(|w| w.starts_with(note));
    assert_eq!(said.count(), 1);
    let sheet = SheetImport::read("a.dxf", &text, &options).unwrap();
    assert!(!sheet.warnings.iter().any(|w| w.contains("closed outline")));
    assert!(sheet.imports[0].report.holes_from_other_layers.is_none());
    // The same for a hole in another colour, with a defect drawn inside it.
    let red = square("1", 10.0, 20.0).replacen("8\n1\n", "8\n1\n62\n1\n", 1);
    let split = text.replace(&square("2", 10.0, 20.0), &(red + &square("1", 15.0, 5.0)));
    let parts = Library::import(&[("a.dxf".into(), split.clone())], &options).unwrap();
    assert_eq!(parts.imports[0].report.splitting_colors.len(), 1);
    let sheet = SheetImport::read("a.dxf", &split, &options).unwrap();
    assert!(sheet.imports[0].report.splitting_colors.is_empty());
}
