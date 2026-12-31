//! Parts named by the drawing's own texts, damaged areas and etched text in
//! exports, and the note about sheets whose grain runs across.
#![cfg(feature = "search")]
use nestbolt_core::{import::Options, project::Library};

fn entity(kind: &str, layer: &str, pairs: &[(i32, String)]) -> String {
    let mut out = format!("0\n{kind}\n8\n{layer}\n");
    for (code, value) in pairs {
        out += &format!("{code}\n{value}\n");
    }
    out
}
fn board(x: f64, y: f64, w: f64, h: f64) -> String {
    let mut pairs = vec![(90, "4".into()), (70, "1".into())];
    for (x, y) in [(x, y), (x + w, y), (x + w, y + h), (x, y + h)] {
        pairs.extend([(10, x.to_string()), (20, y.to_string())]);
    }
    entity("LWPOLYLINE", "CUT", &pairs)
}
fn text(x: f64, y: f64, height: f64, words: &str) -> String {
    let at = [(10, x), (20, y), (40, height)].map(|(c, v)| (c, v.to_string()));
    entity("TEXT", "DIM", &[&at[..], &[(1, words.into())]].concat())
}
fn library(entities: &[String]) -> Library {
    let dxf = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n",
        entities.concat()
    );
    Library::import(&[("shop.dxf".into(), dxf)], &Options::default()).unwrap()
}
fn labels(library: &Library) -> Vec<Option<&str>> {
    library.parts.iter().map(|p| p.label.as_deref()).collect()
}

#[test]
fn a_part_takes_the_text_on_it_or_beside_it() {
    let named = library(&[
        board(0.0, 0.0, 300.0, 720.0),
        // Its size is closer than its name, but names nothing.
        text(60.0, -40.0, 20.0, "SIDE  LEFT"),
        text(130.0, -18.0, 16.0, "300 mm"),
        board(420.0, 0.0, 582.0, 291.0),
        // The largest line on a part, not the note under it.
        text(500.0, 150.0, 30.0, "Bottom"),
        text(500.0, 120.0, 12.0, "cut two, sand edges"),
        // Too far from any part.
        text(420.0, 900.0, 20.0, "KITCHEN LUND"),
        board(1120.0, 0.0, 562.0, 270.0),
    ]);
    assert_eq!(labels(&named), [Some("SIDE LEFT"), Some("Bottom"), None]);
    let right = named.parts[0].mirrored().unwrap();
    assert_eq!(right.label.as_deref(), Some("SIDE LEFT (mirrored)"));
    // A library keeps its names, and one from before has none.
    let json = serde_json::to_string(&named).unwrap();
    let read: Library = serde_json::from_str(&json).unwrap();
    assert_eq!(labels(&read), labels(&named));
    assert!(
        !serde_json::to_string(&named.parts[2])
            .unwrap()
            .contains("label")
    );

    // Midway between two parts, a text could mean either.
    let between = [
        board(0.0, 0.0, 100.0, 100.0),
        text(20.0, 105.0, 10.0, "SHELF"),
        board(0.0, 120.0, 100.0, 100.0),
    ];
    assert_eq!(labels(&library(&between)), [None, None]);
}

fn layout(
    sheets: &str,
) -> (
    Library,
    nestbolt_core::project::Request,
    nestbolt_validator::job::Layout,
) {
    let library = library(&[board(0.0, 0.0, 200.0, 50.0)]);
    let request = nestbolt_core::project::read_request(serde_json::json!({
        "parts": [{"id": "shop-1", "quantity": 2, "rotations": {"kind": "list", "degrees": [0, 180]}}],
        "sheets": serde_json::from_str::<serde_json::Value>(sheets).unwrap()
    }))
    .unwrap();
    let place = |copy: u32, sheet: &str| {
        serde_json::json!({"part_id": "shop-1", "copy_index": copy, "sheet_id": sheet,
            "transform": {"translation": [10.0, 10.0], "rotation_radians": 0.0, "mirrored": false}})
    };
    let stock = |i: usize| request.job(&library).unwrap().0.stocks[i].id.clone();
    let layout = serde_json::from_value(serde_json::json!({"version": 1, "units": "mm",
        "sheets": [{"id": "sheet-0", "stock_id": stock(0)}, {"id": "sheet-1", "stock_id": stock(1)}],
        "placements": [place(0, "sheet-0"), place(1, "sheet-1")]}))
    .unwrap();
    (library, request, layout)
}

