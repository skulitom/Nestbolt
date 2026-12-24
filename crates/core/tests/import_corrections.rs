//! What a person can correct where a drawing says something else than it means: a
//! part that is a thin ring because its edge is drawn twice or has a line to
//! stitch beside it, and a drawing at the wrong size.
use nestbolt_core::{
    import::{Import, ImportEntry, Options, import_dxf, import_svg},
    project::{DrawingFile, Library},
};
use serde_json::{Value, json};

/// A drawing of 300 x 200 mm. Its lines are black unless they say otherwise.
fn svg(shapes: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="200mm" viewBox="0 0 300 200" fill="none" stroke="#000000">{shapes}</svg>"##
    )
}

fn rect(x: f64, y: f64, w: f64, h: f64, more: &str) -> String {
    format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}" {more}/>"#)
}

fn circle(x: f64, y: f64, r: f64, more: &str) -> String {
    format!(r#"<circle cx="{x}" cy="{y}" r="{r}" {more}/>"#)
}

fn solid(parts: &[&str]) -> Options {
    Options {
        solid_parts: Some(parts.iter().map(|id| id.to_string()).collect()),
        ..Default::default()
    }
}

/// The parts that an import calls thin rings, whether they look drawn twice, and
/// how wide they are.
fn rings(import: &Import) -> Vec<(Vec<String>, bool, [f64; 2])> {
    let entries = import.report.entries.iter();
    entries
        .filter_map(|entry| match entry {
            ImportEntry::ThinRings {
                parts,
                drawn_twice,
                narrowest_mm,
                widest_mm,
            } => Some((parts.clone(), *drawn_twice, [*narrowest_mm, *widest_mm])),
            _ => None,
        })
        .collect()
}

fn shapes(import: &Import) -> Vec<(&str, usize, f64)> {
    let parts = import.parts.iter();
    parts
        .map(|p| (p.id.as_str(), p.holes.len(), (p.area * 10.0).round() / 10.0))
        .collect()
}

#[test]
fn an_outline_drawn_twice_is_said_and_counts_once_when_asked() {
    // As two strokes of a traced pen line are: the plate, and the hole in it.
    let drawing = svg(&[
        rect(10.0, 10.0, 170.0, 100.0, ""),
        rect(10.3, 10.3, 169.4, 99.4, ""),
        circle(60.0, 60.0, 10.0, ""),
        circle(60.0, 60.0, 9.7, ""),
        rect(200.0, 10.0, 50.0, 40.0, ""),
    ]
    .concat());
    let read = import_svg(&drawing, &Options::default()).unwrap();
    let [(parts, true, [narrow, wide])] = &rings(&read)[..] else {
        panic!("{:?}", read.warnings);
    };
    assert_eq!(parts, &["part-1", "part-2"]);
    assert!((narrow - 0.3).abs() < 0.01 && (wide - 0.3).abs() < 0.01);
    // Nothing is changed by itself: the drawing may mean a frame.
    assert_eq!(read.parts.len(), 3);
    assert_eq!(read.parts[0].holes.len(), 1);
    let said = &read.warnings[0];
    assert!(
        said.contains(r#""part-1" and "part-2" are rings only 0.3 mm wide"#)
            && said.contains("drawn or traced twice"),
        "{said}"
    );

    let read = import_svg(&drawing, &solid(&["part-1"])).unwrap();
    let [("part-1", 1, area), ("part-3", 0, 2000.0)] = shapes(&read)[..] else {
        panic!("{:?}", shapes(&read));
    };
    let plate = 17000.0 - std::f64::consts::PI * 100.0;
    assert!((area - plate).abs() < 1.0, "{area}");
    assert!(rings(&read).is_empty(), "{:?}", read.warnings);
    let made = read.report.entries.iter().find_map(|entry| match entry {
        ImportEntry::MadeSolid {
            parts,
            left_out,
            marks,
            absorbed,
            unchanged,
        } => Some((
            parts.clone(),
            *left_out,
            *marks,
            absorbed.clone(),
            unchanged.clone(),
        )),
        _ => None,
    });
    let ids = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    assert_eq!(
        made,
        Some((ids(&["part-1"]), 2, 0, ids(&["part-2"]), vec![])),
        "{:?}",
        read.warnings
    );
    assert!(
        read.parts[0]
            .artwork
            .as_ref()
            .is_none_or(|a| a.elements.is_empty())
    );
}

#[test]
fn a_line_to_stitch_is_engraved_and_the_holes_inside_it_stay_holes() {
    let red = r##"stroke="#ff0000" stroke-dasharray="3 2""##;
    let drawing = svg(&[
        rect(10.0, 10.0, 220.0, 160.0, ""),
        rect(14.0, 14.0, 212.0, 152.0, red),
        circle(60.0, 60.0, 3.0, ""),
        circle(120.0, 60.0, 3.0, ""),
    ]
    .concat());
    let read = import_svg(&drawing, &Options::default()).unwrap();
    // The rivet holes are discs of their own as long as the stitching is a hole.
    assert_eq!(read.parts.len(), 3);
    let [(parts, false, [4.0, 4.0])] = &rings(&read)[..] else {
        panic!("{:?}", read.warnings);
    };
    assert_eq!(parts, &["part-1"]);
    assert!(
        read.warnings[0].contains("a line to stitch, fold or engrave"),
        "{:?}",
        read.warnings
    );

    let read = import_svg(&drawing, &solid(&["part-1"])).unwrap();
    assert_eq!(read.parts.len(), 1, "{:?}", read.warnings);
    assert_eq!(read.parts[0].holes.len(), 2);
    let artwork = read.parts[0].artwork.as_ref().unwrap();
    assert_eq!(artwork.contour_colors, ["#000000"; 3]);
    let [stitching] = &artwork.elements[..] else {
        panic!("{:?}", artwork.elements);
    };
    assert_eq!(stitching.layer.as_deref(), Some("ENGRAVE-INNER"));
    // In the colour it was drawn in, which is none of the cuts.
    assert!(
        stitching.svg.contains(r##"stroke="#ff0000""##),
        "{}",
        stitching.svg
    );
    assert!(
        read.warnings[0].contains("1 inner line is engraved, not cut")
            && read.warnings[0]
                .contains(r#""part-2" and "part-3" are no part of their own any more"#),
        "{:?}",
        read.warnings
    );
}

#[test]
fn a_line_in_the_colour_of_the_cuts_gets_another_when_it_is_engraved() {
    let drawing = svg(&(rect(10.0, 10.0, 100.0, 80.0, "") + &rect(14.0, 14.0, 92.0, 72.0, "")));
    // Nothing tells such a line from the opening of a frame but the person.
    let read = import_svg(&drawing, &Options::default()).unwrap();
    assert!(rings(&read).is_empty(), "{:?}", read.warnings);
    let read = import_svg(&drawing, &solid(&["part-1"])).unwrap();
    assert_eq!(shapes(&read), [("part-1", 0, 8000.0)]);
    let artwork = read.parts[0].artwork.as_ref().unwrap();
    assert_eq!(artwork.elements.len(), 1);
    assert!(!artwork.elements[0].svg.contains("#000000"));
}

#[test]
fn a_solid_part_without_a_line_beside_its_edge_has_all_its_inner_lines_engraved() {
    let drawing = svg(&[
        rect(10.0, 10.0, 200.0, 150.0, ""),
        circle(60.0, 60.0, 20.0, ""),
        circle(60.0, 60.0, 8.0, ""),
        rect(120.0, 40.0, 30.0, 30.0, ""),
    ]
    .concat());
    assert_eq!(
        import_svg(&drawing, &Options::default())
            .unwrap()
            .parts
            .len(),
        2
    );
    let read = import_svg(&drawing, &solid(&["part-1"])).unwrap();
    assert_eq!(shapes(&read), [("part-1", 0, 30000.0)]);
    assert_eq!(read.parts[0].artwork.as_ref().unwrap().elements.len(), 3);
    // Asked again of one that is solid, it says so.
    let plain = svg(&rect(10.0, 10.0, 20.0, 20.0, ""));
    let read = import_svg(&plain, &solid(&["part-1"])).unwrap();
    assert_eq!(read.warnings, [r#""part-1" was solid already"#]);
}

#[test]
fn frames_washers_flanges_and_gaskets_are_left_in_peace() {
    let blue = r##"stroke="#0000ff""##;
    let bolts = |r: f64, at: f64| {
        let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
        corners
            .map(|(x, y)| circle(100.0 + at * x, 100.0 + at * y, r, ""))
            .concat()
    };
    for (name, shapes) in [
        (
            "a picture frame",
            rect(10.0, 10.0, 240.0, 180.0, "") + &rect(30.0, 30.0, 200.0, 140.0, ""),
        ),
        (
            "a narrow frame",
            rect(10.0, 10.0, 100.0, 100.0, "") + &rect(15.0, 15.0, 90.0, 90.0, ""),
        ),
        (
            "an M8 washer",
            circle(50.0, 50.0, 8.0, "") + &circle(50.0, 50.0, 4.2, ""),
        ),
        (
            "a thin ring",
            circle(50.0, 50.0, 15.0, "") + &circle(50.0, 50.0, 13.0, ""),
        ),
        (
            "a flange",
            circle(100.0, 100.0, 80.0, "") + &circle(100.0, 100.0, 40.0, "") + &bolts(6.0, 42.0),
        ),
        (
            "a gasket",
            rect(40.0, 40.0, 120.0, 120.0, r#"rx="12""#)
                + &rect(50.0, 50.0, 100.0, 100.0, r#"rx="25""#)
                + &bolts(2.0, 53.0),
        ),
        (
            "a frame with its openings in another colour, as holes are too",
            rect(10.0, 10.0, 100.0, 100.0, "")
                + &rect(18.0, 18.0, 84.0, 84.0, blue)
                + &rect(150.0, 10.0, 60.0, 60.0, "")
                + &circle(180.0, 40.0, 5.0, blue),
        ),
    ] {
        let read = import_svg(&svg(&shapes), &Options::default()).unwrap();
        assert!(rings(&read).is_empty(), "{name}: {:?}", read.warnings);
    }
}

/// Group codes 0 to 8 and a polyline as CAD programs write them.
fn dxf(insunits: u32, layers: &[(&str, &str)], entities: &str) -> String {
    let layer =
        |(name, line): &(&str, &str)| format!("0\nLAYER\n2\n{name}\n70\n0\n62\n7\n6\n{line}\n");
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n{insunits}\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n{}0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n",
        layers.iter().map(layer).collect::<String>()
    )
}

fn dxf_circle(layer: &str, x: f64, y: f64, r: f64) -> String {
    format!("0\nCIRCLE\n8\n{layer}\n10\n{x}\n20\n{y}\n40\n{r}\n")
}

#[test]
fn a_flange_whose_pitch_circle_was_read_as_its_bore_can_be_put_right() {
    let entities = [
        dxf_circle("OUTLINES", 0.0, 0.0, 82.5),
        dxf_circle("OUTLINES", 0.0, 0.0, 30.0),
        dxf_circle("CENTER", 0.0, 0.0, 62.5),
        dxf_circle("OUTLINES", 45.0, 0.0, 9.0),
        dxf_circle("OUTLINES", -45.0, 0.0, 9.0),
    ]
    .concat();
    let layers = [("OUTLINES", "CONTINUOUS"), ("CENTER", "CENTER2")];
    let both = Options {
        layers: Some(vec!["OUTLINES".into(), "CENTER".into()]),
        ..Default::default()
    };
    let read = import_dxf(&dxf(4, &layers, &entities), &both).unwrap();
    let [(parts, false, [width, _])] = &rings(&read)[..] else {
        panic!("{:?}", read.warnings);
    };
    assert_eq!(parts, &["part-1"]);
    assert!((width - 20.0).abs() < 0.01, "{width}");
    let read = import_dxf(
        &dxf(4, &layers, &entities),
        &Options {
            solid_parts: Some(vec!["part-1".into()]),
            ..both
        },
    )
    .unwrap();
    assert_eq!(read.parts.len(), 1, "{:?}", read.warnings);
    assert_eq!(read.parts[0].holes.len(), 3);
    let marks = &read.parts[0].artwork.as_ref().unwrap().elements;
    assert_eq!(marks.len(), 1);
    assert_eq!(marks[0].layer.as_deref(), Some("ENGRAVE-INNER"));
}

#[test]
fn a_shape_pasted_twice_a_little_off_is_said() {
    let both = |dx: f64| {
        svg(&(rect(10.0, 10.0, 170.0, 100.0, "") + &rect(10.0 + dx, 10.2, 170.0, 100.0, "")))
    };
    let read = import_svg(&both(0.3), &Options::default()).unwrap();
    assert_eq!(read.parts.len(), 2);
    let [ImportEntry::SameOutline { pairs, apart_mm }] = &read.report.entries[..] else {
        panic!("{:?}", read.warnings);
    };
    assert_eq!(pairs, &[["part-1".to_owned(), "part-2".to_owned()]]);
    assert!((0.29..0.37).contains(apart_mm), "{apart_mm}");
    assert!(read.warnings[0].contains("set the quantity of the other to 0"));
    // Two plates that overlap by half are another matter.
    let read = import_svg(&both(85.0), &Options::default()).unwrap();
    assert!(read.report.entries.is_empty(), "{:?}", read.warnings);
}

/// A circle as two arcs, which no comparison piece by piece takes for the circle.
fn arcs(x: f64, y: f64, r: f64) -> String {
    let (left, right) = (x - r, x + r);
    format!(r#"<path d="M{left} {y}A{r} {r} 0 0 1 {right} {y}A{r} {r} 0 0 1 {left} {y}Z"/>"#)
}

#[test]
fn a_closed_line_drawn_twice_in_the_same_place_counts_once() {
    let plate = rect(10.0, 10.0, 80.0, 50.0, "");
    let hole = circle(30.0, 30.0, 10.0, "");
    let drawing = svg(&[
        plate.clone(),
        hole.clone(),
        arcs(30.0, 30.0, 10.0),
        circle(150.0, 50.0, 20.0, ""),
        arcs(150.0, 50.0, 20.0),
    ]
    .concat());
    let read = import_svg(&drawing, &Options::default()).unwrap();
    let once = svg(&[plate.clone(), hole, circle(150.0, 50.0, 20.0, "")].concat());
    let once = import_svg(&once, &Options::default()).unwrap();
    assert_eq!(shapes(&read), shapes(&once));
    let [ImportEntry::RepeatedOutlines { sources }] = &read.report.entries[..] else {
        panic!("{:?}", read.warnings);
    };
    assert_eq!(sources.len(), 2);
    assert_eq!(
        read.warnings,
        ["2 closed lines are drawn twice, each in the same place: they count once"]
    );
    // In a DXF the arcs may begin where the circle does, and go on from it.
    let arc = |from: u32, to: u32| {
        let centre = "10\n40\n20\n25\n40\n10";
        format!("0\nARC\n8\nCUT\n{centre}\n50\n{from}\n51\n{to}\n")
    };
    let sides = "0\nLWPOLYLINE\n8\nCUT\n90\n4\n70\n1\n10\n0\n20\n0\n10\n80\n20\n0\n10\n80\n20\n50\n10\n0\n20\n50\n";
    let hole = dxf_circle("CUT", 40.0, 25.0, 10.0);
    let layers = [("CUT", "CONTINUOUS")];
    for (from, middle) in [(0, 180), (90, 200)] {
        let arcs = arc(from, middle) + &arc(middle, from + 360);
        let entities = [sides, &hole, &arcs].concat();
        let read = import_dxf(&dxf(4, &layers, &entities), &Options::default()).unwrap();
        assert_eq!(
            shapes(&read),
            [("part-1", 1, 3686.0)],
            "{:?}",
            read.warnings
        );
        assert_eq!(
            read.warnings,
            ["1 closed line is drawn twice in the same place: it counts once"]
        );
    }
    // A line that leaves the other for a notch is a line of its own.
    let notched = r#"<path d="M20 20H29V20.1H29.2V20H40V40H20Z"/>"#;
    let drawing = svg(&[plate, rect(20.0, 20.0, 20.0, 20.0, ""), notched.into()].concat());
    let read = import_svg(&drawing, &Options::default()).unwrap();
    let repeated = |e: &ImportEntry| matches!(e, ImportEntry::RepeatedOutlines { .. });
    assert!(!read.report.entries.iter().any(repeated));
}

#[test]
fn a_hole_drawn_twice_a_little_off_is_said() {
    let drawing = |second: String| {
        let hole = circle(30.0, 30.0, 10.0, "");
        svg(&[rect(10.0, 10.0, 80.0, 50.0, ""), hole, second].concat())
    };
    // The second line comes out as a disc to cut, which nobody drew.
    let read = import_svg(&drawing(circle(30.0, 30.0, 9.7, "")), &Options::default()).unwrap();
    assert_eq!(read.parts.len(), 2);
    let [ImportEntry::FillsHole { pairs, apart_mm }] = &read.report.entries[..] else {
        panic!("{:?}", read.warnings);
    };
    assert_eq!(pairs, &[["part-2".to_owned(), "part-1".to_owned()]]);
    assert!((0.29..0.31).contains(apart_mm), "{apart_mm}");
    assert_eq!(
        read.warnings,
        [
            r#""part-2" fills a hole of "part-1", 0.3 mm from its edge at most, as when a hole is drawn twice. If it is no part of its own, set its quantity to 0, or delete it in the drawing"#
        ]
    );
    // Where the two cross, either comes out, by where each line begins.
    for (dx, dy) in [(0.3, 0.0), (-0.3, 0.0), (0.2, 0.2), (0.0, -0.4)] {
        let read = import_svg(
            &drawing(circle(30.0 + dx, 30.0 + dy, 10.0, "")),
            &Options::default(),
        )
        .unwrap();
        let said = read.report.entries.iter().find(|entry| {
            matches!(
                entry,
                ImportEntry::FillsHole { .. } | ImportEntry::HolesTwice { .. }
            )
        });
        assert!(said.is_some(), "{dx} {dy}: {:?}", read.warnings);
    }
    // A disc that lies loosely in a hole is a part like any other.
    let read = import_svg(&drawing(circle(30.0, 30.0, 8.0, "")), &Options::default()).unwrap();
    assert!(read.warnings.is_empty(), "{:?}", read.warnings);
}

#[test]
fn a_library_knows_solid_parts_by_their_ids_and_keeps_the_others_as_they_were() {
    let twice = svg(&[
        rect(10.0, 10.0, 100.0, 60.0, ""),
        rect(10.4, 10.4, 99.2, 59.2, ""),
        circle(60.0, 40.0, 10.0, ""),
        rect(150.0, 10.0, 50.0, 40.0, ""),
    ]
    .concat());
    let plain = svg(&(rect(10.0, 10.0, 90.0, 60.0, "") + &rect(30.0, 30.0, 50.0, 20.0, "")));
    let files = [("door.svg".into(), twice), ("frame.svg".into(), plain)];
    let ids = |library: &Library| {
        let parts = library.parts.iter();
        parts
            .map(|p| (p.id.clone(), p.holes.len()))
            .collect::<Vec<_>>()
    };
    let found = |parts: &[(&str, usize)]| {
        let owned = parts.iter().map(|(id, holes)| (id.to_string(), *holes));
        owned.collect::<Vec<_>>()
    };
    let library = Library::import(&files, &Options::default()).unwrap();
    assert_eq!(
        ids(&library),
        found(&[("door-1", 1), ("door-2", 0), ("door-3", 0), ("frame-1", 1)])
    );
    assert!(
        library.warnings[0].starts_with(r#"door.svg: "door-1" is a ring only 0.4 mm wide"#),
        "{:?}",
        library.warnings
    );
    let ImportEntry::ThinRings { parts, .. } = &library.imports[0].report.entries[0] else {
        panic!("{:?}", library.imports[0].report.entries);
    };
    assert_eq!(parts, &["door-1"]);

    // The disc in it is its hole then, and the other part keeps its id.
    let library = Library::import(&files, &solid(&["door-1"])).unwrap();
    assert_eq!(
        ids(&library),
        found(&[("door-1", 1), ("door-3", 0), ("frame-1", 1)])
    );
    // Its mirror image is as solid as itself.
    let library = Library::import(
        &files,
        &Options {
            mirrored_copies: Some(vec!["door-1".into()]),
            ..solid(&["door-1", "door-1-mirrored"])
        },
    )
    .unwrap();
    assert_eq!(
        ids(&library),
        found(&[
            ("door-1", 1),
            ("door-1-mirrored", 1),
            ("door-3", 0),
            ("frame-1", 1)
        ])
    );
    let error = Library::import(&files, &solid(&["door-7"])).unwrap_err();
    assert_eq!(
        error.to_string(),
        r#"solid_parts: unknown part id "door-7"; these files have: door-1, door-2, door-3, frame-1"#
    );
}

/// All that an import gives but its report: parts, their engraving, and sheets.
fn content(library: &Library) -> Value {
    json!({"parts": library.parts, "sheets": library.sheet_outlines})
}

fn largest(library: &Library) -> [f64; 2] {
    let [x0, y0, x1, y1] = library.parts[0].bounds_mm;
    [x1 - x0, y1 - y0]
}

fn scaled(factor: f64) -> Options {
    Options {
        scale: Some(factor),
        ..Default::default()
    }
}

#[test]
fn a_scale_corrects_a_drawing_that_states_the_wrong_unit() {
    // Millimetres, saved as inches: 1 is the number of inches in a DXF.
    let plate = "0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n140\n20\n0\n10\n140\n20\n90\n10\n0\n20\n90\n";
    let files = [("Drawing1.dxf".into(), dxf(1, &[], plate))];
    let wrong = Library::import(&files, &Options::default()).unwrap();
    assert_eq!(largest(&wrong), [3556.0, 2286.0]);
    assert_eq!(wrong.imports[0].report.scale, None);

    let right = Library::import(&files, &scaled(1.0 / 25.4)).unwrap();
    let [w, h] = largest(&right);
    assert!((w - 140.0).abs() < 1e-9 && (h - 90.0).abs() < 1e-9);
    let report = &right.imports[0].report;
    assert_eq!(report.scale, Some(1.0 / 25.4));
    assert!((report.units.as_ref().unwrap().mm_per_unit - 1.0).abs() < 1e-12);
    assert!(matches!(report.entries[0], ImportEntry::Scaled { .. }));
    assert_eq!(
        right.warnings[0],
        "Drawing1.dxf: every size is multiplied by 0.03937, as asked: the largest part is now 140.0 mm"
    );
    // The library is written and read with it.
    let again: Library = serde_json::from_value(json!(right)).unwrap();
    assert_eq!(again.imports[0].report.scale, Some(1.0 / 25.4));
}

#[test]
fn everything_in_a_drawing_takes_part_in_its_scale() {
    let drawing = |mm: f64| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{}mm" height="{}mm" viewBox="0 0 300 200" fill="none" stroke="#000000">
            <g id="SHEET"><rect x="1" y="1" width="280" height="180"/><circle cx="200" cy="150" r="9"/></g>
            <g id="CUT"><path d="M10 10h80a10 10 0 0 1 10 10v40q-20 20 -90 10z"/><circle cx="40" cy="40" r="4"/></g>
            <g id="ENGRAVE" stroke="#ff0000"><path d="M20 20h30"/><text x="22" y="30" font-size="6" fill="#ff0000" stroke="none">K7</text></g>
            </svg>"##,
            300.0 * mm,
            200.0 * mm
        )
    };
    let options = Options {
        engrave_layers: Some(vec!["ENGRAVE".into()]),
        ..Default::default()
    };
    let import = |mm: f64, scale: Option<f64>| {
        let options = Options {
            scale,
            ..options.clone()
        };
        Library::import(&[("panel.svg".into(), drawing(mm))], &options).unwrap()
    };
    let twice = import(1.0, Some(2.0));
    assert_eq!(content(&twice), content(&import(2.0, None)));
    assert_eq!(twice.sheet_outlines[0].width_mm, 560.0);
    assert_eq!(twice.parts[0].artwork.as_ref().unwrap().elements.len(), 2);
    // The distance between curves and nesting polygons stays what it was.
    assert_eq!(twice.tolerance, import(1.0, None).tolerance);

    // A DXF read twice as large is the one in half as many units to the mm.
    let entities = [
        dxf_circle("0", 0.0, 0.0, 40.0),
        dxf_circle("0", 0.0, 0.0, 8.0),
        "0\nTEXT\n8\nMARKS\n10\n-20\n20\n20\n40\n5\n1\nK7\n".into(),
    ]
    .concat();
    let import = |insunits: u32, scale: Option<f64>| {
        let options = Options {
            scale,
            engrave_layers: Some(vec!["MARKS".into()]),
            ..Default::default()
        };
        Library::import(
            &[("disc.dxf".into(), dxf(insunits, &[], &entities))],
            &options,
        )
        .unwrap()
    };
    // Unit 5 is the centimetre.
    let tenfold = import(4, Some(10.0));
    assert_eq!(content(&tenfold), content(&import(5, None)));
    assert_eq!(tenfold.parts[0].artwork.as_ref().unwrap().elements.len(), 1);
}

#[test]
fn each_drawing_can_have_a_scale_of_its_own() {
    let file = |name: &str, scale: Option<f64>| DrawingFile {
        name: name.into(),
        text: svg(&rect(10.0, 10.0, 20.0, 10.0, "")),
        scale,
        ..Default::default()
    };
    let files = [
        file("a.svg", Some(2.0)),
        file("b.svg", None),
        file("c.svg", Some(1.0)),
    ];
    let library = Library::import_files(&files, &scaled(3.0)).unwrap();
    let widths: Vec<_> = library
        .parts
        .iter()
        .map(|p| p.bounds_mm[2] - p.bounds_mm[0])
        .collect();
    assert_eq!(widths, [40.0, 60.0, 20.0]);
    let scales: Vec<_> = library.imports.iter().map(|f| f.report.scale).collect();
    assert_eq!(scales, [Some(2.0), Some(3.0), Some(1.0)]);
    // One is as good as none, and not worth a word.
    assert_eq!(library.warnings.len(), 2, "{:?}", library.warnings);
}

#[test]
fn a_scale_settles_a_size_that_was_a_guess() {
    let bare = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 70"><path d="M5 5H95V65H5Z" fill="none" stroke="red"/></svg>"#;
    let guess = import_svg(bare, &Options::default()).unwrap();
    // A drawing written by hand is often in mm.
    let said = &guess.warnings[0];
    assert!(
        said.contains("makes its largest part 23.8 mm")
            && said.contains("often in mm: then it is 90.0 mm, so set the SVG user unit to 1 mm")
            && said.contains("Adobe Illustrator counts 72 to the inch: that part would be 31.7 mm"),
        "{said}"
    );
    let units = guess.report.units.as_ref().unwrap();
    assert_eq!(units.other_mm_per_unit, [25.4 / 72.0, 1.0]);
    let settled = import_svg(bare, &scaled(96.0 / 25.4)).unwrap();
    let [x0, _, x1, _] = settled.parts[0].bounds;
    assert!((x1 - x0 - 90.0).abs() < 1e-9);
    assert_eq!(settled.warnings.len(), 1, "{:?}", settled.warnings);
    assert!(settled.warnings[0].contains("the largest part is now 90.0 mm"));

    let tiny = dxf(0, &[], &dxf_circle("0", 0.0, 0.0, 1.0));
    let guess = import_dxf(&tiny, &Options::default()).unwrap();
    assert!(guess.report.entries.contains(&ImportEntry::PossibleInches));
    let settled = import_dxf(&tiny, &scaled(25.4)).unwrap();
    assert_eq!(
        settled.report.entries,
        [ImportEntry::Scaled { factor: 25.4 }]
    );
}

#[test]
fn a_scale_must_be_a_number_above_zero() {
    let drawing = svg(&rect(10.0, 10.0, 20.0, 10.0, ""));
    for factor in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let error = import_svg(&drawing, &scaled(factor)).unwrap_err();
        assert!(error.to_string().contains("scale"), "{factor}: {error}");
    }
}

/// What a part has too much of is said, not that its outline is wrong.
#[test]
fn a_part_with_more_points_than_can_be_checked_says_so() {
    let holes: String = (0..400)
        .map(|n| {
            circle(
                5.0 + 7.0 * f64::from(n % 40),
                5.0 + 7.0 * f64::from(n / 40),
                2.0,
                "",
            )
        })
        .collect();
    let drawing = svg(&(rect(0.0, 0.0, 290.0, 80.0, "") + &holes));
    let error = import_svg(&drawing, &Options::default())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("this part is left out: its outline and 400 holes have")
            && error.contains("larger tolerance"),
        "{error}"
    );
    assert!(!error.contains("crosses or touches itself"), "{error}");
    // A larger tolerance is the way out that it says it is.
    let options = Options {
        tolerance: 0.1,
        ..Default::default()
    };
    assert_eq!(
        import_svg(&drawing, &options).unwrap().parts[0].holes.len(),
        400
    );
}
