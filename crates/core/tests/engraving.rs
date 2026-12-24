//! Lines and text on the layers named by `Options::engrave_layers` are not cut,
//! and move with their part into SVG and DXF exports.
use nestbolt_core::{
    curves::Affine,
    import::{ArtworkElement, Options},
    project::{Library, Request},
};
use nestbolt_validator::{
    RigidTransform, Units,
    job::{Layout, Placement, Sheet},
};

/// A plate on CUT; on ETCH, text in every alignment, turned, widened, slanted,
/// mirrored, in a paragraph and in a scaled block, a line and a circle; and
/// text on NOTES.
const PLATE: &str = include_str!("fixtures/engraved-plate.dxf");

fn etched(layers: &[&str]) -> Options {
    Options {
        live_text: true,
        engrave_layers: Some(layers.iter().map(|l| l.to_string()).collect()),
        ..Options::default()
    }
}

fn read(dxf: &str, options: &Options) -> anyhow::Result<Library> {
    Library::import(&[("plate.dxf".into(), dxf.into())], options)
}

fn elements(library: &Library) -> &[ArtworkElement] {
    &library.parts[0].artwork.as_ref().unwrap().elements
}

fn placed(library: &Library, rotation_radians: f64) -> (Request, Layout, Affine) {
    let mut transform = RigidTransform {
        translation: [0.0, 0.0],
        rotation_radians,
        mirrored: false,
    };
    let a = Affine::placement(&transform);
    let low = library.parts[0]
        .polygon
        .outer
        .iter()
        .map(|&p| a.apply(p))
        .fold([f64::MAX; 2], |m, q| [m[0].min(q[0]), m[1].min(q[1])]);
    transform.translation = [10.0 - low[0], 10.0 - low[1]];
    let request = serde_json::from_value(serde_json::json!({
        "parts": [{"id": "plate-1", "quantity": 1, "rotations": {"kind": "free"}}],
        "sheets": [{"id": "stock", "width_mm": 400, "height_mm": 400}],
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
            transform,
        }],
    };
    (request, layout, Affine::placement(&transform))
}

/// A text's characters, and where three points of its first letter's frame lie:
/// the anchor on the baseline, 1 mm along it and 1 mm up from it.
fn letters(element: &ArtworkElement, placement: &Affine) -> Option<(String, [[f64; 2]; 3])> {
    let attribute = |key: &str| {
        let start = element.svg.find(&format!(" {key}=\""))? + key.len() + 3;
        element.svg[start..].split('"').next()
    };
    let size: f64 = attribute("font-size")?.parse().unwrap();
    let y: f64 = attribute("y")?.parse().unwrap();
    let [a, b, c, d, e, f] = element.transform;
    let at = |x: f64, y: f64| placement.apply([a * x + c * y + e, b * x + d * y + f]);
    let text = element.svg.split('>').nth(1)?.split('<').next()?;
    Some((
        format!("{} {text}", attribute("text-anchor")?),
        [at(0.0, y), at(size, y), at(0.0, y - size)],
    ))
}

#[test]
fn engraving_moves_with_its_part_into_dxf_exports_and_back() {
    let library = read(PLATE, &etched(&["etch"])).unwrap();
    assert_eq!(library.parts.len(), 1, "the circle is not a hole");
    assert!(library.parts[0].holes.is_empty());
    // Ten texts, two lines of a paragraph, a line and a circle.
    assert_eq!(elements(&library).len(), 14, "{:#?}", library.warnings);
    assert!(
        elements(&library)
            .iter()
            .all(|e| e.layer.as_deref() == Some("ETCH"))
    );
    for rotation in [0.0, 0.6, 2.5] {
        let (request, layout, placement) = placed(&library, rotation);
        let dxf = library
            .export_sheet(&request, &layout, "sheet-0", "dxf", None)
            .unwrap();
        assert!(!dxf.contains("NOT KEPT"));
        let back = read(&dxf, &etched(&["ETCH"])).unwrap();
        assert_eq!(back.parts.len(), 1);
        let after: std::collections::BTreeMap<_, _> = elements(&back)
            .iter()
            .filter_map(|e| letters(e, &Affine::IDENTITY))
            .collect();
        let before: Vec<_> = elements(&library)
            .iter()
            .filter_map(|e| letters(e, &placement))
            .collect();
        assert_eq!(before.len(), 12);
        assert!(before.iter().any(|(text, _)| text == "start Plain 45°"));
        assert!(
            before
                .iter()
                .any(|(t, _)| t == "start Second &amp; &lt;third&gt;")
        );
        for (text, points) in before {
            for (p, q) in points.iter().zip(after[&text]) {
                let off = (p[0] - q[0]).hypot(p[1] - q[1]);
                assert!(off < 1e-4, "{text} turned {rotation}: {off} mm off");
            }
        }
        // SVG holds the same marks, with no cut colour among them.
        let svg = library
            .export_sheet(&request, &layout, "sheet-0", "svg", None)
            .unwrap();
        assert_eq!(svg.matches("<text").count(), 12);
        assert_eq!(svg.matches("fill=\"#00e000\"").count(), 12);
        assert_eq!(svg.matches("stroke=\"#00e000\"").count(), 2);
    }
    // A saved library keeps the layers.
    let saved: Library = serde_json::from_str(&serde_json::to_string(&library).unwrap()).unwrap();
    assert_eq!(elements(&saved), elements(&library));
}

