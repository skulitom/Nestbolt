//! Choosing the lines to cut by the names of their layers. Marks on the parts may
//! stay out; a part, or the outline round its holes, may not.
use nestbolt_core::import::{Import, ImportEntry, Options, import_dxf, import_svg};

/// Layers by name, each with its shapes, as Inkscape writes them.
fn svg(layers: &[(&str, &str)]) -> String {
    let groups: String = layers
        .iter()
        .map(|(name, shapes)| {
            format!(
                r#"<g inkscape:groupmode="layer" inkscape:label="{name}" fill="none" stroke="black">{shapes}</g>"#
            )
        })
        .collect();
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="400mm" height="300mm" viewBox="0 0 400 300">{groups}</svg>"#
    )
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> String {
    format!(r#"<rect x="{x}" y="{y}" width="{w}" height="{h}"/>"#)
}

fn circle(x: f64, y: f64, r: f64) -> String {
    format!(r#"<circle cx="{x}" cy="{y}" r="{r}"/>"#)
}

fn read(layers: &[(&str, &str)]) -> Import {
    import_svg(&svg(layers), &Options::default()).unwrap()
}

fn holes(import: &Import) -> Vec<usize> {
    import.parts.iter().map(|p| p.holes.len()).collect()
}

fn taken(import: &Import) -> Vec<(Vec<String>, Vec<String>, usize)> {
    let entries = import.report.entries.iter();
    entries
        .filter_map(|e| match e {
            ImportEntry::OutlinesTaken {
                cut_layers,
                layers,
                outlines,
            } => Some((cut_layers.clone(), layers.clone(), *outlines)),
            _ => None,
        })
        .collect()
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

#[test]
fn an_outline_round_the_shapes_of_a_cut_layer_makes_them_its_holes() {
    // A plate for switches: the holes are cut, and so is what is round them.
    let switches: String = (0..12)
        .map(|n| {
            rect(
                20.0 + 30.0 * f64::from(n % 4),
                20.0 + 30.0 * f64::from(n / 4),
                14.0,
                14.0,
            )
        })
        .collect();
    let import = read(&[
        ("Switch cutouts", &switches),
        ("Perimeter", &rect(10.0, 10.0, 130.0, 100.0)),
    ]);
    assert_eq!(holes(&import), [12], "{:?}", import.warnings);
    assert_eq!(
        taken(&import),
        [(names(&["Switch cutouts"]), names(&["Perimeter"]), 1)]
    );
    let said = &import.warnings[0];
    assert!(
        said.contains(r#"layers were chosen by name ("Switch cutouts")"#)
            && said.contains(r#"1 closed outline on "Perimeter""#)
            && said.contains("choose the layers to cut"),
        "{said}"
    );
    // A choice of one's own is left as it is, and nothing is said of it.
    let import = import_svg(
        &svg(&[
            ("Switch cutouts", &switches),
            ("Perimeter", &rect(10.0, 10.0, 130.0, 100.0)),
        ]),
        &Options {
            layers: Some(vec!["Switch cutouts".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(import.parts.len(), 12);
    assert!(taken(&import).is_empty());
}

#[test]
fn a_piece_beside_those_on_the_cut_layer_is_a_part_with_the_holes_of_its_own_layer() {
    let import = read(&[
        ("Outline", &rect(0.0, 0.0, 80.0, 60.0)),
        (
            "Pocket",
            &(rect(100.0, 0.0, 60.0, 50.0) + &circle(130.0, 25.0, 5.0)),
        ),
        ("Logo", &circle(40.0, 30.0, 8.0)),
    ]);
    // The logo lies on a part, as marks do.
    assert_eq!(holes(&import), [0, 1], "{:?}", import.warnings);
    assert_eq!(
        taken(&import),
        [(names(&["Outline"]), names(&["Pocket"]), 1)]
    );
    assert!(
        import
            .warnings
            .iter()
            .any(|w| w.contains(r#"on layer "Logo""#) && w.contains("excluded by cut selection")),
        "{:?}",
        import.warnings
    );
}

#[test]
fn an_outline_of_loose_lines_that_nearly_closes_is_not_left_out_without_a_word() {
    // Four lines, one of them 0.4 mm short: taken, it stops the import, which says where.
    let lines = r#"<path d="M100 0H160"/><path d="M160 0V50"/><path d="M160 50H100"/><path d="M100 50V0.4"/>"#;
    let import = read(&[("Cut", &rect(0.0, 0.0, 80.0, 60.0)), ("Flap", lines)]);
    let [line] = &import.report.open_contours[..] else {
        panic!("{:?}", import.warnings);
    };
    assert_eq!(line.layer, "Flap");
    // Lines that lead nowhere are none of the outlines.
    let import = read(&[
        ("Cut", &rect(0.0, 0.0, 80.0, 60.0)),
        ("Flap", r#"<path d="M100 0H160V50"/>"#),
    ]);
    assert!(import.report.open_contours.is_empty());
    assert_eq!(holes(&import), [0]);
}

#[test]
fn marks_stay_out_wherever_they_lie() {
    let import = read(&[
        ("CUT", &rect(0.0, 0.0, 80.0, 60.0)),
        (
            "Engrave",
            &(rect(10.0, 10.0, 20.0, 20.0) + &rect(200.0, 0.0, 30.0, 8.0)),
        ),
        ("Fold lines", &rect(5.0, 5.0, 70.0, 50.0)),
        ("Title block", &rect(200.0, 200.0, 150.0, 60.0)),
        ("Something", &circle(60.0, 30.0, 6.0)),
    ]);
    assert_eq!(holes(&import), [0], "{:?}", import.warnings);
    assert!(taken(&import).is_empty(), "{:?}", import.warnings);
    // None of it goes without a word.
    for layer in ["Engrave", "Fold lines", "Title block", "Something"] {
        assert!(
            import
                .warnings
                .iter()
                .any(|w| w.contains(&format!("on layer {layer:?}"))),
            "{layer}: {:?}",
            import.warnings
        );
    }
}

#[test]
fn the_border_of_a_page_makes_no_holes_of_the_parts_on_it() {
    let plates = [0.0, 100.0, 200.0]
        .map(|x| rect(20.0 + x, 20.0, 80.0, 60.0) + &circle(60.0 + x, 50.0, 5.0))
        .concat();
    let import = read(&[
        ("CUT", &plates),
        (
            "0",
            &(rect(5.0, 5.0, 390.0, 290.0) + &rect(300.0, 250.0, 95.0, 45.0)),
        ),
    ]);
    assert_eq!(holes(&import), [1, 1, 1], "{:?}", import.warnings);
    let border = ImportEntry::BorderLeftOut {
        layer: "0".into(),
        outlines: 2,
    };
    assert!(import.report.entries.contains(&border));
    assert!(import.warnings[0].contains("as the border of a page does"));
    // Two plates with nothing on them may be holes in what goes round them.
    let import = read(&[
        (
            "CUT",
            &(rect(20.0, 20.0, 80.0, 60.0) + &rect(120.0, 20.0, 80.0, 60.0)),
        ),
        ("0", &rect(5.0, 5.0, 390.0, 290.0)),
    ]);
    assert_eq!(holes(&import), [2], "{:?}", import.warnings);
}

#[test]
fn shapes_with_telling_names_on_one_layer_are_all_pieces() {
    let shape =
        |label: &str, x: f64| format!(r#"<path inkscape:label="{label}" d="M{x} 0h40v50h-40z"/>"#);
    let shapes = [
        shape("Front cut 1", 0.0),
        shape("Gusset", 50.0),
        shape("Strap", 100.0),
    ]
    .concat()
        + r#"<circle inkscape:label="Rivet" cx="70" cy="25" r="2"/>"#;
    let import = read(&[("Layer 1", &shapes)]);
    assert_eq!(holes(&import), [0, 1, 0], "{:?}", import.warnings);
    assert_eq!(import.report.selection_mode, "closed_contours");
}

#[test]
fn a_dxf_keeps_its_outline_beside_a_cut_layer() {
    let circle =
        |layer: &str, x: f64, r: f64| format!("0\nCIRCLE\n8\n{layer}\n10\n{x}\n20\n0\n40\n{r}\n");
    let drawing = |entities: &str| {
        format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
        )
    };
    let flange = [
        circle("Holes cutout", -30.0, 4.0),
        circle("Holes cutout", 30.0, 4.0),
        circle("Body", 0.0, 50.0),
        circle("Body", 0.0, 12.0),
        circle("CENTERLINES", 0.0, 30.0),
    ]
    .concat();
    let import = import_dxf(&drawing(&flange), &Options::default()).unwrap();
    assert_eq!(holes(&import), [3], "{:?}", import.warnings);
    assert_eq!(
        taken(&import),
        [(names(&["Holes cutout"]), names(&["Body"]), 1)]
    );
}

/// Forty plates with 80 holes each on five layers, one of them named like a cut.
fn perforated(plates: usize) -> Vec<(String, String)> {
    let at = |plate: usize| (10.0 * (plate % 40) as f64, 25.0 * (plate / 40) as f64);
    let holes = |layer: usize| -> String {
        (0..plates)
            .flat_map(|plate| (0..16).map(move |n| (plate, n)))
            .map(|(plate, n)| {
                let (x, y) = at(plate);
                let (across, down) = ((n % 4) as f64, (n / 4 * 5 + layer) as f64);
                circle(x + 1.5 + 2.0 * across, y + 1.0 + 1.1 * down, 0.4)
            })
            .collect()
    };
    let outlines = (0..plates).map(at).map(|(x, y)| rect(x, y, 9.0, 23.0));
    [("Cut".to_owned(), holes(0))]
        .into_iter()
        .chain((1..5).map(|n| (format!("Layer {n}"), holes(n))))
        .chain([("Plates".to_owned(), outlines.collect())])
        .collect()
}

#[test]
fn thousands_of_shapes_beside_a_cut_layer_are_sorted_too() {
    let layers = perforated(40);
    let layers: Vec<_> = (layers.iter())
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let import = read(&layers);
    assert_eq!(holes(&import), [80; 40], "{:?}", import.warnings);
}
