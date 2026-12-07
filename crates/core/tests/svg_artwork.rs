//! SVG parts keep their colours, score lines, engraved fills and text, and SVG
//! exports move them with each placement (issue #67).
use nestbolt_core::{
    curves::Affine,
    import::{ImportEntry, Options, SkipReason, import_svg},
    project::{Library, Request},
};
use nestbolt_validator::{
    RigidTransform, Units,
    job::{Layout, Placement, Sheet},
};

const PART: &str = include_str!("fixtures/glowforge-part.svg");
const SHEET_HEIGHT: f64 = 200.0;

/// Three copies, the second rotated and the third mirrored and rotated, each
/// moved so its outline's lower-left bound lies at the given sheet point.
fn placements(library: &Library) -> Vec<RigidTransform> {
    let outer = &library.parts[0].polygon.outer;
    [
        (0.0, false, [5.0, 5.0]),
        (0.6, false, [90.0, 40.0]),
        (1.0, true, [200.0, 40.0]),
    ]
    .into_iter()
    .map(|(rotation_radians, mirrored, at)| {
        let mut transform = RigidTransform {
            translation: [0.0, 0.0],
            rotation_radians,
            mirrored,
        };
        let a = Affine::placement(&transform);
        let low = outer
            .iter()
            .map(|&p| a.apply(p))
            .fold([f64::MAX; 2], |m, q| [m[0].min(q[0]), m[1].min(q[1])]);
        transform.translation = [at[0] - low[0], at[1] - low[1]];
        transform
    })
    .collect()
}

fn job(library: &Library) -> (Request, Layout) {
    let id = &library.parts[0].id;
    let request: Request = serde_json::from_value(serde_json::json!({
        "parts": [{"id": id, "quantity": 3, "rotations": {"kind": "free"}, "allow_mirror": true}],
        "sheets": [{"id": "stock", "width_mm": 300, "height_mm": SHEET_HEIGHT}],
    }))
    .unwrap();
    let layout = Layout {
        version: 1,
        units: Units::Mm,
        sheets: vec![Sheet {
            id: "sheet-0".into(),
            stock_id: "stock".into(),
        }],
        placements: placements(library)
            .into_iter()
            .enumerate()
            .map(|(i, transform)| Placement {
                part_id: id.clone(),
                copy_index: i as u32,
                sheet_id: "sheet-0".into(),
                transform,
            })
            .collect(),
    };
    (request, layout)
}

fn import(options: &Options) -> Library {
    Library::import(&[("glowforge.svg".into(), PART.into())], options).unwrap()
}

/// `matrix(a b c d e f)` as an affine map.
fn matrix(value: &str) -> Affine {
    let inner = value
        .trim()
        .strip_prefix("matrix(")
        .and_then(|v| v.strip_suffix(')'))
        .unwrap();
    let v: Vec<f64> = inner
        .split([' ', ','])
        .filter(|t| !t.is_empty())
        .map(|t| t.parse().unwrap())
        .collect();
    Affine {
        m: [[v[0], v[2]], [v[1], v[3]]],
        t: [v[4], v[5]],
    }
}

/// Vertices of a path written with M, L and Z only.
fn vertices(d: &str) -> Vec<[f64; 2]> {
    let tokens: Vec<&str> = d.split_whitespace().collect();
    let mut points = vec![];
    let mut i = 0;
    while i < tokens.len() {
        match tokens[i] {
            "M" | "L" => {
                points.push([
                    tokens[i + 1].parse().unwrap(),
                    tokens[i + 2].parse().unwrap(),
                ]);
                i += 3;
            }
            "Z" => i += 1,
            other => panic!("unexpected path command {other}"),
        }
    }
    points
}

fn sheet_point(placement: &RigidTransform, p: [f64; 2]) -> [f64; 2] {
    let q = Affine::placement(placement).apply(p);
    [q[0], SHEET_HEIGHT - q[1]]
}

fn close(a: [f64; 2], b: [f64; 2], tolerance: f64) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= tolerance
}

