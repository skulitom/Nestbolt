//! Labels: each piece has its part's number or name on a layer of its own in the
//! SVG and DXF files, and everything else in them stays as it was.
use std::collections::BTreeMap;

use nestbolt_core::{
    curves::Affine,
    import::Options,
    project::{Library, Request, papers_note},
};
use nestbolt_validator::job::Layout;
use serde_json::{Value, json};

type Point = [f64; 2];

fn svg(shapes: &str) -> String {
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="900mm" height="300mm" viewBox="0 0 900 300"><g fill="none" stroke="#000000">{shapes}</g></svg>"##
    )
}

fn library(file: &str, shapes: &str) -> Library {
    Library::import(&[(file.into(), svg(shapes))], &Options::default()).unwrap()
}

/// A bracket with two bolt holes and a narrow engraved line across it, and a tag.
const SHOP: &str = r#"<path id="Bracket" d="M0 0H90V30H30V90H0Z"/><circle cx="15" cy="15" r="6"/><circle cx="70" cy="15" r="6"/>
    <rect id="Tag" x="120" y="0" width="60" height="14"/>"#;

fn request(labels: Value) -> Request {
    let mut request = json!({
        "parts": [{"id": "shop-1", "quantity": 3, "allow_mirror": true, "rotations": {"kind": "free"}},
            {"id": "shop-2", "quantity": 2, "allow_mirror": true, "rotations": {"kind": "free"}}],
        "sheets": [{"id": "stock", "width_mm": 400, "height_mm": 300}],
    });
    if !labels.is_null() {
        request["labels"] = labels;
    }
    serde_json::from_value(request).unwrap()
}

/// Copies of parts at (x, y), turned and perhaps mirrored first, on sheet-0.
fn layout(copies: &[(&str, u32, f64, f64, f64, bool)]) -> Layout {
    let placements: Vec<Value> = (copies.iter())
        .map(|(part, copy, x, y, degrees, mirrored)| {
            json!({"part_id": part, "copy_index": copy, "sheet_id": "sheet-0", "transform":
                {"translation": [x, y], "rotation_radians": degrees.to_radians(), "mirrored": mirrored}})
        })
        .collect();
    serde_json::from_value(json!({"version": 1, "units": "mm",
        "sheets": [{"id": "sheet-0", "stock_id": "stock"}], "placements": placements}))
    .unwrap()
}

fn shop_layout() -> Layout {
    layout(&[
        ("shop-1", 0, 5.0, 100.0, 0.0, false),
        ("shop-1", 1, 200.0, 100.0, 0.0, true),
        ("shop-1", 2, 300.0, 100.0, 37.0, false),
        ("shop-2", 0, 5.0, 280.0, 0.0, false),
        ("shop-2", 1, 150.0, 280.0, 180.0, true),
    ])
}

fn files(library: &Library, request: &Request, layout: &Layout) -> BTreeMap<String, String> {
    (library.export_files(request, layout, None, None).unwrap())
        .into_iter()
        .map(|f| (f.name, f.text))
        .collect()
}

/// The entities of a DXF file as they are written, with their layers.
fn entities(dxf: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = dxf.lines().collect();
    let start = lines.iter().position(|l| *l == "ENTITIES").unwrap() + 1;
    let end = start + lines[start..].iter().position(|l| *l == "ENDSEC").unwrap();
    let mut found: Vec<(String, String)> = vec![];
    for [code, value] in lines[start..end].as_chunks::<2>().0 {
        if code.trim() == "0" {
            found.push(Default::default());
        }
        let Some(entity) = found.last_mut() else {
            continue;
        };
        if code.trim() == "8" {
            entity.0 = (*value).to_owned();
        }
        entity.1 += &format!("{code}\n{value}\n");
    }
    found
}

/// The strokes of every label in an SVG file, by the element's id. Y points down.
fn strokes(svg: &str) -> BTreeMap<String, Vec<Vec<Point>>> {
    let document = roxmltree::Document::parse(svg).unwrap();
    let layer = (document.descendants())
        .find(|n| n.attribute("id") == Some("LABEL"))
        .expect("a LABEL layer");
    let mut found = BTreeMap::<String, Vec<Vec<Point>>>::new();
    for path in layer.children().filter(|n| n.is_element()) {
        assert_eq!(path.tag_name().name(), "path");
        found.insert(
            path.attribute("id").unwrap().into(),
            polylines(path.attribute("d").unwrap()),
        );
    }
    found
}

