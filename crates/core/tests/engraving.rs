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
            .any(|w| w.contains("import its layer as an engraving layer"))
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
    assert!(unknown.contains("unknown engraving layer \"ETHC\"") && unknown.contains("ETCH"));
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