#[test]
fn default_import_keeps_colours_scores_text_and_engraves() {
    let library = import(&Options::default());
    assert_eq!(library.parts.len(), 1, "{:?}", library.warnings);
    let part = &library.parts[0];
    assert_eq!(part.holes.len(), 1, "the engraved fill is not a hole");
    assert_eq!(part.polygon.holes.len(), 1);
    let artwork = part.artwork.as_ref().expect("kept artwork");
    assert_eq!(artwork.contour_colors, ["#00ff00", "#ff0000"]);
    assert_eq!(artwork.elements.len(), 3, "{:#?}", artwork.elements);
    let [score, text, engrave] = [0, 1, 2].map(|i| artwork.elements[i].svg.as_str());
    assert!(score.starts_with("<path d=\"M 40 15 L 40 55\""), "{score}");
    assert!(score.contains("stroke=\"#808080\"") && score.contains("fill=\"none\""));
    assert!(score.contains("stroke-width=\"0.2\""), "{score}");
    assert!(text.starts_with("<text x=\"45\" y=\"30\""), "{text}");
    assert!(text.contains(">Hello <tspan font-weight=\"bold\">G&amp;F</tspan></text>"));
    assert!(text.contains("fill=\"#0000ff\"") && text.contains("font-size=\"5\""));
    assert!(engrave.contains("fill=\"#000000\"") && engrave.contains("stroke=\"none\""));
    assert!(engrave.contains("fill-opacity=\"0.5\"") && !engrave.contains("filter"));
    for element in &artwork.elements {
        for unsafe_text in ["onclick", "onmouseover", "alert", "example.invalid", "url("] {
            assert!(!element.svg.contains(unsafe_text), "{}", element.svg);
        }
    }

    let report = &library.imports[0].report;
    assert!(report.open_contours.is_empty());
    assert!(report.entries.iter().any(|e| matches!(e,
        ImportEntry::OpenArtwork { sources } if sources.len() == 1 && sources[0].id.as_deref() == Some("score"))));
    assert!(report.entries.iter().any(|e| matches!(
        e,
        ImportEntry::Skipped {
            reason: SkipReason::FillOnly,
            count: 1,
            ..
        }
    )));
    // The linked image is left out; text, score and engrave are kept.
    assert!(report.entries.iter().any(|e| matches!(
        e,
        ImportEntry::Artwork {
            kept: 3,
            parts: 1,
            left_out: 1
        }
    )));

    // Choosing the cut colours explicitly gives the same part and artwork.
    let explicit = import(&Options {
        colors: Some(vec!["#00ff00".into(), "#ff0000".into()]),
        ..Options::default()
    });
    assert_eq!(explicit.parts[0].holes.len(), 1);
    assert_eq!(explicit.parts[0].artwork, library.parts[0].artwork);
}

#[test]
fn svg_export_moves_each_part_as_one_group_with_its_colours() {
    let library = import(&Options::default());
    let part = &library.parts[0];
    let (request, layout) = job(&library);
    let report = request.cutting_report(&library, &layout).unwrap();
    assert!(
        report.validation.valid,
        "{:?}",
        report.validation.violations
    );
    let svg = library
        .export_sheet(&request, &layout, "sheet-0", "svg", None)
        .unwrap();
    for unsafe_text in [
        "script",
        "onclick",
        "onmouseover",
        "alert",
        "foreignObject",
        "example.invalid",
        "url(",
        "<a ",
    ] {
        assert!(!svg.contains(unsafe_text), "{unsafe_text} in {svg}");
    }
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let cut = doc
        .descendants()
        .find(|n| n.attribute("id") == Some("CUT"))
        .unwrap();
    assert_eq!(cut.children().filter(|n| n.is_element()).count(), 0);

    let placed_outer: Vec<Vec<[f64; 2]>> = placements(&library)
        .iter()
        .map(|t| {
            part.polygon
                .outer
                .iter()
                .map(|&p| sheet_point(t, p))
                .collect()
        })
        .collect();
    for (copy, transform) in placements(&library).iter().enumerate() {
        let group = doc
            .descendants()
            .find(|n| n.attribute("id") == Some(&format!("{}#{copy}", part.id)))
            .unwrap();
        let g = matrix(group.attribute("transform").unwrap());
        assert!(
            (g.determinant() + if transform.mirrored { -1.0 } else { 1.0 }).abs() < 1e-9,
            "a placement keeps the part's size and flips Y for SVG"
        );
        let paths: Vec<_> = group
            .children()
            .filter(|n| n.has_tag_name("path"))
            .collect();
        let contour = |kind: &str| {
            paths
                .iter()
                .find(|n| n.attribute("data-contour") == Some(kind))
                .unwrap()
        };
        assert_eq!(contour("outer").attribute("stroke"), Some("#00ff00"));
        assert_eq!(contour("hole").attribute("stroke"), Some("#ff0000"));
        // The outline in the group, moved by its transform, is the placed
        // collision outline.
        let outer = vertices(contour("outer").attribute("d").unwrap());
        assert_eq!(outer.len(), 5);
        for p in outer {
            let q = g.apply(p);
            assert!(
                placed_outer[copy].iter().any(|&v| close(q, v, 1e-6)),
                "copy {copy}: {q:?} is not on the placed outline"
            );
        }
        let elements: Vec<_> = group.children().filter(|n| n.has_tag_name("g")).collect();
        assert_eq!(elements.len(), 3);
        // The score line's source start (40, 15) lies at (40, -15) in the
        // part's Y-up frame; both transforms take it to the placed point.
        let score = elements[0];
        let line = score.first_element_child().unwrap();
        assert_eq!(line.attribute("stroke"), Some("#808080"));
        let local = matrix(score.attribute("transform").unwrap());
        let start = vertices(line.attribute("d").unwrap())[0];
        assert!(close(
            g.apply(local.apply(start)),
            sheet_point(transform, [40.0, -15.0]),
            1e-6
        ));
        let text = elements[1].first_element_child().unwrap();
        assert!(text.has_tag_name("text"));
        assert_eq!(text.attribute("fill"), Some("#0000ff"));
        let label: String = text
            .descendants()
            .filter(|n| n.is_text())
            .map(|n| n.text().unwrap())
            .collect();
        assert_eq!(label, "Hello G&F");
        let engrave = elements[2].first_element_child().unwrap();
        assert_eq!(engrave.attribute("fill"), Some("#000000"));
        assert_eq!(engrave.attribute("stroke"), Some("none"));
    }
}