/// Colours of the elements on engraving layers, and of the cuts.
fn colours(library: &Library) -> (Vec<String>, Vec<String>) {
    let artworks = || library.parts.iter().filter_map(|p| p.artwork.as_ref());
    let marks = artworks().flat_map(|a| &a.elements).filter_map(|e| {
        e.layer.as_ref()?;
        let at = e.svg.find("\"#")? + 1;
        Some(e.svg[at..at + 7].to_owned())
    });
    let cuts = artworks().flat_map(|a| a.contour_colors.clone());
    (marks.collect(), cuts.collect())
}

fn marked_plate(cut_colour: i32) -> String {
    let line = |layer: &str, a: [i32; 2], b: [i32; 2]| {
        format!(
            "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
            a[0], a[1], b[0], b[1]
        )
    };
    let corners = [[0, 0], [90, 0], [90, 40], [0, 40]];
    let outline: String = (0..4)
        .map(|i| line("CUT", corners[i], corners[(i + 1) % 4]))
        .collect();
    let layer = |name: &str| format!("0\nLAYER\n2\n{name}\n70\n0\n62\n{cut_colour}\n");
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nTABLES\n0\nTABLE\n2\nLAYER\n70\n2\n{}{}0\nENDTAB\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{outline}{}0\nTEXT\n8\nMARK\n10\n10\n20\n20\n40\n6\n1\nCODE \"#00e000\"\n0\nENDSEC\n0\nEOF\n",
        layer("CUT"),
        layer("MARK"),
        line("MARK", [10, 10], [60, 10]),
    )
}

#[test]
fn engraving_never_shares_a_colour_with_a_cut_or_comes_close_to_one() {
    // DXF green is #00ff00, which laser software with a fixed palette runs with #00e000.
    let library = read(&marked_plate(3), &etched(&["MARK"])).unwrap();
    let (marks, cuts) = colours(&library);
    assert_eq!(cuts, ["#00ff00"]);
    assert_eq!(marks, ["#ff00ff"; 2]);
    // White lines leave the first colour free.
    let (marks, _) = colours(&read(&marked_plate(7), &etched(&["MARK"])).unwrap());
    assert_eq!(marks, ["#00e000"; 2]);

    // Another drawing of the job cuts in that colour.
    let panel = r##"<svg xmlns="http://www.w3.org/2000/svg" width="60mm" height="40mm" viewBox="0 0 60 40"><path d="M1 1H59V39H1Z" fill="none" stroke="#00e000"/></svg>"##;
    let files = [
        ("plate.dxf".to_owned(), marked_plate(7)),
        ("panel.svg".to_owned(), panel.to_owned()),
    ];
    let library = Library::import(&files, &etched(&["MARK"])).unwrap();
    let (marks, cuts) = colours(&library);
    assert!(cuts.contains(&"#00e000".to_owned()));
    assert_eq!(marks, ["#ff00ff"; 2]);
    // Only the paint changes, and the library still loads.
    let text = &elements(&library)
        .iter()
        .find(|e| e.svg.starts_with("<text"))
        .unwrap()
        .svg;
    assert!(text.contains("#00e000"), "{text}");
    let saved = serde_json::to_string(&library).unwrap();
    let again: Library = serde_json::from_str(&saved).unwrap();
    assert_eq!(elements(&again), elements(&library));
}

