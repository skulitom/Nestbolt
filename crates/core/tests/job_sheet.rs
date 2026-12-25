//! The job sheet and the table of parts: which piece is which, on paper.
use std::collections::BTreeMap;

use nestbolt_core::{
    curves::Affine,
    import::Options,
    project::{Failure, FailureCode, JobSheetOptions, LengthUnit, Library, PaperOptions, Request},
};
use nestbolt_validator::job::Layout;
use serde_json::{Value, json};

type Point = [f64; 2];

fn import(files: &[(&str, &str)], options: &Options) -> Library {
    let files: Vec<_> = (files.iter())
        .map(|(name, shapes)| {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="3000mm" height="900mm" viewBox="0 0 3000 900"><g fill="none" stroke="#000000">{shapes}</g></svg>"##
            );
            ((*name).to_owned(), svg)
        })
        .collect();
    Library::import(&files, options).unwrap()
}

fn library(shapes: &str) -> Library {
    import(&[("kit.svg", shapes)], &Options::default())
}

fn request(value: Value) -> Request {
    serde_json::from_value(value).unwrap()
}

/// Copies with the bottom left corner of their part's box at (x, y), by the number of
/// their sheet.
fn layout(library: &Library, copies: &[(&str, usize, f64, f64)]) -> Layout {
    let mut next = BTreeMap::<&str, u32>::new();
    let placements: Vec<Value> = (copies.iter())
        .map(|(part, sheet, x, y)| {
            let part = library.parts.iter().find(|p| p.id == *part).unwrap();
            let [x0, y0, ..] = part.bounds_mm;
            let copy = next.entry(&part.id).or_default();
            *copy += 1;
            json!({"part_id": part.id, "copy_index": *copy - 1, "sheet_id": format!("sheet-{}", sheet - 1),
                "transform": {"translation": [x - x0, y - y0], "rotation_radians": 0, "mirrored": false}})
        })
        .collect();
    let last = copies.iter().map(|c| c.1).max().unwrap();
    let sheets: Vec<Value> = (0..last)
        .map(|i| json!({"id": format!("sheet-{i}"), "stock_id": "stock"}))
        .collect();
    serde_json::from_value(
        json!({"version": 1, "units": "mm", "sheets": sheets, "placements": placements}),
    )
    .unwrap()
}

fn page(library: &Library, request: &Request, layout: &Layout) -> String {
    library
        .job_sheet(request, layout, &JobSheetOptions::default())
        .unwrap()
}

/// The drawings of the sheets.
fn maps(html: &str) -> Vec<&str> {
    (html.match_indices("<svg class=\"map\""))
        .map(|(at, _)| &html[at..at + html[at..].find("</svg>").unwrap() + 6])
        .collect()
}