#[test]
fn libraries_round_trip_and_older_libraries_export_on_cut() {
    let library = import(&Options::default());
    let (request, layout) = job(&library);
    let json = serde_json::to_value(&library).unwrap();
    assert!(json["parts"][0]["artwork"]["elements"].is_array());
    let reread: Library = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(
        reread
            .export_sheet(&request, &layout, "sheet-0", "svg", None)
            .unwrap(),
        library
            .export_sheet(&request, &layout, "sheet-0", "svg", None)
            .unwrap()
    );
    // A library written before parts kept artwork has no such field.
    let mut older = json;
    older["parts"][0].as_object_mut().unwrap().remove("artwork");
    let older: Library = serde_json::from_value(older).unwrap();
    let svg = older
        .export_sheet(&request, &layout, "sheet-0", "svg", None)
        .unwrap();
    assert!(!svg.contains("data-contour") && !svg.contains("<text"));
    assert_eq!(svg.matches("fill-rule=\"evenodd\"").count(), 3);
}

#[test]
fn common_line_keeps_outlines_on_cut_with_the_artwork_alongside() {
    let library = import(&Options::default());
    let (mut request, layout) = job(&library);
    request.common_line =
        Some(serde_json::from_value(serde_json::json!({"kerf_mm": 0.2})).unwrap());
    let report = request.cutting_report(&library, &layout).unwrap();
    assert!(
        report.validation.valid,
        "{:?}",
        report.validation.violations
    );
    let svg = library
        .export_sheet(&request, &layout, "sheet-0", "svg", None)
        .unwrap();
    let doc = roxmltree::Document::parse(&svg).unwrap();
    let cut = doc
        .descendants()
        .find(|n| n.attribute("id") == Some("CUT"))
        .unwrap();
    assert_eq!(cut.children().filter(|n| n.is_element()).count(), 3);
    assert!(!svg.contains("data-contour"));
    assert_eq!(svg.matches("<text").count(), 3);
    let id = &library.parts[0].id;
    for copy in 0..3 {
        for name in [format!("{id}#{copy}"), format!("{id}#{copy}-artwork")] {
            let found = doc
                .descendants()
                .filter(|n| n.attribute("id") == Some(&name));
            assert_eq!(found.count(), 1, "{name}");
        }
    }
    assert_eq!(svg.matches("stroke=\"#808080\"").count(), 3);
}