#[test]
fn engraved_text_is_drawn_where_the_live_text_would_stand() {
    let lines = Options {
        live_text: false,
        ..etched(&["ETCH"])
    };
    let (drawn, live) = (
        read(PLATE, &lines).unwrap(),
        read(PLATE, &etched(&["ETCH"])).unwrap(),
    );
    assert_eq!(elements(&drawn).len(), elements(&live).len());
    for (line, text) in elements(&drawn).iter().zip(elements(&live)) {
        assert!(line.svg.starts_with("<path"), "{}", line.svg);
        assert_eq!(line.layer, text.layer);
        let Some((words, [origin, _, up])) = letters(text, &Affine::IDENTITY) else {
            assert_eq!(line, text);
            continue;
        };
        // The strokes hang from the text's own point, and a capital is as high
        // as a capital of the text: 0.716 of its font size.
        let [a, b, c, d, e, f] = line.transform;
        let off = |p: [f64; 2], q: [f64; 2]| (p[0] - q[0]).hypot(p[1] - q[1]);
        assert!(off([e, f], origin) < 1e-6, "{words}");
        let capital = [0, 1].map(|i| origin[i] + 0.716 * (up[i] - origin[i]));
        assert!(off([e - 10.0 * c, f - 10.0 * d], capital) < 1e-5, "{words}");
        assert!((a * d - b * c).abs() > 0.0);
    }
    let (request, layout, _) = placed(&drawn, 0.6);
    for format in ["dxf", "svg"] {
        let file = drawn
            .export_sheet(&request, &layout, "sheet-0", format, None)
            .unwrap();
        assert!(!file.contains("<text") && !file.contains("\nTEXT\n"));
        assert!(!drawn.warnings.iter().any(|w| w.contains("stay text")));
    }

    // A character outside the alphabet keeps its line as text, and says so.
    let foreign = read(&PLATE.replace("Plain 45%%d", "\\U+68DA 1"), &lines).unwrap();
    let texts = elements(&foreign)
        .iter()
        .filter(|e| e.svg.starts_with("<text"));
    assert_eq!(texts.count(), 1);
    let warned =
        "1 line(s) of text on engraving layer \"ETCH\" stay text, since Nestbolt cannot draw '棚'";
    assert!(
        foreign.warnings.iter().any(|w| w.contains(warned)),
        "{:#?}",
        foreign.warnings
    );
}

#[test]
fn exports_have_no_engraving_unless_its_layer_is_named() {
    let options = Options {
        layers: Some(vec!["CUT".into()]),
        ..Options::default()
    };
    let library = read(PLATE, &options).unwrap();
    assert!(
        library
            .warnings
            .iter()
            .any(|w| w.contains("for engraving if it is engraved"))
    );
    let (request, layout, _) = placed(&library, 0.0);
    let dxf = library
        .export_sheet(&request, &layout, "sheet-0", "dxf", None)
        .unwrap();
    assert!(!dxf.contains("ETCH") && !dxf.contains("\nTEXT\n"));
}

#[test]
fn text_that_exports_would_change_is_reported() {
    let library = read(PLATE, &etched(&["ETCH"])).unwrap();
    let refused = "ignored 1 MTEXT on layer \"ETCH\": formatted, stacked or wrapped text";
    assert!(
        library.warnings.iter().any(|w| w.contains(refused)),
        "{:#?}",
        library.warnings
    );
    for (text, reads) in [
        ("%%uUnder%%u", None),
        ("{\\\\H2x;big}", Some("start {\\\\H2x;big}")),
        (
            "5%%% 90%%d %%c8 \\U+00B5 a^ b",
            Some("start 5% 90° ⌀8 µ a^b"),
        ),
    ] {
        let library = read(&PLATE.replace("Plain 45%%d", text), &etched(&["ETCH"])).unwrap();
        let kept: Vec<_> = elements(&library)
            .iter()
            .filter_map(|e| letters(e, &Affine::IDENTITY))
            .map(|(text, _)| text)
            .collect();
        assert_eq!(kept.len(), if reads.is_some() { 12 } else { 11 }, "{text}");
        if let Some(reads) = reads {
            assert!(kept.iter().any(|t| t == reads), "{kept:?}");
        }
    }
}