#[test]
fn a_sheet_export_checks_the_entire_board_and_keeps_its_own_settings() {
    let (lib, mut request, mut layout) = layout(
        r#"[{"width_mm": 400, "height_mm": 300, "count": 1},
            {"width_mm": 300, "height_mm": 250, "count": 1}]"#,
    );
    // The first sheet is fine. A bad second sheet must stop even the first export.
    let mut invalid = layout.clone();
    invalid.placements[1].transform.translation[0] = 450.0;
    assert!(lib.clone().into_sheet_export(&request, invalid).is_err());

    let checked = lib
        .clone()
        .into_sheet_export(&request, layout.clone())
        .unwrap();
    let files = lib
        .export_files(&request, &layout, None, Some(false))
        .unwrap();
    assert_eq!(files.len(), 4);
    for file in &files {
        let (sheet, format) = file.name.rsplit_once('.').unwrap();
        assert_eq!(
            checked.sheet(sheet, format, Some(false)).unwrap(),
            file.text
        );
    }
    assert!(checked.sheet("absent", "dxf", None).is_err());
    assert!(checked.sheet("sheet-0", "lbrn2", None).is_err());
    assert!(
        checked
            .sheet("sheet-0", "svg", Some(true))
            .unwrap()
            .contains("id=\"SHEET\"")
    );
    request.dxf_inches = true;
    layout.placements[1].transform.translation[0] = 20.0;
    let revised = lib.into_sheet_export(&request, layout).unwrap();
    for (sheet, format, different) in [
        ("sheet-0", "svg", false),
        ("sheet-0", "dxf", true),
        ("sheet-1", "svg", true),
        ("sheet-1", "dxf", true),
    ] {
        let original = checked.sheet(sheet, format, None).unwrap();
        assert_eq!(
            original,
            files
                .iter()
                .find(|f| f.name == format!("{sheet}.{format}"))
                .unwrap()
                .text
        );
        assert_eq!(
            original != revised.sheet(sheet, format, None).unwrap(),
            different
        );
    }
}

#[test]
fn a_damaged_area_is_drawn_with_the_sheet() {
    let sheets = r#"[{"width_mm": 400, "height_mm": 300, "count": 1,
        "defects_mm": [{"outer": [[300, 0], [400, 0], [400, 100], [300, 100]]}]},
        {"width_mm": 400, "height_mm": 300, "count": 1}]"#;
    let (library, request, layout) = layout(sheets);
    let export = |sheet: &str, format: &str, marks: bool| {
        library
            .export_sheet(&request, &layout, sheet, format, Some(marks))
            .unwrap()
    };
    let dxf = export("sheet-0", "dxf", true);
    let entities = dxf.split("\nENTITIES\n").nth(1).unwrap();
    assert_eq!(entities.matches("\n8\nDEFECT\n").count(), 1);
    assert!(
        dxf.contains("\n2\nDEFECT\n") && export("sheet-0", "svg", true).contains("id=\"DEFECT\"")
    );
    // Only where there is one, and only when asked.
    for text in [
        export("sheet-1", "dxf", true),
        export("sheet-0", "dxf", false),
        export("sheet-0", "svg", false),
    ] {
        assert!(!text.contains("DEFECT"));
    }
    // Read back, the marks are neither parts nor holes.
    let back = Library::import(&[("back.dxf".into(), dxf)], &Options::default()).unwrap();
    assert_eq!(
        (
            back.parts.len(),
            back.parts[0].holes.len(),
            back.sheet_outlines.len()
        ),
        (1, 0, 1)
    );
}

#[test]
fn sheets_that_lie_and_stand_are_pointed_out_for_parts_with_a_grain() {
    let said = |sheets: &str| {
        let (library, request, layout) = layout(sheets);
        let (job, _) = request.job(&library).unwrap();
        let report = nestbolt_validator::job::validate(&job, &layout).unwrap();
        assert!(report.valid, "{:?}", report.violations);
        nestbolt_core::project::outcome(&job, &layout, &report)
    };
    let mixed = said(
        r#"[{"width_mm": 400, "height_mm": 300, "count": 1}, {"width_mm": 300, "height_mm": 400, "count": 1}]"#,
    );
    assert!(
        mixed.contains("lie flat (sheet-0) and on sheets that stand upright (sheet-1)"),
        "{mixed}"
    );
    let alike = said(
        r#"[{"width_mm": 400, "height_mm": 300, "count": 1}, {"width_mm": 500, "height_mm": 400, "count": 1}]"#,
    );
    assert!(!alike.contains("grain"), "{alike}");
}

