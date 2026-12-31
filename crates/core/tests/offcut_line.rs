//! The cut that separates a sheet's leftover, from the request to the files.
use nestbolt_core::{
    import::Options,
    offcut,
    offcut_line::{NoLine, Shape},
    project::{Library, Request, SheetImport},
    quote::Pricing,
};
use nestbolt_validator::{
    RigidTransform, Units,
    job::{Layout, Placement, Sheet},
};
use serde_json::{Value, json};

/// Two plates, 100 x 80 mm with a hole and 60 x 30 mm, drawn from the origin.
fn plates() -> Library {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100">
<path id="big" d="M0 0H100V80H0Z M40 30V50H60V30Z"/><path id="small" d="M120 0H180V30H120Z"/></svg>"#;
    Library::import(&[("plates.svg".into(), svg.into())], &Options::default()).unwrap()
}

fn request(extra: Value) -> Request {
    let mut whole = json!({"sheets": [{"width_mm": 300, "height_mm": 400}], "spacing_mm": 2, "edge_spacing_mm": 1});
    whole
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    serde_json::from_value(whole).unwrap()
}

/// The big plate in the lower left corner and the small one beside it, 5 mm from the edges.
fn layout(library: &Library) -> Layout {
    let at = |index: usize, x: f64| {
        let part = &library.parts[index];
        let [x0, y0] = [0, 1].map(|i| {
            let low = part.polygon.outer.iter().map(|p| p[i]);
            low.fold(f64::INFINITY, f64::min)
        });
        Placement {
            part_id: part.id.clone(),
            copy_index: 0,
            sheet_id: "sheet-0".into(),
            transform: RigidTransform {
                translation: [x - x0, 5.0 - y0],
                ..Default::default()
            },
        }
    };
    let big = usize::from(library.parts[0].area_mm2 < library.parts[1].area_mm2);
    Layout {
        version: 1,
        units: Units::Mm,
        sheets: vec![Sheet {
            id: "sheet-0".into(),
            stock_id: "sheet-type-1".into(),
        }],
        placements: vec![at(big, 5.0), at(1 - big, 110.0)],
    }
}

fn file(library: &Library, request: &Request, layout: &Layout, format: &str) -> String {
    library
        .export_sheet(request, layout, "sheet-0", format, None)
        .unwrap()
}

/// The points of the LINE entities on a layer.
fn lines_on(dxf: &str, layer: &str) -> Vec<[f64; 4]> {
    let pairs: Vec<_> = dxf.lines().map(str::trim).collect();
    let pairs: Vec<_> = pairs.chunks(2).map(|c| (c[0], c[1])).collect();
    let entities = pairs.split(|p| p.0 == "0");
    (entities.zip(pairs.iter().filter(|p| p.0 == "0")))
        .skip(1)
        .filter_map(|(body, _)| {
            let get = |code: &str| body.iter().find(|p| p.0 == code).map(|p| p.1);
            (get("8") == Some(layer) && get("11").is_some())
                .then(|| ["10", "20", "11", "21"].map(|c| get(c).unwrap().parse().unwrap()))
        })
        .collect()
}