#[test]
fn engraving_layers_that_cannot_work_are_refused() {
    let reason = |options: &Options| format!("{:#}", read(PLATE, options).unwrap_err());
    let unknown = reason(&etched(&["ETHC"]));
    assert!(
        unknown.contains("unknown engraving layer or colour \"ETHC\"") && unknown.contains("ETCH")
    );
    assert!(reason(&etched(&["CUT"])).contains("exports write cuts"));
    assert!(reason(&etched(&["a\nb"])).contains("cannot be a DXF layer name"));
    let both = Options {
        layers: Some(vec!["ETCH".into()]),
        ..etched(&["etch"])
    };
    assert!(reason(&both).contains("both an engraving and a cut layer"));

    // A library from someone else cannot write what it likes into a DXF.
    let library = serde_json::to_value(read(PLATE, &etched(&["ETCH"])).unwrap()).unwrap();
    for (key, value) in [
        ("layer", "ETCH\n0\nEOF"),
        ("svg", "<text x=\"0\" y=\"0\">a</text>"),
    ] {
        let mut crafted = library.clone();
        crafted["parts"][0]["artwork"]["elements"][0][key] = value.into();
        assert!(serde_json::from_value::<Library>(crafted).is_err(), "{key}");
    }
    let crafted = library
        .to_string()
        .replace("Turned", "a\\n0\\nLINE\\n8\\nCUT");
    let crafted: Library = serde_json::from_str(&crafted).unwrap();
    let (request, layout, _) = placed(&crafted, 0.0);
    let dxf = crafted
        .export_sheet(&request, &layout, "sheet-0", "dxf", None)
        .unwrap();
    assert!(dxf.contains("\na 0 LINE 8 CUT\n"));
}

#[test]
fn an_svg_score_reaches_the_dxf_and_layer_0_gets_its_own_name() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="60mm" height="40mm" viewBox="0 0 60 40">
        <g inkscape:label="CUT"><rect width="60" height="40" fill="none" stroke="#000"/></g>
        <g inkscape:label="SCORE"><path d="M10 20H50" fill="none" stroke="#f00"/></g></svg>"##;
    let library =
        Library::import(&[("plate.svg".into(), svg.into())], &etched(&["SCORE"])).unwrap();
    let (request, layout, _) = placed(&library, 0.0);
    let dxf = library
        .export_sheet(&request, &layout, "sheet-0", "dxf", None)
        .unwrap();
    assert_eq!(
        dxf.matches("\nSCORE\n").count(),
        2,
        "the layer and its line"
    );

    let library = read(&PLATE.replace("ETCH", "0"), &etched(&["0"])).unwrap();
    let (request, layout, _) = placed(&library, 0.0);
    let dxf = library
        .export_sheet(&request, &layout, "sheet-0", "dxf", None)
        .unwrap();
    assert_eq!(elements(&library).len(), 14);
    assert!(dxf.matches("\nENGRAVE\n").count() > 14);
}

#[test]
fn drawings_that_spell_a_layer_differently_share_one_name() {
    let svg = |layer: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="60mm" height="40mm" viewBox="0 0 60 40">
        <g inkscape:label="CUT"><rect width="60" height="40" fill="none" stroke="#000"/></g>
        <g inkscape:label="{layer}"><path d="M10 20H50" fill="none" stroke="#f00"/></g></svg>"##
        )
    };
    let files = [
        ("plate.svg".into(), svg("score")),
        ("sign.svg".into(), svg("SCORE")),
    ];
    let library = Library::import(&files, &etched(&["score"])).unwrap();
    assert_eq!(library.parts.len(), 2);
    let (mut request, mut layout, _) = placed(&library, 0.0);
    let mut sign = request.parts[0].clone();
    sign.id = "sign-1".into();
    request.parts.push(sign);
    let mut other = layout.placements[0].clone();
    (other.part_id, other.sheet_id) = ("sign-1".into(), "sheet-1".into());
    layout.placements.push(other);
    let mut second = layout.sheets[0].clone();
    second.id = "sheet-1".into();
    layout.sheets.push(second);
    // Only the first drawing is on this sheet, named as on every other sheet.
    let dxf = library
        .export_sheet(&request, &layout, "sheet-0", "dxf", None)
        .unwrap();
    assert!(!dxf.contains("score"));
    assert_eq!(dxf.matches("\nSCORE\n").count(), 2);
    let report = library.engraving(&request, &layout).unwrap();
    assert_eq!(report.layers.len(), 1);
    assert_eq!(report.layers[0].layer, "SCORE");
}