/// The words of a page as a person reads them.
fn words(html: &str) -> String {
    let body = &html[html.find("</defs>").unwrap()..];
    let mut out = String::new();
    let mut tag = false;
    for c in body.chars() {
        match c {
            '<' => (tag = true, out.push(' ')).0,
            '>' => tag = false,
            c if !tag => out.push(c),
            _ => (),
        }
    }
    let out = out.replace("&quot;", "\"").replace("&#39;", "'");
    let out = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Check that every piece on a sheet has its own number, on it or at the end of a line
/// from it, and give the height of the smallest. `missed` pieces have none.
fn numbered(
    library: &Library,
    request: &Request,
    layout: &Layout,
    sheet: usize,
    missed: usize,
) -> f64 {
    let html = page(library, request, layout);
    let map = maps(&html)[sheet - 1];
    let map = roxmltree::Document::parse(map).unwrap();
    let number = |n: &roxmltree::Node, key: &str| n.attribute(key).unwrap().parse::<f64>().unwrap();
    let matrix = (map.descendants())
        .find(|n| n.attribute("class") == Some("piece"))
        .and_then(|n| n.attribute("transform"))
        .unwrap();
    let matrix: Vec<f64> = (matrix[7..matrix.len() - 1].split(' '))
        .map(|v| v.parse().unwrap())
        .collect();
    let on_sheet = |p: Point| {
        [
            (p[0] - matrix[4]) / matrix[0],
            (p[1] - matrix[5]) / matrix[3],
        ]
    };
    let names = library.names(request);
    // The boxes of the pieces, by the number of their part.
    let mut boxes: Vec<(u32, [f64; 4])> = (layout.placements.iter())
        .filter(|p| p.sheet_id == format!("sheet-{}", sheet - 1))
        .map(|p| {
            let part = library.parts.iter().find(|q| q.id == p.part_id).unwrap();
            let [x0, y0, x1, y1] = part.bounds_mm;
            let at = Affine::placement(&p.transform);
            let ([a, b], [c, d]) = (at.apply([x0, y0]), at.apply([x1, y1]));
            let number = names.iter().find(|n| n.id == p.part_id).unwrap().number;
            (number, [a.min(c), b.min(d), a.max(c), b.max(d)])
        })
        .collect();
    // Lines from a piece to a number beside it.
    let mut lines: Vec<(Point, Point)> = vec![];
    for n in map.descendants().filter(|n| n.has_tag_name("circle")) {
        let from = [number(&n, "cx"), number(&n, "cy")];
        let line = n.prev_sibling_element().unwrap().attribute("d").unwrap();
        let end = line.rsplit_once('L').unwrap().1.split_once(' ').unwrap();
        lines.push((from, [end.0.parse().unwrap(), end.1.parse().unwrap()]));
    }
    let mut smallest = f64::INFINITY;
    for text in map
        .descendants()
        .filter(|n| n.attribute("class") == Some("n"))
    {
        let size = number(&text, "font-size");
        let turned = text.attribute("transform").map(|t| {
            let [_, x, y] = t["rotate(".len()..t.len() - 1]
                .split(' ')
                .collect::<Vec<_>>()[..]
            else {
                panic!("{t}");
            };
            [x.parse().unwrap(), y.parse().unwrap()]
        });
        let middle = turned.unwrap_or([number(&text, "x"), number(&text, "y") - 0.358 * size]);
        let wanted: u32 = text.text().unwrap().parse().unwrap();
        let of = |p: Point, boxes: &[(u32, [f64; 4])]| {
            let [x, y] = on_sheet(p);
            let within = |b: &[f64; 4]| {
                b[0] - 1e-6 <= x && x <= b[2] + 1e-6 && b[1] - 1e-6 <= y && y <= b[3] + 1e-6
            };
            // Of pieces in the holes of others, the smallest is meant.
            (boxes.iter().enumerate())
                .filter(|(_, b)| b.0 == wanted && within(&b.1))
                .min_by(|a, b| {
                    let area = |b: &[f64; 4]| (b[2] - b[0]) * (b[3] - b[1]);
                    area(&a.1.1).total_cmp(&area(&b.1.1))
                })
                .map(|(i, _)| i)
        };
        let led = (lines.iter()).position(|(_, end)| {
            (end[0] - middle[0]).hypot(end[1] - middle[1])
                < size * (0.6 + 0.3 * wanted.to_string().len() as f64)
        });
        let piece = of(middle, &boxes).or_else(|| of(lines.swap_remove(led?).0, &boxes));
        boxes.swap_remove(
            piece.unwrap_or_else(|| panic!("{wanted} at {middle:?} is on no piece of its own")),
        );
        smallest = smallest.min(size * 0.716);
    }
    assert_eq!(boxes.len(), missed, "without a number: {boxes:?}");
    let told = words(&html);
    assert_eq!(
        told.contains("Too small for a number here"),
        missed > 0,
        "{told}"
    );
    smallest
}

const SHELF: &str = r#"<rect id="Side" width="600" height="300"/><rect id="Shelf" x="700" width="550" height="280"/><rect id="Back" x="1300" width="600" height="550"/>"#;

fn shelf(more: Value) -> Request {
    let mut value = json!({"name": "Kitchen", "sheets": [{"id": "stock", "width_mm": 1250, "height_mm": 700}],
        "parts": [{"id": "kit-1", "quantity": 2}, {"id": "kit-2", "quantity": 3}]});
    value
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    request(value)
}

fn shelf_layout(library: &Library) -> Layout {
    let copies = [
        ("kit-1", 1, 5.0, 5.0),
        ("kit-1", 1, 5.0, 315.0),
        ("kit-2", 1, 615.0, 5.0),
        ("kit-2", 1, 615.0, 315.0),
        ("kit-2", 2, 5.0, 5.0),
    ];
    layout(library, &copies)
}

#[test]
fn the_first_page_says_what_to_fetch_and_where_each_part_is() {
    let library = library(SHELF);
    let html = page(&library, &shelf(json!({})), &shelf_layout(&library));
    let words = words(&html);
    for text in [
        "Job sheet Kitchen 5 pieces on 2 sheets",
        "2 1250 × 700 mm stock Sheets 1 and 2",
        "1 Side 600 × 300 2 Sheet 1",
        "2 Shelf 550 × 280 3 Sheet 1: 2 Sheet 2: 1",
        "In the drawings, but not in this job: Back.",
        "Sheet 1 of 2 Kitchen 1250 × 700 mm · 4 pieces",
        "1 Side × 2 2 Shelf × 2",
        "Sheet 2 of 2 Kitchen 1250 × 700 mm · 1 piece",
        "Leftover 1250 × 415 mm",
    ] {
        assert!(words.contains(text), "{text:?} is not in {words:?}");
    }
    assert_eq!(maps(&html).len(), 2);
}

#[test]
fn a_job_sheet_needs_nothing_else_and_is_the_same_each_time() {
    let library = library(SHELF);
    let request = shelf(
        json!({"name": "<script>alert(1)</script> \"Küche\" & 'Bad'", "parts": [
        {"id": "kit-1", "quantity": 2, "name": "</style><img src=x onerror=alert(1)>"},
        {"id": "kit-2", "quantity": 3, "name": "a\"b'c&amp;<b>"}]}),
    );
    let layout = shelf_layout(&library);
    let options = JobSheetOptions {
        files: [("sheet-0".into(), vec!["<i>.svg".into(), "b.dxf".into()])].into(),
        ..Default::default()
    };
    let html = library.job_sheet(&request, &layout, &options).unwrap();
    assert_eq!(
        html,
        library.job_sheet(&request, &layout, &options).unwrap()
    );
    // What people write stays text, and nothing is fetched from anywhere.
    let mut tags = html
        .split('<')
        .skip(1)
        .map(|t| t.split('>').next().unwrap());
    let known = |tag: &str| {
        let name = tag
            .trim_start_matches('/')
            .split([' ', '\n'])
            .next()
            .unwrap();
        let names = "!DOCTYPE html head meta title style body svg defs pattern path use g circle text \
                     section div p h1 h2 small strong b i ul li span table thead tbody tr th td br";
        names.split_whitespace().any(|n| n == name)
            && ![" src", " on", " action", "://"]
                .iter()
                .any(|a| tag.contains(a))
            && (tag.split(" href=").skip(1)).all(|h| h.starts_with("\"#p"))
    };
    assert_eq!(tags.find(|t| !known(t)), None);
    let style = &html[html.find("<style>").unwrap()..html.find("</style>").unwrap()];
    let own = style.split("url(").skip(1).all(|u| u.starts_with('#'));
    assert!(own && !style.contains("@import"));
    let words = words(&html);
    for text in [
        "<script>alert(1)</script> \"Küche\" & 'Bad'",
        "1 </style><img src=x onerror=alert(1)>",
        "a\"b'c&amp;<b>",
        "File: <i>.svg or b.dxf",
    ] {
        assert!(words.contains(text), "{text:?} is not in {words:?}");
    }
    for map in maps(&html) {
        roxmltree::Document::parse(map).unwrap();
    }
}

#[test]
fn a_job_sheet_in_inches_has_every_size_in_inches() {
    let library = library(SHELF);
    let options = JobSheetOptions {
        unit: LengthUnit::In,
        ..Default::default()
    };
    let html = (library.job_sheet(&shelf(json!({})), &shelf_layout(&library), &options)).unwrap();
    let words = words(&html);
    assert!(words.contains("Size, in") && words.contains("49.213 × 27.559 in"));
    assert!(words.contains("1 Side 23.622 × 11.811 2"));
    assert!(!words.contains(" mm"), "{words}");
}

#[test]
fn two_hundred_small_pieces_each_have_their_number() {
    let library = library(
        r#"<rect id="Tag" width="24" height="14"/><circle id="Disc" cx="50" cy="8" r="7"/><path id="Wedge" d="M80 0H104L80 9Z"/>"#,
    );
    let copies: Vec<_> = (0..204)
        .map(|i| {
            let part = ["kit-1", "kit-2", "kit-3"][i % 3];
            (
                part,
                1,
                2.0 + 28.0 * (i % 20) as f64,
                2.0 + 18.0 * (i / 20) as f64,
            )
        })
        .collect();
    let request = request(
        json!({"sheets": [{"id": "stock", "width_mm": 600, "height_mm": 400}],
        "parts": [{"id": "kit-1", "quantity": 68}, {"id": "kit-2", "quantity": 68}, {"id": "kit-3", "quantity": 68}]}),
    );
    let smallest = numbered(&library, &request, &layout(&library, &copies), 1, 0);
    assert!(smallest >= 1.5, "{smallest} mm");
}

#[test]
fn long_thin_pieces_and_pieces_in_the_holes_of_others_have_their_numbers() {
    let library = library(
        r#"<rect id="Lath" width="1200" height="12"/><path id="Frame" d="M0 100H400V400H0Z M20 120V380H380V120Z" fill-rule="evenodd"/>
        <circle id="Ring" cx="700" cy="250" r="100"/><circle cx="700" cy="250" r="94"/><circle id="Disc" cx="900" cy="250" r="50"/>"#,
    );
    let request = request(
        json!({"sheets": [{"id": "stock", "width_mm": 1250, "height_mm": 700}],
        "parts": [{"id": "kit-1", "quantity": 4}, {"id": "kit-2", "quantity": 2}, {"id": "kit-3", "quantity": 2}, {"id": "kit-4", "quantity": 2}]}),
    );
    let copies = [
        ("kit-1", 1, 5.0, 5.0),
        ("kit-1", 1, 5.0, 18.0),
        ("kit-1", 1, 5.0, 31.0),
        ("kit-1", 1, 5.0, 60.0),
        // A ring in one frame, and a disc in that ring.
        ("kit-2", 1, 5.0, 100.0),
        ("kit-3", 1, 100.0, 150.0),
        ("kit-4", 1, 140.0, 190.0),
        ("kit-2", 1, 500.0, 100.0),
        ("kit-3", 1, 950.0, 100.0),
        ("kit-4", 1, 550.0, 150.0),
    ];
    let smallest = numbered(&library, &request, &layout(&library, &copies), 1, 0);
    assert!(smallest >= 1.2, "{smallest} mm");
}

#[test]
fn open_lines_of_a_lightburn_project_have_their_numbers_beside_them() {
    // Three of its four parts are lines, 0.01 mm wide.
    let project = include_str!("fixtures/open-lines.lbrn2");
    let library = Library::import(
        &[("open-lines.lbrn2".into(), project.into())],
        &Options::default(),
    )
    .unwrap();
    let ids: Vec<&str> = library.parts.iter().map(|p| p.id.as_str()).collect();
    let copies = [5.0, 15.0, 45.0, 60.0];
    let copies: Vec<_> = (0..4).map(|i| (ids[i], 1, copies[i], 5.0)).collect();
    let request = request(json!({"sheets": [{"id": "stock", "width_mm": 100, "height_mm": 80}]}));
    numbered(&library, &request, &layout(&library, &copies), 1, 0);
}

#[test]
fn pieces_too_small_for_a_number_are_counted_under_the_drawing() {
    let library = library(r#"<rect id="Pin" width="6" height="2"/>"#);
    // A field of pins with no free paper near its middle.
    let copies: Vec<_> = (0..180 * 50)
        .map(|i| {
            let (x, y) = (f64::from(i % 180), f64::from(i / 180));
            ("kit-1", 1, 2.0 + 7.0 * x, 2.0 + 3.0 * y)
        })
        .collect();
    let request = request(
        json!({"sheets": [{"id": "stock", "width_mm": 1280, "height_mm": 700}],
        "parts": [{"id": "kit-1", "quantity": copies.len()}]}),
    );
    let html = page(&library, &request, &layout(&library, &copies));
    let words = words(&html);
    let map = maps(&html)[0];
    let shown = map.matches("class=\"n\"").count();
    let missed = copies.len() - shown;
    assert!(missed > 0);
    let told = format!("Too small for a number here: {missed} × 1 kit.");
    assert!(
        words.contains(&told),
        "{told:?} is not in {:?}",
        &words[words.len() - 400..]
    );
}

#[test]
fn defects_leftovers_and_sheets_already_cut_are_marked() {
    let library = library(SHELF);
    let mut layout = shelf_layout(&library);
    let kept = json!({"version": 1, "units": "mm",
        "sheets": [layout.sheets[0]], "placements": layout.placements[..4]});
    let request = shelf(json!({"keep": kept, "cut_sheets": ["sheet-0"],
        "sheets": [{"id": "stock", "width_mm": 1250, "height_mm": 700,
            "defects_mm": [{"outer": [[700, 350], [790, 350], [790, 400], [700, 400]]}]}]}));
    // The defect lies on a piece of the first sheet.
    layout.placements[3].transform.translation[0] += 1000.0;
    assert!(
        library
            .job_sheet(&request, &layout, &Default::default())
            .is_err()
    );

    let request = shelf(json!({"keep": kept, "cut_sheets": ["sheet-0"]}));
    let layout = shelf_layout(&library);
    let (files, [html, _]) = library
        .export_with_papers(&request, &layout, None, None, PaperOptions::default())
        .unwrap();
    let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["sheet-1.svg", "sheet-1.dxf"]);
    let words = words(&html.text);
    for text in [
        "1 1250 × 700 mm stock Sheet 2",
        "Sheet 1 is already cut.",
        "Sheet 1 of 2 Already cut",
        "1 piece File: sheet-1.svg or sheet-1.dxf",
    ] {
        assert!(words.contains(text), "{text:?} is not in {words:?}");
    }
    assert!(!words.contains("sheet-0.svg"), "{words}");

    let damaged = shelf(json!({"parts": [{"id": "kit-2"}],
        "sheets": [{"id": "oak board", "width_mm": 1250, "height_mm": 700,
            "defects_mm": [{"outer": [[700, 350], [790, 350], [790, 400], [700, 400]]}]}]}));
    let mut one = crate::layout(&library, &[("kit-2", 1, 5.0, 5.0)]);
    one.sheets[0].stock_id = "oak board".into();
    let html = page(&library, &damaged, &one);
    let words = crate::words(&html);
    for text in [
        "oak board, 1 defect",
        "Defect 90 × 50 mm",
        "Hatched: defects. Dashed: what is left over",
    ] {
        assert!(words.contains(text), "{text:?} is not in {words:?}");
    }
}

#[test]
fn what_to_know_before_cutting_is_on_the_first_page() {
    let options = Options {
        engrave_layers: Some(vec!["#0000ff".into()]),
        ..Default::default()
    };
    let file = |unit: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="400{unit}" height="100{unit}" viewBox="0 0 400 100"><g fill="none" stroke="#000000"><rect id="Plate" width="80" height="60"/><path stroke="#0000ff" d="M10 10H50"/><rect id="Pin" x="100" width="2" height="2"/></g></svg>"##
        )
    };
    let library = Library::import(&[("kit.svg".into(), file(""))], &options).unwrap();
    let request = request(
        json!({"labels": {}, "sheets": [{"id": "stock", "width_mm": 200, "height_mm": 100}],
        "parts": [{"id": "kit-1"}, {"id": "kit-2"}]}),
    );
    let words = words(&page(
        &library,
        &request,
        &layout(
            &library,
            &[("kit-1", 1, 5.0, 5.0), ("kit-2", 1, 50.0, 50.0)],
        ),
    ));
    let before = &words[words.find("Before you cut").unwrap()..words.find("Parts Done").unwrap()];
    for text in [
        "kit.svg",
        "engrav",
        "1 piece has a label on layer LABEL",
        "No room for a label: 2 Pin.",
    ] {
        assert!(before.contains(text), "{text:?} is not in {before:?}");
    }
}