#[test]
fn etched_text_has_no_splines_or_ellipses() {
    let ellipse = [(10, 150), (20, 25), (11, 20), (21, 0)].map(|(c, v)| (c, v.to_string()));
    let entities = [
        board(0.0, 0.0, 200.0, 50.0),
        text(10.0, 20.0, 12.0, "BRK-8069 S"),
        entity(
            "ELLIPSE",
            "DIM",
            &[&ellipse[..], &[(40, "0.5".into())]].concat(),
        ),
    ];
    let dxf = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n",
        entities.concat()
    );
    let options = Options {
        engrave_layers: Some(vec!["DIM".into()]),
        ..Default::default()
    };
    let library = Library::import(&[("shop.dxf".into(), dxf)], &options).unwrap();
    let (_, request, layout) = layout(
        r#"[{"width_mm": 400, "height_mm": 300, "count": 1}, {"width_mm": 400, "height_mm": 300, "count": 1}]"#,
    );
    let out = library
        .export_sheet(&request, &layout, "sheet-0", "dxf", None)
        .unwrap();
    let entities = out.split("\nENTITIES\n").nth(1).unwrap();
    // The drawn ellipse stays as drawn.
    assert_eq!(entities.matches("\nELLIPSE\n").count(), 1);
    assert!(!entities.contains("\nSPLINE\n"));
    assert!(entities.matches("\nLWPOLYLINE\n").count() > 6);
}

#[test]
fn a_dxf_can_have_only_lines_and_arcs() {
    // A guitar-like outline in splines, with an elliptical hole.
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100">
<path d="M10 50 C10 10 60 0 90 25 S160 10 180 50 S120 90 90 75 S10 90 10 50 Z" fill="none" stroke="#000"/>
<ellipse cx="50" cy="48" rx="20" ry="9" fill="none" stroke="#000"/></svg>"##;
    let library = Library::import(&[("shop.svg".into(), svg.into())], &Options::default()).unwrap();
    let mut request = nestbolt_core::project::read_request(serde_json::json!({
        "parts": [{"id": "shop-1", "quantity": 1, "rotations": {"kind": "list", "degrees": [30]}}],
        "sheets": [{"width_mm": 600, "height_mm": 600}]
    }))
    .unwrap();
    assert!(library.has_free_curves(&request));
    let stock = request.job(&library).unwrap().0.stocks[0].id.clone();
    let layout = serde_json::from_value(serde_json::json!({"version": 1, "units": "mm",
        "sheets": [{"id": "sheet-0", "stock_id": stock}],
        "placements": [{"part_id": "shop-1", "copy_index": 0, "sheet_id": "sheet-0",
            "transform": {"translation": [200.0, 200.0], "rotation_radians": 30f64.to_radians(), "mirrored": false}}]}))
    .unwrap();
    let export = |request: &_, format| {
        library
            .export_sheet(request, &layout, "sheet-0", format, None)
            .unwrap()
    };
    let (drawn, svg) = (export(&request, "dxf"), export(&request, "svg"));
    request.dxf_arcs = true;
    let plain = export(&request, "dxf");
    assert_eq!(export(&request, "svg"), svg);
    for kind in ["\nSPLINE\n", "\nELLIPSE\n"] {
        assert!(drawn.split("\nENTITIES\n").nth(1).unwrap().contains(kind));
        assert!(!plain.split("\nENTITIES\n").nth(1).unwrap().contains(kind));
    }
    // One closed polyline for the outline and one for the hole.
    assert_eq!(plain.matches("\nLWPOLYLINE\n").count(), 2);
    let area = |dxf: String| {
        let options = Options {
            tolerance: 0.001,
            ..Default::default()
        };
        let back = Library::import(&[("back.dxf".into(), dxf)], &options).unwrap();
        assert_eq!((back.parts.len(), back.parts[0].holes.len()), (1, 1));
        assert!(back.warnings.is_empty(), "{:?}", back.warnings);
        back.parts[0].area_mm2
    };
    let (a, b) = (area(drawn), area(plain));
    assert!((a - b).abs() < 2.0, "{a} {b}");

    // In inches a file has other numbers and says so: read back, it is the same drawing.
    assert!(!export(&request, "dxf").contains("$INSUNITS\n 70\n1\n"));
    request.dxf_inches = true;
    for (arcs, mm) in [(true, b), (false, a)] {
        request.dxf_arcs = arcs;
        let inches = export(&request, "dxf");
        assert!(inches.contains("$INSUNITS\n 70\n1\n"));
        let read = area(inches);
        assert!((read - mm).abs() < 1e-3, "{read} {mm}");
    }
    assert_eq!(export(&request, "svg"), svg);
}