/// A tag with a blue label, a red score, and black text beside its black cut.
const TAG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="70mm" height="30mm" viewBox="0 0 70 30">
<rect x="1" y="1" width="68" height="28" fill="none" stroke="#000"/>
<text x="16" y="19" font-family="Arial" font-size="9" fill="#00f">No. 12</text>
<path d="M10 24 H60" fill="none" stroke="#f00"/>
<text x="35" y="8" font-size="4" text-anchor="middle">LEFT</text></svg>"##;

fn tag(names: &[&str]) -> Options {
    Options {
        live_text: false,
        ..etched(names)
    }
}

/// The entities on each layer of a DXF export but CUT, and the layers' colours.
fn sheet(library: &Library) -> std::collections::BTreeMap<String, usize> {
    let (request, layout, _) = placed(library, 0.0);
    let dxf = library
        .export_sheet(&request, &layout, "sheet-0", "dxf", None)
        .unwrap();
    let lines: Vec<_> = dxf.lines().map(str::trim).collect();
    let from = lines.iter().position(|l| *l == "ENTITIES").unwrap();
    let mut found = std::collections::BTreeMap::new();
    for pair in lines[from + 1..].chunks(2) {
        if pair[0] == "8" && pair[1] != "CUT" && !pair[1].is_empty() {
            *found.entry(pair[1].to_owned()).or_default() += 1;
        }
    }
    found
}

fn read_tag(names: &[&str]) -> anyhow::Result<Library> {
    Library::import(&[("plate.svg".into(), TAG.into())], &tag(names))
}

#[test]
fn an_svg_is_engraved_by_colour_and_its_text_reaches_the_dxf() {
    // Nothing named: the DXF has only the cut, and import and layout say so.
    let plain = Library::import(&[("plate.svg".into(), TAG.into())], &Options::default()).unwrap();
    assert!(sheet(&plain).is_empty());
    assert!(
        plain
            .warnings
            .iter()
            .any(|w| w.contains("2 text element(s) will be missing from DXF exports"))
    );
    let (request, layout, _) = placed(&plain, 0.0);
    let report = plain.engraving(&request, &layout).unwrap();
    assert_eq!((report.layers.len(), report.svg_only_copies), (0, 1));
    assert!(report.note().contains("missing from the DXF files"));

    // Two colours: two layers, in two colours, and each keeps its own in SVG.
    let library = read_tag(&["#0000FF", "#f00"]).unwrap();
    let found = sheet(&library);
    assert_eq!(found["ENGRAVE-WAS-FF0000"], 1);
    let strokes = found["ENGRAVE-WAS-0000FF"];
    assert!(strokes >= 5, "{strokes}");
    assert_eq!(found.len(), 2);
    let report = library.engraving(&request, &layout).unwrap();
    assert_ne!(report.layers[0].color, report.layers[1].color);
    assert_eq!(report.svg_only_copies, 1, "the black text");
    let label = elements(&library)
        .iter()
        .find(|e| e.layer.as_deref() == Some("ENGRAVE-WAS-0000FF"))
        .unwrap();
    assert!(label.svg.starts_with("<path") && label.svg.contains("stroke=\"#0000ff\""));

    // Text in the cut's own colour gets another one, or a laser would cut it.
    let library = read_tag(&["text"]).unwrap();
    assert_eq!(library.parts.len(), 1);
    assert_eq!(library.parts[0].holes.len(), 0);
    let texts: Vec<_> = elements(&library)
        .iter()
        .filter(|e| e.layer.as_deref() == Some("ENGRAVE-TEXT"))
        .collect();
    assert_eq!(texts.len(), 2);
    assert!(
        texts.iter().all(|e| !e.svg.contains("#000000")),
        "{texts:?}"
    );

    // What cannot work says what would.
    let refused = |names: &[&str]| format!("{:#}", read_tag(names).unwrap_err());
    assert!(refused(&["0"]).contains("name the engraving's colour instead"));
    assert!(refused(&["#00ff01"]).contains("choose from: #000000, #0000ff, #ff0000, 0"));
    let both = Options {
        colors: Some(vec!["#0000ff".into()]),
        ..tag(&["#00f"])
    };
    let both = Library::import(&[("plate.svg".into(), TAG.into())], &both).unwrap_err();
    assert!(format!("{both:#}").contains("both an engraving and a cut colour"));
}