#[test]
fn the_page_says_which_sheets_to_fetch() {
    let options = Options {
        sheet_layers: Some(vec!["Sheet".into()]),
        ..Default::default()
    };
    let shapes = r#"<rect y="300" width="80" height="60"/><g xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" inkscape:groupmode="layer" inkscape:label="Sheet"><path d="M0 0H300V100H180V200H0Z"/><rect x="400" width="200" height="100"/></g>"#;
    let library = import(&[("hides.svg", shapes)], &options);
    let drawn = |width: f64| {
        let mut sheets = library.sheet_outlines.iter();
        sheets.find(|s| s.width_mm == width).unwrap().id.clone()
    };
    let (hide, board) = (drawn(300.0), drawn(200.0));
    for (sheet, said) in [
        (
            json!({"width_mm": 200, "height_mm": 100}),
            "200 × 100 mm Sheet 1",
        ),
        (
            json!({"id": "birch", "width_mm": 200, "height_mm": 100, "count": 1, "use_first": true}),
            "200 × 100 mm leftover, birch Sheet 1",
        ),
        (
            json!({"from_import": hide, "count": 1}),
            "300 × 200 mm irregular, drawn in hides.svg Sheet 1",
        ),
        (
            json!({"id": "Leftover", "from_import": hide, "count": 1, "use_first": true}),
            "300 × 200 mm leftover, drawn in hides.svg Sheet 1",
        ),
        // As the browser app writes them: with a name, beside an id that says nothing.
        (
            json!({"id": "sheet-type-2", "name": "Leftover 12", "width_mm": 200, "height_mm": 100, "count": 1, "use_first": true}),
            "200 × 100 mm Leftover 12 Sheet 1",
        ),
        (
            json!({"id": "sheet-type-2", "name": "door panel", "from_import": hide, "count": 1, "use_first": true}),
            "300 × 200 mm leftover, door panel, drawn in hides.svg Sheet 1",
        ),
        (
            json!({"id": "sheet-type-2", "width_mm": 200, "height_mm": 100}),
            "200 × 100 mm Sheet 1",
        ),
        // A plain rectangle that somebody drew.
        (
            json!({"id": "goat 2", "from_import": board, "count": 1}),
            "200 × 100 mm goat 2, drawn in hides.svg Sheet 1",
        ),
    ] {
        let mut on_it = layout(&library, &[("hides-1", 1, 5.0, 5.0)]);
        on_it.sheets[0].stock_id = (sheet["id"].as_str().unwrap_or("sheet-type-1")).into();
        let words = words(&page(
            &library,
            &request(json!({"sheets": [sheet]})),
            &on_it,
        ));
        assert!(
            words.contains(&format!(" For 1 {said} ")),
            "{said:?} is not in {words:?}"
        );
    }
}