#[test]
fn a_straight_line_stands_on_its_own_layer_and_changes_nothing_else() {
    let library = plates();
    let layout = layout(&library);
    let plain = request(json!({}));
    let with = request(json!({"offcut_line": {}}));
    let report = with.cutting_report(&library, &layout).unwrap();
    let [line] = report.offcut_lines.as_deref().unwrap() else {
        panic!("one sheet, one line");
    };
    // The same from the job alone, as a program without the search gets it.
    let (job, _) = with.job(&library).unwrap();
    let alone = nestbolt_core::offcut_line::plan(&job, &layout, Default::default()).unwrap();
    assert_eq!(json!(alone), json!([line]));
    // The big plate ends at 85 mm; the default distance is 5 mm.
    assert_eq!(line.paths_mm, [[[0.0, 90.0], [300.0, 90.0]]]);
    assert_eq!(
        (line.gap_mm, line.length_mm, line.no_line),
        (5.0, 300.0, None)
    );
    assert_eq!(
        (line.pieces[0].width_mm, line.pieces[0].height_mm),
        (300.0, 310.0)
    );
    assert!(
        plain
            .cutting_report(&library, &layout)
            .unwrap()
            .offcut_lines
            .is_none()
    );

    let (svg, dxf) = (
        file(&library, &with, &layout, "svg"),
        file(&library, &with, &layout, "dxf"),
    );
    assert!(svg.contains(r##"<g id="OFFCUT" fill="none" stroke="#a00000" stroke-width="0.1">"##));
    assert_eq!(lines_on(&dxf, "OFFCUT"), [[0.0, 90.0, 300.0, 90.0]]);
    // Last in the file, and without it the file is the one from before.
    assert!(dxf.rfind("\nOFFCUT\n") > dxf.rfind("\nCUT\n"));
    let before = file(&library, &plain, &layout, "svg");
    let (start, end) = (
        svg.find("<g id=\"OFFCUT\"").unwrap(),
        svg.rfind("</svg>").unwrap(),
    );
    assert_eq!(svg[..start].to_owned() + &svg[end..], before);
    assert!(!file(&library, &plain, &layout, "dxf").contains("OFFCUT"));

    let inches = request(json!({"offcut_line": {}, "dxf_inches": true}));
    let inches = lines_on(&file(&library, &inches, &layout, "dxf"), "OFFCUT");
    assert!(
        (inches[0][1] - 90.0 / 25.4).abs() < 1e-6 && (inches[0][2] - 300.0 / 25.4).abs() < 1e-6
    );
}

#[test]
fn a_stepped_line_follows_the_plates() {
    let library = plates();
    let layout = layout(&library);
    let with = request(json!({"offcut_line": {"shape": "stepped", "gap_mm": 20}}));
    let report = with.cutting_report(&library, &layout).unwrap();
    let line = &report.offcut_lines.unwrap()[0];
    assert_eq!(
        line.paths_mm,
        [[
            [0.0, 105.0],
            [125.0, 105.0],
            [125.0, 55.0],
            [190.0, 55.0],
            [190.0, 0.0]
        ]]
    );
    assert_eq!(line.length_mm, 125.0 + 50.0 + 65.0 + 55.0);
    let area = 300.0 * 400.0 - 125.0 * 105.0 - 65.0 * 55.0;
    assert!((line.pieces[0].area_mm2 - area).abs() < 1e-6);
    // One polyline, so that a machine pierces once and cuts it in one go.
    let dxf = file(&library, &with, &layout, "dxf");
    assert!(lines_on(&dxf, "OFFCUT").is_empty());
    assert_eq!(dxf.matches("\n8\nOFFCUT\n").count(), 1);
}

/// OFFCUT has "cut" in its name, by which the importer finds cut layers.
#[test]
fn a_file_with_a_line_reads_back_as_the_same_parts() {
    let library = plates();
    let layout = layout(&library);
    for shape in ["straight", "stepped"] {
        let with = request(json!({"offcut_line": {"shape": shape, "gap_mm": 20}}));
        for format in ["svg", "dxf"] {
            let text = file(&library, &with, &layout, format);
            let name = format!("sheet-0.{format}");
            let back = Library::import(&[(name, text)], &Options::default()).unwrap();
            let mut areas: Vec<_> = back.parts.iter().map(|p| p.area_mm2.round()).collect();
            areas.sort_by(f64::total_cmp);
            assert_eq!(areas, [1800.0, 7600.0], "{shape} {format}");
        }
    }
}

#[test]
fn the_offcut_file_is_what_the_line_cuts_off() {
    let library = plates();
    let layout = layout(&library);
    let leftover = |line: Value| {
        let request = request(line);
        let report = offcut::for_request(
            &request,
            &library,
            &layout,
            Some("sheet-0"),
            offcut::Options::default(),
        )
        .unwrap();
        assert_eq!(report.remnants.len(), 1);
        report.remnants[0].clone()
    };
    // Without a line: from the plate's top and the edge spacing up.
    assert!((leftover(json!({})).height_mm - 314.0).abs() < 0.02);
    let straight = leftover(json!({"offcut_line": {"gap_mm": 25}}));
    assert_eq!((straight.width_mm, straight.height_mm), (300.0, 290.0));
    let stepped = leftover(json!({"offcut_line": {"shape": "stepped", "gap_mm": 20}}));
    assert_eq!((stepped.width_mm, stepped.height_mm), (300.0, 400.0));
    // And it comes back as the sheet of the next job.
    let sheet = SheetImport::read("left.dxf", &stepped.to_dxf().unwrap(), &Options::default());
    let sheet = &sheet.unwrap().outlines[0];
    assert!((sheet.width_mm - 300.0).abs() < 0.01 && (sheet.height_mm - 400.0).abs() < 0.01);
}

#[test]
fn leads_and_a_wider_part_spacing_push_the_line_away() {
    let library = plates();
    let layout = layout(&library);
    let y = |extra: Value| {
        let report = request(extra).cutting_report(&library, &layout).unwrap();
        report.offcut_lines.unwrap()[0].paths_mm[0][0][1]
    };
    // The import's tolerance comes on top of the spacing.
    let spaced = y(json!({"offcut_line": {"gap_mm": 0.5}, "spacing_mm": 3}));
    assert!((88.0..88.02).contains(&spaced), "{spaced}");
    // The lead of the big plate stands above it only if its start is on that side; either
    // way the line keeps clear of it, which the engine checks by itself.
    let led = json!({"offcut_line": {}, "lead_in": {"kerf_mm": 1, "length_mm": 8}});
    let report = request(led.clone())
        .cutting_report(&library, &layout)
        .unwrap();
    let highest = (report.lead_in.as_ref().unwrap().parts.iter())
        .map(|p| p.bounds_mm[3])
        .fold(85.0, f64::max);
    assert!((y(led) - highest - 5.0).abs() < 0.01);
    // A kerf that the request names keeps the cut off the finished part.
    for kerf in ["common_line", "lead_in"] {
        let wide =
            json!({"offcut_line": {"gap_mm": 0.1}, "spacing_mm": 0.1, kerf: {"kerf_mm": 1.5}});
        let report = request(wide).cutting_report(&library, &layout).unwrap();
        let kept = report.offcut_lines.unwrap()[0].gap_mm;
        assert!((1.5..1.52).contains(&kept), "{kerf}: {kept}");
    }
}

/// An engraving layer of that name would be cut, or the line engraved.
#[test]
fn an_engraving_layer_called_offcut_is_refused_before_the_search() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="100mm" height="80mm" viewBox="0 0 100 80">
<g inkscape:groupmode="layer" inkscape:label="CUT"><path d="M0 0H100V80H0Z"/></g>
<g inkscape:groupmode="layer" inkscape:label="Offcut"><path d="M10 10H50" stroke="black"/></g></svg>"#;
    let options = Options {
        engrave_layers: Some(vec!["Offcut".into()]),
        ..Options::default()
    };
    let library = Library::import(&[("plate.svg".into(), svg.into())], &options).unwrap();
    assert!(request(json!({})).job(&library).is_ok());
    let why = request(json!({"offcut_line": {}}))
        .job(&library)
        .unwrap_err();
    assert!(
        why.to_string().contains("rename the engraving layer"),
        "{why}"
    );
}

#[test]
fn a_sheet_without_a_line_says_why() {
    let library = plates();
    let layout = layout(&library);
    let why = |sheet: Value| {
        let mut request = request(json!({"offcut_line": {}}));
        request.sheets = vec![serde_json::from_value(sheet).unwrap()];
        let report = request.cutting_report(&library, &layout).unwrap();
        assert!(
            report.validation.valid,
            "{:?}",
            report.validation.violations
        );
        let line = report.offcut_lines.unwrap().remove(0);
        assert!(line.paths_mm.is_empty() == line.no_line.is_some());
        line.no_line
    };
    assert_eq!(
        why(json!({"width_mm": 180, "height_mm": 95})),
        Some(NoLine::TooSmall)
    );
    let outline = json!([{"outer": [[0, 0], [300, 0], [300, 200], [150, 400], [0, 400]]}]);
    let remnant = json!({"width_mm": 300, "height_mm": 400, "outline_mm": outline});
    assert_eq!(why(remnant), Some(NoLine::Remnant));
    // The rectangle that an earlier line left is a sheet like any other.
    let whole = json!([{"outer": [[0, 0], [300, 0], [300, 400], [0, 400]]}]);
    let leftover = json!({"width_mm": 300, "height_mm": 400, "outline_mm": whole});
    assert_eq!(why(leftover), None);
    // A damaged corner in the way: the line passes above it.
    let defect = json!([{"outer": [[250, 60], [290, 60], [290, 130], [250, 130]]}]);
    let damaged = json!({"width_mm": 300, "height_mm": 400, "defects_mm": defect});
    assert_eq!(why(damaged.clone()), None);
    let mut request = request(json!({"offcut_line": {}}));
    request.sheets = vec![serde_json::from_value(damaged).unwrap()];
    let report = request.cutting_report(&library, &layout).unwrap();
    assert_eq!(report.offcut_lines.unwrap()[0].paths_mm[0][0], [0.0, 135.0]);
}

#[test]
fn a_quote_counts_the_line_as_one_more_cut() {
    let library = plates();
    let layout = layout(&library);
    let quote = |extra: Value| {
        nestbolt_core::quote::for_request(&request(extra), &library, &layout, &Pricing::default())
            .unwrap()
    };
    let (plain, line) = (quote(json!({})), quote(json!({"offcut_line": {}})));
    assert!((line.net_cut_length_mm - plain.net_cut_length_mm - 300.0).abs() < 1e-6);
    assert_eq!(line.total_pierces, plain.total_pierces + 1);
}

#[test]
fn wrong_settings_are_refused() {
    let library = plates();
    for gap in [0.0, -1.0, 1001.0] {
        let wrong = request(json!({"offcut_line": {"gap_mm": gap}}));
        let why = wrong.job(&library).unwrap_err().to_string();
        assert!(why.contains("gap_mm must be from 0.1 to 1000 mm"), "{why}");
    }
    let known = |v: Value| serde_json::from_value::<nestbolt_core::offcut_line::Options>(v);
    assert!(known(json!({"shape": "curved"})).is_err() && known(json!({"offset": 3})).is_err());
    assert_eq!(
        known(json!({"shape": "stepped"})).unwrap().shape,
        Shape::Stepped
    );

    let project = include_str!("fixtures/roundtrip.lbrn2");
    let library =
        Library::import(&[("p.lbrn2".into(), project.into())], &Options::default()).unwrap();
    let why = request(json!({"offcut_line": {}}))
        .job(&library)
        .unwrap_err();
    assert!(
        why.to_string().contains("add the line in LightBurn"),
        "{why}"
    );
    let led = request(json!({"offcut_line": {}, "lead_in": {"kerf_mm": 0.2}}));
    assert!(led.job(&library).is_ok());
}