#[test]
fn a_dxf_is_engraved_by_colour_number_and_by_text() {
    let library = read(&marked_plate(7), &tag(&["text"])).unwrap();
    assert!(sheet(&library).keys().eq(["ENGRAVE-TEXT"]));
    let plate = PLATE.replace("\r\n", "\n");
    let blue = plate.replace("TEXT\n8\nNOTES\n", "TEXT\n8\nNOTES\n62\n5\n");
    assert_ne!(blue, plate);
    for name in ["aci:5", "#0000ff"] {
        let library = read(&blue, &tag(&[name])).unwrap();
        assert_eq!(sheet(&library).len(), 1, "{name}");
    }
}

/// Where the lines of an SVG text start in user units, and their letters' size.
fn lines_of(text: &str) -> Option<([f64; 4], f64)> {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="200mm" viewBox="0 0 200 200">
<rect width="200" height="200" fill="none" stroke="#000"/>{text}</svg>"##
    );
    let library = Library::import(&[("plate.svg".into(), svg)], &tag(&["text"])).unwrap();
    let [element] = elements(&library) else {
        panic!("one text: {:?}", library.warnings)
    };
    let path = element.svg.strip_prefix("<path d=\"")?.split('"').next()?;
    element.layer.as_ref()?;
    // Letters of straight lines only, so every number is a coordinate.
    let numbers: Vec<f64> = path.split(' ').filter_map(|t| t.parse().ok()).collect();
    let [a, _, _, _, e, f] = element.transform;
    let size = a.abs();
    let x = numbers.iter().step_by(2).map(|x| x * size + e);
    let y = numbers.iter().skip(1).step_by(2).map(|y| f - y * size);
    let low = |v: &mut dyn Iterator<Item = f64>| v.fold(f64::MAX, f64::min);
    let high = |v: &mut dyn Iterator<Item = f64>| v.fold(f64::MIN, f64::max);
    Some((
        [
            low(&mut x.clone()),
            low(&mut y.clone()),
            high(&mut x.clone()),
            high(&mut y.clone()),
        ],
        size * 10.0,
    ))
}