/// The settings of a request mean nothing to the person at the machine.
#[test]
fn the_page_tells_a_person_what_is_so_and_not_which_setting_to_change() {
    let told = |library: &Library, request: Value, copy: (&str, usize, f64, f64)| {
        let html = page(library, &self::request(request), &layout(library, &[copy]));
        assert!(!html.contains("engrave_layers") && !html.contains("edge_spacing_mm"));
        words(&html)
    };
    let lines =
        library(r#"<g id="Plate"><rect width="80" height="60"/><text x="9" y="30">A</text></g>"#);
    let sheet = json!({"sheets": [{"id": "stock", "width_mm": 200, "height_mm": 100}]});
    let words = told(&lines, sheet, ("kit-1", 1, 5.0, 5.0));
    let text = "1 piece has text, lines or images that only the SVG files have: the DXF files leave them out.";
    assert!(words.contains(text), "{words}");

    // A step in the outline of the leftover, 3 mm from the piece.
    let options = Options {
        sheet_layers: Some(vec!["Sheet".into()]),
        ..Default::default()
    };
    let shapes = r#"<rect width="80" height="60"/><g xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" inkscape:groupmode="layer" inkscape:label="Sheet"><path d="M100 0H400V100H280V200H100Z"/></g>"#;
    let step = import(&[("kit.svg", shapes)], &options);
    let sheet = json!({"sheets": [{"id": "stock", "from_import": step.sheet_outlines[0].id, "count": 1, "margins_mm": {"left": 8, "right": 8, "bottom": 8, "top": 8}}]});
    let words = told(&step, sheet, ("kit-1", 1, 200.0, 103.0));
    let text = "1 part is closer than 8 mm to the edge of stock: margins count from the rectangle around it.";
    assert!(words.contains(text), "{words}");
}

#[test]
fn a_very_long_name_leaves_room_for_the_rest() {
    let library = library(
        r#"<rect width="80" height="60"/><rect x="100" width="80" height="60"/><rect x="200" width="2" height="2"/>"#,
    );
    let long = "Side_panel_".repeat(30);
    let request = request(
        json!({"name": long, "labels": {}, "sheets": [{"id": "stock", "width_mm": 200, "height_mm": 100}],
        "parts": [{"id": "kit-1", "name": long}, {"id": "kit-2", "quantity": 0, "name": "Ü".repeat(61)},
            {"id": "kit-3", "name": format!("Pin {long}")}]}),
    );
    let copies = [("kit-1", 1, 5.0, 5.0), ("kit-3", 1, 150.0, 50.0)];
    let html = page(&library, &request, &layout(&library, &copies));
    let words = words(&html);
    // In a sentence its start tells which part is meant.
    for text in [
        format!("Not on these sheets: 2 {}….", "Ü".repeat(60)),
        "No room for a label: 3 Pin Side_panel_Side_panel_Side_panel_Side_panel_Side_panel_S…."
            .into(),
    ] {
        assert!(words.contains(&text), "{text:?} is not in {words:?}");
    }
    // In the lists it is whole.
    assert!(html.contains(&format!("<td class=\"name\">{long}</td>")));
    assert!(html.contains(&format!("<li><b>1</b><span>{long}</span>")));
}

#[test]
fn every_page_of_a_long_list_says_which_sheet_it_is_about() {
    // More different parts on one sheet than a page has lines.
    let place = |i: usize| [(i % 20) as f64 * 40.0, (i / 20) as f64 * 40.0];
    let shapes: String = (0..260)
        .map(|i| {
            let [x, y] = place(i);
            let (w, h) = (15 + i % 20, 15 + i / 20);
            format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}"/>"#)
        })
        .collect();
    let library = library(&shapes);
    let copies: Vec<_> = (library.parts.iter().enumerate())
        .map(|(i, part)| (part.id.as_str(), 1, 5.0 + place(i)[0], 5.0 + place(i)[1]))
        .collect();
    assert_eq!(copies.len(), 260);
    let request = request(json!({"sheets": [{"id": "stock", "width_mm": 900, "height_mm": 600}]}));
    let html = page(&library, &request, &layout(&library, &copies));
    let pages: Vec<&str> = html.split("<section class=\"page").skip(1).collect();
    // The first page, the drawing and three pages with the list.
    assert_eq!(pages.len(), 5);
    assert!(words(&html).contains("The parts on it are on the next 3 pages."));
    for page in &pages[1..] {
        assert!(page.contains("<h2>Sheet 1 <small>of 1</small></h2>"));
    }
    let listed: Vec<usize> = (pages[2..].iter())
        .map(|p| p.matches("<li><b>").count())
        .collect();
    assert_eq!(listed.iter().sum::<usize>(), 260);
    assert!(listed[0] == listed[1] && listed[0] > 100, "{listed:?}");
}