/// A source is `<file>#<layer>:<entity>`, and a file or a layer can have a `#` in its own name.
#[test]
fn a_hash_in_the_name_of_a_drawing_or_a_layer_changes_nothing() {
    let drawing = |header: &str, entities: &str| {
        format!("{header}0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n")
    };
    let mm = "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n";
    let import = |files: &[(&str, &str)], options: &Options| {
        let files = files.iter().map(|&(n, t)| (n.to_owned(), t.to_owned()));
        Library::import(&files.collect::<Vec<_>>(), options).unwrap()
    };
    let request = |part: &str| -> nestbolt_core::project::Request {
        serde_json::from_value(serde_json::json!({"parts": [{"id": part}], "sheets": [{"width_mm": 600, "height_mm": 400}]}))
            .unwrap()
    };

    // A drawing without units, small enough to be in inches: its size is a guess.
    for layer in ["PL10", "PL#10"] {
        for name in ["plate 2", "plate #2", "a#b#c"] {
            let file = format!("{name}.dxf");
            let small = drawing(
                "",
                &board(0.0, 0.0, 8.0, 6.0).replace("\nCUT\n", &format!("\n{layer}\n")),
            );
            let library = import(&[(&file, &small)], &Options::default());
            let id = format!("{name}-1");
            assert_eq!(
                library.guessed_sizes(&request(&id)),
                [file.as_str()],
                "{layer}"
            );
            let named = library.left_out_note(std::slice::from_ref(&id));
            assert!(
                named.contains(&format!("{id} ({file}).")),
                "{layer}: {named}"
            );
            let unknown = request("x").job(&library).unwrap_err().to_string();
            assert!(
                unknown.contains(&format!("{id} ({layer}:LWPOLYLINE)")),
                "{unknown}"
            );
        }
    }

    // The sheet of one drawing says nothing about a part of its size in another one.
    let sheet = board(0.0, 0.0, 300.0, 200.0).replace("\nCUT\n", "\nSHEET\n");
    let one = drawing(mm, &(sheet + &board(20.0, 20.0, 50.0, 40.0)));
    let two = drawing(mm, &board(0.0, 0.0, 300.0, 200.0));
    for names in [
        ["plate 1.dxf", "plate 2.dxf"],
        ["plate #1.dxf", "plate #2.dxf"],
    ] {
        let library = import(&[(names[0], &one), (names[1], &two)], &Options::default());
        let large = library
            .parts
            .iter()
            .find(|p| p.source.starts_with(names[1]));
        let large = large.unwrap();
        assert!(library.same_as_sheet(large).is_none(), "{names:?}");
        let small = names[0].replace(".dxf", "-1");
        let left_out = library.left_out(&request(&small));
        assert!(left_out.contains(&large.id), "{names:?}: {left_out:?}");
    }

    // Two engraving layers of one colour get a colour each, in a DXF of any name.
    let line = |layer: &str, y: f64| {
        entity(
            "LINE",
            layer,
            &[
                (10, "5".into()),
                (20, y.to_string()),
                (11, "40".into()),
                (21, y.to_string()),
            ],
        )
    };
    let marked = drawing(
        mm,
        &(board(0.0, 0.0, 50.0, 40.0) + &line("DEEP", 10.0) + &line("FINE", 20.0)),
    );
    let options = Options {
        engrave_layers: Some(vec!["DEEP".into(), "FINE".into()]),
        ..Default::default()
    };
    let marks = |file: &str| {
        let library = import(&[(file, &marked)], &options);
        let artwork = library.parts[0].artwork.clone().unwrap();
        artwork
            .elements
            .into_iter()
            .map(|e| e.svg)
            .collect::<Vec<_>>()
    };
    assert_eq!(marks("plate #2.dxf"), marks("plate 2.dxf"));
}

fn svg(body: &str) -> Library {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="600mm" height="300mm" viewBox="0 0 600 300"><g id="layer1" inkscape:groupmode="layer" inkscape:label="Layer 1" fill="none" stroke="#f00">{body}</g></svg>"##
    );
    Library::import(&[("lamp.svg".into(), svg)], &Options::default()).unwrap()
}