#[test]
fn svg_text_is_drawn_where_a_browser_would_put_it() {
    let near = |text: &str, x: [Option<f64>; 2], top: f64, bottom: f64| {
        let ([x0, y0, x1, y1], _) = lines_of(text).unwrap_or_else(|| panic!("not drawn: {text}"));
        // Down from the page's top; a capital is 0.716 of the font size.
        let (top_at, bottom_at) = (-y1, -y0);
        assert!((top_at - top).abs() < 1e-3, "{text}: top {top_at}");
        assert!(
            (bottom_at - bottom).abs() < 1e-3,
            "{text}: bottom {bottom_at}"
        );
        for (at, want) in [x0, x1].into_iter().zip(x) {
            assert!(want.is_none_or(|w| (at - w).abs() < 1e-3), "{text}: {at}");
        }
    };
    let up = |size: f64| 0.716 * size;
    near(
        r#"<text x="20" y="50" font-size="10">HE</text>"#,
        [Some(20.0), None],
        50.0 - up(10.0),
        50.0,
    );
    // Inkscape: a line per tspan, with sizes in px inside `style`.
    near(
        r#"<text xml:space="preserve" style="font-size:10px" x="20" y="50"><tspan x="20" y="50">HE</tspan><tspan x="20" y="65">HE</tspan></text>"#,
        [Some(20.0), None],
        50.0 - up(10.0),
        65.0,
    );
    near(
        r#"<text font-size="10" x="20" y="50">HE<tspan x="20" dy="1.5em">HE</tspan></text>"#,
        [Some(20.0), None],
        50.0 - up(10.0),
        65.0,
    );
    near(
        r#"<text font-size="10" x="90" y="50" text-anchor="end">HE</text>"#,
        [None, Some(90.0)],
        50.0 - up(10.0),
        50.0,
    );
    near(
        r#"<text font-size="10" x="90" y="50" dominant-baseline="middle">HE</text>"#,
        [Some(90.0), None],
        50.0 - up(5.0),
        50.0 + up(5.0),
    );
    near(
        r#"<g transform="translate(5 7) scale(2)"><text font-size="10" x="20" y="50">HE</text></g>"#,
        [Some(45.0), None],
        107.0 - up(20.0),
        107.0,
    );
    let ([x0, _, x1, _], _) =
        lines_of(r#"<text font-size="10" x="90" y="50" text-anchor="middle">HE</text>"#).unwrap();
    assert!((x0 + x1 - 180.0).abs() < 1e-3, "{x0} to {x1}");

    // Only a font could lay these out: they stay text, and the import says so.
    for text in [
        r#"<text font-size="10" x="20" y="50">HE<tspan dy="-3">2</tspan></text>"#,
        r#"<text font-size="10" x="20" y="50">HE<tspan font-size="5">HE</tspan></text>"#,
        r#"<text font-size="10" x="20" y="50" rotate="10">HE</text>"#,
        r#"<text font-size="2em" x="20" y="50">HE</text>"#,
        r#"<text font-size="10" x="20" y="50">棚</text>"#,
    ] {
        assert!(lines_of(text).is_none(), "{text}");
    }
}

/// Everything black, on one layer: only its kind tells engraving from cuts.
const BLACK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="40mm" viewBox="0 0 80 40">
<rect x="1" y="1" width="78" height="38" fill="none" stroke="black"/>
<circle cx="8" cy="20" r="2" fill="none" stroke="black"/>
<path d="M20 24H70" style="fill:none;stroke:black"/>
<text x="20" y="18" font-size="8">No. 3</text></svg>"##;

#[test]
fn open_lines_in_the_colour_of_the_cuts_can_be_engraved() {
    let read = |names: &[&str]| {
        Library::import(&[("plate.svg".into(), BLACK.into())], &tag(names)).unwrap()
    };
    let library = read(&["text"]);
    let hint = "Name \"open\" for engraving";
    assert!(library.warnings.iter().any(|w| w.contains(hint)));

    let library = read(&["text", "open"]);
    assert_eq!(library.parts[0].holes.len(), 1);
    let found = sheet(&library);
    assert_eq!(found["ENGRAVE-OPEN"], 1);
    assert!(found["ENGRAVE-TEXT"] > 3);
    // Neither SVG nor DXF has engraving in the colour of a cut.
    for element in elements(&library) {
        assert!(!element.svg.contains("black") && !element.svg.contains("#000000"));
    }
    let (request, layout, _) = placed(&library, 0.0);
    let report = library.engraving(&request, &layout).unwrap();
    assert_eq!(report.svg_only_copies, 0);
    assert_eq!(report.layers[0].layer, "ENGRAVE-OPEN");
    assert!((report.layers[0].length_mm - 50.0).abs() < 1e-9);
    assert_ne!(report.layers[0].color, report.layers[1].color);
    assert!(
        library
            .warnings
            .iter()
            .any(|w| w.contains("not in its font"))
    );
    assert!(library.engraved_lines("plate-1").len() > 4);

    // Nothing is reported for a sheet without files.
    let mut cut = request.clone();
    cut.keep_cut_sheets(layout.clone(), vec!["sheet-0".into()])
        .unwrap();
    assert!(library.engraving(&cut, &layout).is_none());

    // The same from a DXF, whose open lines are otherwise unfinished cuts.
    let line = "0\nLINE\n8\nCUT\n10\n20\n20\n20\n11\n60\n21\n20\n0\nENDSEC\n0\nEOF";
    let plate = marked_plate(7).replace("\r\n", "\n");
    let end = plate.rfind("0\nENDSEC\n0\nEOF").unwrap();
    let plate = format!("{}{line}\n", &plate[..end]);
    let library = self::read(&plate, &tag(&["open"])).unwrap();
    assert_eq!(sheet(&library)["ENGRAVE-OPEN"], 1);
}