#[test]
fn open_paths_off_every_part_still_fail() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="80mm" viewBox="0 0 100 80">
        <rect x="10" y="10" width="30" height="30" fill="none" stroke="#00ff00"/>
        <path id="stray" d="M 60 10 L 90 40" fill="none" stroke="#808080"/>
        <path id="crossing" d="M 20 20 L 50 20" fill="none" stroke="#808080"/>
    </svg>"##;
    let error = Library::import(&[("stray.svg".into(), svg.into())], &Options::default())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("2 selected contour(s) remain open"),
        "{error}"
    );
    assert!(
        error.contains("stray") && error.contains("crossing"),
        "{error}"
    );
    // Low-level import keeps the part and reports both paths.
    let import = import_svg(svg, &Options::default()).unwrap();
    assert_eq!(import.report.open_contours.len(), 2);
}

#[test]
fn drawings_with_black_outlines_only_keep_no_artwork() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40">
        <rect x="0" y="0" width="20" height="20"/>
        <circle cx="40" cy="20" r="8" fill="none" stroke="black"/>
    </svg>"##;
    let import = import_svg(svg, &Options::default()).unwrap();
    assert_eq!(import.parts.len(), 2);
    assert!(import.parts.iter().all(|p| p.artwork.is_none()));
    assert!(
        !import
            .report
            .entries
            .iter()
            .any(|e| matches!(e, ImportEntry::Artwork { .. }))
    );
}

/// The SVG export of a DXF part is written exactly as before parts kept
/// artwork: one evenodd path per placement on CUT.
#[test]
fn dxf_parts_export_svg_as_before() {
    let mut dxf = String::from(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n",
    );
    let corners = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        dxf.push_str(&format!(
            "0\nLINE\n8\nCUT\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a[0], a[1], b[0], b[1]
        ));
    }
    dxf.push_str("0\nENDSEC\n0\nEOF\n");
    let library = Library::import(&[("plate.dxf".into(), dxf)], &Options::default()).unwrap();
    assert!(library.parts[0].artwork.is_none());
    let request: Request = serde_json::from_value(serde_json::json!({
        "parts": [{"id": "plate-1", "quantity": 1}],
        "sheets": [{"id": "stock", "width_mm": 50, "height_mm": 30}],
    }))
    .unwrap();
    let layout = Layout {
        version: 1,
        units: Units::Mm,
        sheets: vec![Sheet {
            id: "sheet-0".into(),
            stock_id: "stock".into(),
        }],
        placements: vec![Placement {
            part_id: "plate-1".into(),
            copy_index: 0,
            sheet_id: "sheet-0".into(),
            transform: RigidTransform {
                translation: [5.0, 25.0],
                rotation_radians: -std::f64::consts::FRAC_PI_2,
                mirrored: false,
            },
        }],
    };
    let svg = library
        .export_sheet(&request, &layout, "sheet-0", "svg", None)
        .unwrap();
    assert_eq!(
        svg,
        r##"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="50mm" height="30mm" viewBox="0 0 50 30">
<title>nestbolt job: sheet-0</title>
<g id="CUT" fill="none" stroke="#000000" stroke-width="0.1">
<path id="plate-1#0" fill-rule="evenodd" d="M 5 5 L 5 25 L 15 25 L 15 5 L 5 5 Z"/>
</g>
</svg>
"##
    );
}

#[test]
fn kept_elements_are_sanitised() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100mm" height="100mm" viewBox="0 0 100 100">
        <rect x="0" y="0" width="100" height="100" fill="none" stroke="#00ff00"/>
        <image x="10" y="10" width="5" height="5" xlink:href="data:image/png;base64,iVBORw0KGgo="/>
        <image x="20" y="10" width="5" height="5" href="data:image/svg+xml;base64,PHN2Zz48c2NyaXB0Lz48L3N2Zz4="/>
        <text x="10" y="50" onload="alert(1)">Hi<script>alert(2)</script><tspan onclick="alert(3)" fill="url(https://example.invalid/p.svg#p)">!</tspan></text>
        <path d="M 30 30 L 60 60" style="stroke:url(javascript:alert(4));fill:none" onmouseover="alert(5)"/>
        <g transform="translate(5 5)"><use href="#mark"/></g>
        <defs><path id="mark" d="M 70 70 L 80 80" stroke="#808080" onclick="alert(6)"/></defs>
    </svg>"##;
    let import = import_svg(svg, &Options::default()).unwrap();
    assert_eq!(import.parts.len(), 1);
    let artwork = import.parts[0].artwork.as_ref().unwrap();
    let all: String = artwork.elements.iter().map(|e| e.svg.as_str()).collect();
    assert_eq!(artwork.elements.len(), 4, "{all}");
    assert!(all.contains("xlink:href=\"data:image/png;base64,iVBORw0KGgo=\""));
    for unsafe_text in [
        "svg+xml",
        "alert",
        "script",
        "onload",
        "onclick",
        "onmouseover",
        "javascript",
        "example.invalid",
        "url(",
        "href=\"#",
    ] {
        assert!(!all.contains(unsafe_text), "{unsafe_text} in {all}");
    }
    // The used path keeps its own transform: translate(5 5) and the page flip.
    let used = &artwork.elements[3];
    assert!(used.svg.starts_with("<path d=\"M 70 70 L 80 80\""));
    assert_eq!(used.transform, [1.0, 0.0, 0.0, -1.0, 5.0, -5.0]);
    let report = &import.report;
    assert!(report.entries.iter().any(|e| matches!(
        e,
        ImportEntry::Artwork {
            kept: 4,
            left_out: 1,
            ..
        }
    )));
}