/// Points along path data, close enough to measure by.
fn polylines(d: &str) -> Vec<Vec<Point>> {
    use svgtypes::SimplePathSegment as Step;
    let mut lines: Vec<Vec<Point>> = vec![];
    for step in svgtypes::SimplifyingPathParser::from(d) {
        let step = step.unwrap();
        if let Step::MoveTo { x, y } = step {
            lines.push(vec![[x, y]]);
            continue;
        }
        let line = lines.last_mut().unwrap();
        let from = *line.last().unwrap();
        let curve = match step {
            Step::LineTo { x, y } => [from, from, [x, y], [x, y]],
            Step::CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => [from, [x1, y1], [x2, y2], [x, y]],
            other => panic!("{other:?} in {d}"),
        };
        line.extend((1..=16).map(|i| {
            let (t, u) = (f64::from(i) / 16.0, 1.0 - f64::from(i) / 16.0);
            let weights = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            [0, 1].map(|k| (0..4).map(|i| weights[i] * curve[i][k]).sum())
        }));
    }
    lines
}

fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ap = [p[0] - a[0], p[1] - a[1]];
    let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-12))
        .clamp(0.0, 1.0);
    (ap[0] - t * ab[0]).hypot(ap[1] - t * ab[1])
}

fn edges(ring: &[Point]) -> impl Iterator<Item = (Point, Point)> {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]))
}

fn inside(p: Point, ring: &[Point]) -> bool {
    edges(ring)
        .filter(|(a, b)| (a[1] > p[1]) != (b[1] > p[1]))
        .filter(|(a, b)| p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0])
        .count()
        % 2
        == 1
}

/// How far a label's strokes stay from the edges and holes of its piece. They must
/// lie on its material.
fn air(library: &Library, layout: &Layout, height: f64, svg: &str) -> f64 {
    let labels = strokes(svg);
    let mut least = f64::INFINITY;
    for p in &layout.placements {
        let part = library.parts.iter().find(|q| q.id == p.part_id).unwrap();
        let place = Affine::placement(&p.transform);
        let to_file = |p: &Point| {
            let q = place.apply(*p);
            [q[0], height - q[1]]
        };
        let rings: Vec<Vec<Point>> = std::iter::once(&part.polygon.outer)
            .chain(&part.polygon.holes)
            .map(|r| r.iter().map(to_file).collect())
            .collect();
        for q in labels[&format!("{}#{}-label", p.part_id, p.copy_index)].concat() {
            let within = rings.iter().filter(|r| inside(q, r)).count() == 1;
            assert!(within, "{} {}: {q:?}", p.part_id, p.copy_index);
            for (a, b) in rings.iter().flat_map(|r| edges(r)) {
                least = least.min(to_segment(q, a, b));
            }
        }
    }
    least
}

#[test]
fn labels_get_a_layer_and_all_other_lines_stay_as_they_were() {
    let library = library("shop.svg", SHOP);
    let layout = shop_layout();
    let plain = files(&library, &request(Value::Null), &layout);
    for text in ["number", "name"] {
        let labelled = files(&library, &request(json!({"text": text})), &layout);
        assert!(plain.keys().eq(labelled.keys()));
        // The SVG is the old one with one group more, before the cuts.
        let svg = &labelled["sheet-0.svg"];
        let from = svg.find("<g id=\"LABEL\"").unwrap();
        let to = from + svg[from..].find("</g>\n").unwrap() + 5;
        assert_eq!(svg[..from].to_owned() + &svg[to..], plain["sheet-0.svg"]);
        assert!(svg[to..].contains("<g id=\"CUT\""));
        assert_eq!(strokes(svg).len(), layout.placements.len());
        // The DXF has every entity that it had, byte for byte and in the same order.
        let before = entities(&plain["sheet-0.dxf"]);
        let after = entities(&labelled["sheet-0.dxf"]);
        assert!(before.iter().all(|(layer, _)| layer == "CUT"));
        let (label, rest): (Vec<_>, Vec<_>) =
            (after.iter().cloned()).partition(|(layer, _)| layer == "LABEL");
        assert_eq!(rest, before);
        assert!(!label.is_empty() && after.starts_with(&label));
    }
}