#[test]
fn a_page_without_a_piece_says_what_is_missing_and_no_more() {
    let library = library(r#"<rect width="80" height="60"/>"#);
    let request = request(
        json!({"mode": "fill_area", "sheets": [{"width_mm": 50, "height_mm": 50, "count": 1}]}),
    );
    let layout: Layout = serde_json::from_value(
        json!({"version": 1, "units": "mm", "sheets": [], "placements": []}),
    )
    .unwrap();
    let html = page(&library, &request, &layout);
    let words = words(&html);
    assert!(
        words.contains("0 pieces on 0 sheets") && words.ends_with("Not on these sheets: 1 kit."),
        "{words}"
    );
    assert!(!html.contains("<table>"));
}

#[test]
fn a_layout_that_breaks_the_request_gets_no_papers() {
    let library = library(SHELF);
    let mut layout = shelf_layout(&library);
    layout.placements[1].transform.translation[1] -= 20.0;
    let refused = (library.job_sheet(&shelf(json!({})), &layout, &Default::default())).unwrap_err();
    assert_eq!(Failure::of(&refused).code, FailureCode::LayoutRefused);
}

#[test]
fn the_table_of_parts_opens_in_a_spreadsheet() {
    let library = library(SHELF);
    let request = shelf(json!({"parts": [
        {"id": "kit-1", "quantity": 2, "name": "Tür, \"links\""},
        {"id": "kit-2", "quantity": 3, "name": "=SUM(A1)"},
        {"id": "kit-3", "quantity": 0, "name": "1/2"}]}));
    let layout = shelf_layout(&library);
    let table = library.parts_csv(&request, &layout, false).unwrap();
    assert_eq!(
        table,
        "\u{feff}sheet,number,name,id,copies,width_mm,height_mm\r\n\
         1,1,\"Tür, \"\"links\"\"\",kit-1,2,600,300\r\n\
         1,2,'=SUM(A1),kit-2,2,550,280\r\n\
         2,2,'=SUM(A1),kit-2,1,550,280\r\n\
         ,3,'1/2,kit-3,0,600,550\r\n"
    );
    let comma = library.parts_csv(&request, &layout, true).unwrap();
    assert!(
        comma.contains("\r\n1;1;\"Tür, \"\"links\"\"\";kit-1;2;600;300\r\n"),
        "{comma}"
    );
    let counts = library.parts_per_sheet(&request, &layout).unwrap();
    assert_eq!(
        serde_json::to_value(&counts[1]).unwrap(),
        json!([{"id": "kit-2", "number": 2, "name": "=SUM(A1)", "copies": 1}])
    );
}