/// A library is a file people edit and share: loading one refuses artwork the
/// SVG reader would never write, and names the part.
#[test]
fn crafted_library_artwork_is_refused_on_load() {
    let library = import(&Options::default());
    let json = serde_json::to_value(&library).unwrap();
    let id = library.parts[0].id.clone();
    let xlink = "xmlns:xlink=\"http://www.w3.org/1999/xlink\"";
    let crafted = [
        ("<script>alert(1)</script>", "<script>"),
        ("<path d=\"M 0 0 L 1 1\" onload=\"alert(1)\"/>", "onload"),
        (
            "<path d=\"M 0 0 L 1 1\"/></g><script>alert(1)</script><g>",
            "well-formed",
        ),
        (
            &format!(
                "<image {xlink} x=\"0\" y=\"0\" width=\"1\" height=\"1\" xlink:href=\"https://example.invalid/a.png\"/>"
            ),
            "attribute href on <image>",
        ),
        (
            &format!(
                "<image {xlink} x=\"0\" y=\"0\" width=\"1\" height=\"1\" xlink:href=\"data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=\"/>"
            ),
            "attribute href on <image>",
        ),
        (
            "<foreignObject><div xmlns=\"http://www.w3.org/1999/xhtml\">x</div></foreignObject>",
            "<foreignObject>",
        ),
        (
            "<text x=\"1\" y=\"1\"><a href=\"javascript:alert(1)\">x</a></text>",
            "cannot hold <a>",
        ),
        (
            "<path d=\"M 0 0 L 1 1\" fill=\"url(https://example.invalid/p.svg#p)\"/>",
            "fill",
        ),
        ("<path d=\"M 0 0 L 1 1\" style=\"fill:red\"/>", "style"),
        (
            "<path d=\"M 0 0 L 1 1\"/><path d=\"M 1 1 L 2 2\"/>",
            "exactly one",
        ),
        ("<!-- note --><path d=\"M 0 0 L 1 1\"/>", "exactly one"),
        (
            "<path d=\"M 0 0 L 1 1\"><set attributeName=\"d\"/></path>",
            "cannot hold",
        ),
        ("<path d=\"javascript:alert(1)\"/>", "attribute d"),
        (
            "<path xmlns=\"http://example.invalid/ns\" d=\"M 0 0 L 1 1\"/>",
            "<path>",
        ),
    ];
    for (svg, reason) in crafted {
        let mut bad = json.clone();
        bad["parts"][0]["artwork"]["elements"][0]["svg"] = svg.into();
        let error = serde_json::from_value::<Library>(bad)
            .unwrap_err()
            .to_string();
        assert!(error.contains(&format!("part {id:?}")), "{svg}: {error}");
        assert!(error.contains("artwork element 1"), "{svg}: {error}");
        assert!(error.contains(reason), "{svg}: {error}");
    }
    for (color, reason) in [
        ("red\"/><script>alert(1)</script>", "contour colour 1"),
        ("#00ff0", "contour colour 1"),
    ] {
        let mut bad = json.clone();
        bad["parts"][0]["artwork"]["contour_colors"][0] = color.into();
        let error = serde_json::from_value::<Library>(bad)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains(&format!("part {id:?}")) && error.contains(reason),
            "{error}"
        );
    }
    // Text that only looks like markup is text, and is written escaped.
    let mut text = json.clone();
    text["parts"][0]["artwork"]["elements"][0]["svg"] =
        "<text x=\"1\" y=\"1\" fill=\"#0000FF\">&lt;/g&gt;&lt;script&gt;alert(1)&lt;/script&gt;</text>".into();
    text["parts"][0]["artwork"]["contour_colors"][0] = "#00FF00".into();
    let text: Library = serde_json::from_value(text).unwrap();
    let artwork = text.parts[0].artwork.as_ref().unwrap();
    assert_eq!(artwork.contour_colors[0], "#00ff00");
    let (request, layout) = job(&text);
    let svg = text
        .export_sheet(&request, &layout, "sheet-0", "svg", None)
        .unwrap();
    assert!(!svg.contains("<script") && !svg.contains("</g><"), "{svg}");
    assert!(svg.contains("&lt;/g&gt;&lt;script&gt;alert(1)&lt;/script&gt;</text>"));
    roxmltree::Document::parse(&svg).unwrap();
}