#[test]
fn an_svg_part_takes_the_label_of_its_outline_or_the_name_of_its_own_group() {
    // A group with a hole, one inside a group that a program named, and labels.
    let lamp = svg(
        r##"<g id="side"><path d="M10 10H110V210H10Z"/><circle cx="60" cy="80" r="25"/></g>
        <g id="base  plate"><g id="g12"><rect x="130" y="10" width="120" height="120"/></g></g>
        <path id="path103" inkscape:label="ring" d="M280 10H400V130H280Z"/>
        <path id="pocket-large" inkscape:label="pocket large" d="M420 10H480V60H420Z"/>
        <rect id="foot" x="500" y="10" width="40" height="40"/>"##,
    );
    let expected = [
        Some("side"),
        Some("base plate"),
        Some("ring"),
        Some("pocket large"),
        None,
    ];
    assert_eq!(labels(&lamp), expected);
    // The outline's own id stays in the source.
    assert!(
        lamp.parts[4].source.ends_with("#foot"),
        "{}",
        lamp.parts[4].source
    );
}

#[test]
fn a_group_names_no_part_when_it_holds_several_or_a_program_named_it() {
    let plate = |x: u32| format!(r#"<rect x="{x}" y="10" width="40" height="30"/>"#);
    let several = svg(&format!(r#"<g id="frames">{}{}</g>"#, plate(10), plate(60)));
    assert_eq!(labels(&several), [None, None]);
    // Names that a program gave, a layer's purpose, and a size.
    for id in [
        "g1234",
        "Ebene_2",
        "Layer 3",
        "path-7",
        "Layer_x0020_1",
        "XMLID_5_",
        "text846",
        "svgGroup",
        "Frame 1",
        "Combined-Shape",
        "Rectangle-Copy-2",
        "Layer 1 copy",
        "_x3C_Compound_Path_x3E_",
        "Zeichenfläche 1",
        "グループ 1",
        "CUT 3 mm",
        "LASER_CUT",
        "Outer cut",
        "Engrave",
        "SVGID_1_",
        "SvgjsG1001",
        "Group-Path_4",
        "CUT",
        "outline 2",
        "Holes",
        "12 mm",
    ] {
        let one = svg(&format!(r#"<g id="{id}">{}</g>"#, plate(10)));
        assert_eq!(labels(&one), [None], "{id}");
    }
    for (id, name) in [
        ("cutting board", "cutting board"),
        ("side_x0020_left", "side left"),
        ("side_x5F_left", "side_left"),
        ("R_xFC_ckwand", "Rückwand"),
        ("T_xFC_r", "Tür"),
        ("plate_x10_left", "plate_x10_left"),
        ("plate_x41_b", "plate_x41_b"),
        ("plate_xyz_b", "plate_xyz_b"),
        ("frame", "frame"),
        ("shelf_2", "shelf_2"),
    ] {
        let one = svg(&format!(r#"<g id="{id}">{}</g>"#, plate(10)));
        assert_eq!(labels(&one), [Some(name)], "{id}");
        // Whatever a person called the outline itself is its name.
        for label in ["A", "body", name] {
            let own = plate(10).replace("<rect", &format!(r#"<rect inkscape:label="{label}""#));
            assert_eq!(labels(&svg(&own)), [Some(label)]);
        }
    }
    // A hole of another group is no part of that group's: the frame keeps its name, and the window names nothing.
    let window = svg(&format!(
        r#"<g id="frame">{}</g><g id="window"><rect x="15" y="15" width="10" height="10"/></g>"#,
        plate(10)
    ));
    assert_eq!(labels(&window), [Some("frame")]);
}

#[test]
fn an_element_drawn_again_with_use_names_neither_copy() {
    let twice = svg(
        r##"<g id="left"><rect id="plate" x="10" y="10" width="40" height="30"/></g><use id="right" xlink:href="#plate" x="100"/>"##,
    );
    assert_eq!(labels(&twice), [None, None]);
    // Nor another part beside a copy, whose group then holds two.
    let beside = svg(
        r##"<g id="left"><rect id="plate" x="10" y="10" width="40" height="30"/></g>
        <g id="right"><use xlink:href="#plate" x="100"/><path d="M200 10H260V50H200Z"/></g>"##,
    );
    assert_eq!(labels(&beside), [None, None, None]);
}