#[test]
fn a_label_lies_on_its_own_piece_clear_of_edges_and_holes() {
    let library = library("shop.svg", SHOP);
    let layout = shop_layout();
    for (labels, high) in [
        (json!({}), 5.0),
        (json!({"text": "name"}), 5.0),
        (json!({"text": "name", "height_mm": 12}), 12.0),
    ] {
        let request = request(labels);
        let svg = &files(&library, &request, &layout)["sheet-0.svg"];
        let found = library.labels(&request).unwrap().unwrap();
        assert_eq!(found.labels.len(), 2);
        assert!(found.labels.iter().all(|l| l.height_mm <= high));
        // The tag has no room for 12 mm; its label shrinks, and keeps its air.
        let least = found
            .labels
            .iter()
            .map(|l| l.height_mm)
            .fold(high, f64::min);
        assert_eq!(least < high, high > 10.0);
        let air = air(&library, &layout, 300.0, svg);
        assert!(air > 0.3 * least, "{air} mm around letters of {least} mm");
    }
}

#[test]
fn a_label_reads_the_right_way_round_on_every_copy() {
    let library = library("shop.svg", SHOP);
    let layout = shop_layout();
    let request = request(json!({"text": "name"}));
    let labels = strokes(&files(&library, &request, &layout)["sheet-0.svg"]);
    // The signed area between the starts of three strokes does not change with where
    // a text lies or how it is turned, only with its mirror image.
    let hand = |id: &str| {
        let start = |i: usize| labels[id][i * labels[id].len() / 3][0];
        let [a, b, c] = [start(0), start(1), start(2)];
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    for part in ["shop-1", "shop-2"] {
        let first = hand(&format!("{part}#0-label"));
        assert!(first.abs() > 1.0);
        for p in layout.placements.iter().filter(|p| p.part_id == part) {
            let copy = hand(&format!("{part}#{}-label", p.copy_index));
            assert!(
                (copy - first).abs() < 0.01,
                "{part} {}: {copy}, not {first}",
                p.copy_index
            );
        }
    }
}

#[test]
fn a_label_stays_off_the_engraving() {
    let drawing = svg(
        r##"<rect id="Plate" width="80" height="40"/><path stroke="#0000ff" d="M5 20H75M5 10H75"/><circle stroke="#0000ff" cx="20" cy="30" r="6"/>"##,
    );
    let options = Options {
        engrave_layers: Some(vec!["#0000ff".into()]),
        ..Options::default()
    };
    let library = Library::import(&[("plate.svg".into(), drawing)], &options).unwrap();
    let request: Request = serde_json::from_value(json!({"labels": {},
        "parts": [{"id": "plate-1"}], "sheets": [{"id": "stock", "width_mm": 100, "height_mm": 60}]}))
    .unwrap();
    let layout = layout(&[("plate-1", 0, 5.0, 50.0, 0.0, false)]);
    let files = files(&library, &request, &layout);
    let svg = &files["sheet-0.svg"];
    // Labels come before the cuts, in a colour of their own.
    let at = |text: &str| svg.find(text).unwrap();
    assert!(at("id=\"LABEL\"") < at("id=\"CUT\""));
    let found = library.labels(&request).unwrap().unwrap();
    assert!(svg.contains(&format!("stroke=\"{}\"", found.color)));
    assert_ne!(found.color, "#0000ff");
    let label = strokes(svg).remove("plate-1#0-label").unwrap().concat();
    // The plate's top left corner is at (5, 10 mm) in the file.
    let lines: [(Point, Point); 2] = [([5.0, 20.0], [75.0, 20.0]), ([5.0, 10.0], [75.0, 10.0])];
    for p in label.iter().map(|p| [p[0] - 5.0, p[1] - 10.0]) {
        for (a, b) in lines {
            assert!(to_segment(p, a, b) > 1.0, "{p:?} is on a line");
        }
        assert!(
            (p[0] - 20.0).hypot(p[1] - 30.0) > 7.0,
            "{p:?} is on the circle"
        );
    }
    let layers: Vec<String> = (entities(&files["sheet-0.dxf"]).into_iter())
        .map(|(layer, _)| layer)
        .collect();
    let first = |layer: &str| layers.iter().position(|l| l == layer).unwrap();
    assert!(first("ENGRAVE-WAS-0000FF") < first("LABEL") && first("LABEL") < first("CUT"));
}

#[test]
fn a_drawing_keeps_a_layer_label_of_its_own() {
    let text = "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nCUT\n90\n4\n70\n1\n10\n0\n20\n0\n10\n80\n20\n0\n\
        10\n80\n20\n40\n10\n0\n20\n40\n0\nLINE\n8\nLabel\n10\n5\n20\n35\n11\n75\n21\n35\n0\nENDSEC\n0\nEOF\n";
    let options = Options {
        engrave_layers: Some(vec!["Label".into()]),
        ..Default::default()
    };
    let library = Library::import(&[("plate.dxf".into(), text.into())], &options).unwrap();
    let request: Request = serde_json::from_value(json!({"labels": {},
        "parts": [{"id": "plate-1"}], "sheets": [{"id": "stock", "width_mm": 100, "height_mm": 60}]}))
    .unwrap();
    let layout = layout(&[("plate-1", 0, 5.0, 5.0, 0.0, false)]);
    let report = library.label_report(&request, &layout).unwrap().unwrap();
    assert_eq!(report.layer, "LABEL-2");
    let files = files(&library, &request, &layout);
    let on = |layer: &str| {
        let found = entities(&files["sheet-0.dxf"]);
        found.iter().filter(|(l, _)| l == layer).count()
    };
    assert_eq!(on("Label"), 1);
    assert!(on("LABEL-2") > 0 && on("LABEL") == 0);
    assert!(files["sheet-0.svg"].contains("id=\"LABEL-2\""));
}

#[test]
fn a_part_without_room_for_its_label_is_named() {
    let library = library(
        "kit.svg",
        r#"<rect id="Side panel of the cabinet" width="40" height="30"/><rect id="Side panel of the drawer" x="50" width="12" height="12"/><circle id="Pin" cx="100" cy="10" r="1.5"/>"#,
    );
    let ask = |labels: Value| -> Request {
        serde_json::from_value(json!({"labels": labels,
            "parts": [{"id": "kit-1", "quantity": 2}, {"id": "kit-2"}, {"id": "kit-3", "quantity": 2}],
            "sheets": [{"id": "stock", "width_mm": 200, "height_mm": 100}]}))
        .unwrap()
    };
    let layout = layout(&[
        ("kit-1", 0, 5.0, 50.0, 0.0, false),
        ("kit-1", 1, 50.0, 50.0, 0.0, false),
        ("kit-2", 0, 60.0, 50.0, 0.0, false),
        ("kit-3", 0, 20.0, 40.0, 0.0, false),
        ("kit-3", 1, 30.0, 40.0, 0.0, false),
    ]);
    let request = ask(json!({"text": "name"}));
    let report = library.label_report(&request, &layout).unwrap().unwrap();
    assert_eq!(report.copies, 3);
    let named = |parts: &[nestbolt_core::project::PartName]| -> Vec<(u32, String)> {
        parts.iter().map(|p| (p.number, p.name.clone())).collect()
    };
    assert_eq!(
        named(&report.numbered),
        [(2, "Side panel of the drawer".into())]
    );
    assert_eq!(named(&report.without), [(3, "Pin".into())]);
    let note = papers_note(&library, &request, &layout, Some(&report));
    for words in [
        "Print job-sheet.html",
        "3 pieces have a label on layer LABEL",
        "2 Side panel of the drawer",
        "No room for a label: 3 Pin.",
    ] {
        assert!(note.contains(words), "{words:?} is not in {note:?}");
    }
    let svg = &files(&library, &request, &layout)["sheet-0.svg"];
    let labels: Vec<String> = strokes(svg).into_keys().collect();
    assert_eq!(labels, ["kit-1#0-label", "kit-1#1-label", "kit-2#0-label"]);
    // It is not a reason to refuse a job, and a wrong height is told at once.
    let numbers = library
        .label_report(&ask(json!({})), &layout)
        .unwrap()
        .unwrap();
    assert!(numbers.numbered.is_empty() && numbers.without.len() == 1);
    let refused = library.labels(&ask(json!({"height_mm": 0}))).unwrap_err();
    assert!(refused.to_string().contains("1 to 100 mm"), "{refused}");
}

#[test]
fn a_name_in_letters_that_labels_lack_becomes_the_number_and_is_told() {
    let library = library("shop.svg", SHOP);
    let mut request = request(json!({"text": "name"}));
    request.parts[0].name = Some("Кронштейн".into());
    request.parts[1].name = Some("Tür ™".into());
    let layout = shop_layout();
    let found = library.labels(&request).unwrap().unwrap();
    let texts: Vec<&str> = found.labels.iter().map(|l| l.text.as_str()).collect();
    assert_eq!(texts, ["1", "Tür"]);
    let note = library
        .label_report(&request, &layout)
        .unwrap()
        .unwrap()
        .note();
    assert!(
        note.contains("letters that labels lack: 1 Кронштейн."),
        "{note}"
    );
    assert_eq!(
        strokes(&files(&library, &request, &layout)["sheet-0.svg"]).len(),
        5
    );
}

#[test]
fn a_lightburn_project_has_no_labels_and_says_so() {
    let project = include_str!("../../../web/public/examples/desk-kit.lbrn2");
    let library = Library::import(
        &[("desk-kit.lbrn2".into(), project.into())],
        &Options::default(),
    )
    .unwrap();
    let ask = |labels: Value| -> Request {
        serde_json::from_value(
            json!({"parts": [{"id": library.parts[0].id}], "labels": labels,
            "sheets": [{"id": "stock", "width_mm": 1000, "height_mm": 1000}]}),
        )
        .unwrap()
    };
    let [x0, y0, ..] = library.parts[0].bounds_mm;
    let mut layout = layout(&[(&library.parts[0].id, 0, 10.0 - x0, 10.0 - y0, 0.0, false)]);
    let (plain, labelled) = (ask(Value::Null), ask(json!({"text": "number"})));
    assert_eq!(
        files(&library, &plain, &layout),
        files(&library, &labelled, &layout)
    );
    let report = library.label_report(&labelled, &layout).unwrap();
    assert!(report.is_none());
    let told = papers_note(&library, &labelled, &layout, None);
    assert!(told.contains("There are no labels in the files"), "{told}");
    assert!(!papers_note(&library, &plain, &layout, None).contains("labels"));
    // Without a piece there is nothing to tell apart.
    layout.placements.clear();
    assert_eq!(papers_note(&library, &labelled, &layout, None), "");
}

#[test]
fn a_label_is_found_on_an_outline_of_thousands_of_points() {
    let gear: String = (0..6000)
        .map(|i| {
            let at = std::f64::consts::TAU * f64::from(i) / 6000.0;
            let r = 80.0 + if i % 20 < 10 { 0.0 } else { 4.0 };
            format!("L{:.4} {:.4}", 100.0 + r * at.cos(), 100.0 + r * at.sin())
        })
        .collect();
    let library = library(
        "gear.svg",
        &format!(
            r#"<path id="Gear" d="M{}Z"/><circle cx="100" cy="100" r="60"/>"#,
            &gear[1..]
        ),
    );
    assert!(library.parts[0].polygon.outer.len() > 5000);
    let request: Request =
        serde_json::from_value(json!({"labels": {"text": "name", "height_mm": 9},
        "sheets": [{"id": "stock", "width_mm": 200, "height_mm": 200}]}))
        .unwrap();
    let layout = layout(&[("gear-1", 0, 0.0, 200.0, 0.0, false)]);
    let label = &library.labels(&request).unwrap().unwrap().labels[0];
    assert_eq!((label.text.as_str(), label.height_mm), ("gear", 9.0));
    let svg = &files(&library, &request, &layout)["sheet-0.svg"];
    assert!(air(&library, &layout, 200.0, svg) > 2.0);
}

#[test]
fn a_request_without_labels_is_saved_as_before() {
    let saved = serde_json::to_value(request(Value::Null)).unwrap();
    assert!(saved.get("labels").is_none());
    assert!(saved["parts"][0].get("name").is_none());
}