/// Artwork built in code skips the library load; the export checks it again
/// and refuses it, naming the part, rather than writing it out.
#[test]
fn exports_refuse_unsafe_artwork_built_in_code() {
    let mut library = import(&Options::default());
    let (request, layout) = job(&library);
    let id = library.parts[0].id.clone();
    for (svg, transform, color) in [
        (
            "<path d=\"M 0 0 L 1 1\"/></g><script>alert(1)</script><g>",
            0.0,
            "#00ff00",
        ),
        ("<path d=\"M 0 0 L 1 1\"/>", f64::NAN, "#00ff00"),
        (
            "<path d=\"M 0 0 L 1 1\"/>",
            0.0,
            "\"/><script>alert(1)</script>",
        ),
    ] {
        let artwork = library.parts[0].artwork.as_mut().unwrap();
        artwork.elements[0].svg = svg.into();
        artwork.elements[0].transform[4] = transform;
        artwork.contour_colors[0] = color.into();
        let error = library
            .export_sheet(&request, &layout, "sheet-0", "svg", None)
            .unwrap_err();
        let error = format!("{error:#}");
        assert!(error.contains(&format!("part {id:?}")), "{error}");
    }
}

/// Imported artwork is already in the form a library load writes, so saving
/// and loading a library changes nothing.
#[test]
fn imported_artwork_is_already_checked() {
    let library = import(&Options::default());
    let artwork = library.parts[0].artwork.as_ref().unwrap();
    assert_eq!(&artwork.checked().unwrap(), artwork);
    let json = serde_json::to_string(&library).unwrap();
    let reread: Library = serde_json::from_str(&json).unwrap();
    let reread = reread.parts[0].artwork.as_ref().unwrap();
    assert_eq!(reread.contour_colors, artwork.contour_colors);
    let svg = |a: &nestbolt_core::import::PartArtwork| -> Vec<String> {
        a.elements.iter().map(|e| e.svg.clone()).collect()
    };
    assert_eq!(svg(reread), svg(artwork));
}

/// An open path that almost returns to its start, within the Close gaps
/// limit, is an unfinished cut: it still fails the import even on a part,
/// rather than silently becoming artwork. A short score tick stays artwork.
#[test]
fn nearly_closed_cuts_on_a_part_still_fail() {
    let drawing = |inner: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="100mm" height="100mm" viewBox="0 0 100 100">
            <rect x="10" y="10" width="80" height="80" fill="none" stroke="#000000"/>
            {inner}
        </svg>"##
        )
    };
    let nearly_closed =
        drawing(r##"<path d="M 30 50 A 20 20 0 1 1 30 50.01" fill="none" stroke="#000000"/>"##);
    let error = Library::import(&[("cut.svg".into(), nearly_closed)], &Options::default())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("1 selected contour(s) remain open") && error.contains("enable Close gaps"),
        "{error}"
    );
    let closed = Library::import(
        &[(
            "cut.svg".into(),
            drawing(r##"<path d="M 30 50 A 20 20 0 1 1 30 50.01" fill="none" stroke="#000000"/>"##),
        )],
        &Options {
            close_gaps_mm: Some(0.02),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(closed.parts[0].hole_count(), 1);
    let tick = drawing(r##"<path d="M 50 50 L 50.5 50" fill="none" stroke="#000000"/>"##);
    let library = Library::import(&[("tick.svg".into(), tick)], &Options::default()).unwrap();
    assert_eq!(library.parts.len(), 1);
    assert_eq!(library.parts[0].artwork.as_ref().unwrap().elements.len(), 1);
}
