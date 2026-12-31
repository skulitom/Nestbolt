//! A drawn left side gives the right one, with its pockets, holes and lettering.
#![cfg(feature = "search")]
use nestbolt_core::{
    import::Options,
    project::{Library, Request, SheetImport},
};

/// `(code, value)` pairs as a DXF.
fn dxf(pairs: &[(i32, String)]) -> String {
    pairs
        .iter()
        .map(|(code, value)| format!("{code}\n{value}\n"))
        .collect()
}

fn entity(kind: &str, layer: &str, codes: &[(i32, f64)]) -> Vec<(i32, String)> {
    [(0, kind.to_owned()), (8, layer.to_owned())]
        .into_iter()
        .chain(codes.iter().map(|(c, v)| (*c, v.to_string())))
        .collect()
}

/// A 100 × 60 side with a pocket in blue, two shelf pins in green on its left and a label.
fn side(pocket: u8, drill: u8) -> String {
    let word = |c: i32, v: &str| (c, v.to_owned());
    let mut p = vec![
        word(0, "SECTION"),
        word(2, "HEADER"),
        word(9, "$INSUNITS"),
        word(70, "4"),
        word(0, "ENDSEC"),
        word(0, "SECTION"),
        word(2, "TABLES"),
        word(0, "TABLE"),
        word(2, "LAYER"),
        word(70, "4"),
    ];
    for (name, color) in [
        ("CUT", 7),
        ("POCKET", pocket),
        ("DRILL", drill),
        ("LABEL", 1),
    ] {
        p.extend([word(0, "LAYER"), word(2, name), word(70, "0")]);
        p.extend([(62, color.to_string()), word(6, "CONTINUOUS")]);
    }
    p.extend([
        word(0, "ENDTAB"),
        word(0, "ENDSEC"),
        word(0, "SECTION"),
        word(2, "ENTITIES"),
    ]);
    let mut lines = |layer: &str, points: &[[f64; 2]]| {
        for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
            p.extend(entity(
                "LINE",
                layer,
                &[(10, a[0]), (20, a[1]), (11, b[0]), (21, b[1])],
            ));
        }
    };
    lines(
        "CUT",
        &[
            [0.0, 0.0],
            [80.0, 0.0],
            [80.0, 10.0],
            [100.0, 10.0],
            [100.0, 60.0],
            [0.0, 60.0],
        ],
    );
    lines(
        "POCKET",
        &[[5.0, 20.0], [15.0, 20.0], [15.0, 55.0], [5.0, 55.0]],
    );
    for y in [25.0, 45.0] {
        p.extend(entity("CIRCLE", "DRILL", &[(10, 25.0), (20, y), (40, 2.5)]));
    }
    p.extend(entity(
        "TEXT",
        "LABEL",
        &[(10, 40.0), (20, 30.0), (40, 8.0)],
    ));
    p.extend([word(1, "LEFT"), word(0, "ENDSEC"), word(0, "EOF")]);
    dxf(&p)
}

fn options(mirrored: &[&str]) -> Options {
    let list = |names: &[&str]| Some(names.iter().map(|n| n.to_string()).collect());
    Options {
        layers: list(&["CUT"]),
        engrave_layers: list(&["POCKET", "DRILL", "LABEL"]),
        mirrored_copies: list(mirrored),
        ..Options::default()
    }
}

type Entities = Vec<(String, String, f64, f64)>;

/// `(layer, kind, x, y)` of the entities in an export, and each layer's colour number.
fn read(text: &str) -> (Entities, Vec<(String, i32)>) {
    let lines: Vec<_> = text.lines().map(str::trim).collect();
    let (mut entities, mut layers) = (vec![], vec![]);
    let mut record: Vec<(&str, &str)> = vec![];
    let mut finish = |record: &[(&str, &str)]| {
        let get = |code: &str| record.iter().find(|r| r.0 == code).map(|r| r.1);
        match get("0") {
            Some("LAYER") => layers.push((
                get("2").unwrap().to_owned(),
                get("62").unwrap().parse().unwrap(),
            )),
            Some(kind) if get("8").is_some() && get("10").is_some() => entities.push((
                get("8").unwrap().to_owned(),
                kind.to_owned(),
                get("10").unwrap().parse().unwrap(),
                get("20").unwrap().parse().unwrap(),
            )),
            _ => {}
        }
    };
    for pair in lines.as_chunks::<2>().0 {
        if pair[0] == "0" {
            finish(&record);
            record.clear();
        }
        record.push((pair[0], pair[1]));
    }
    finish(&record);
    (entities, layers)
}

fn nested(files: &[(String, String)], options: &Options) -> String {
    let library = Library::import(files, options).unwrap();
    let request: Request = serde_json::from_value(serde_json::json!({
        "parts": library.parts.iter()
            .map(|p| serde_json::json!({"id": p.id, "rotations": {"kind": "list", "degrees": [0]}}))
            .collect::<Vec<_>>(),
        "sheets": [{"width_mm": 110, "height_mm": 70, "margins_mm": {"left": 0, "right": 0, "bottom": 0, "top": 0}}],
    }))
    .unwrap();
    let (job, curves) = request.job(&library).unwrap();
    let layout: nestbolt_validator::job::Layout = serde_json::from_value(serde_json::json!({
        "version": 1,
        "units": "mm",
        "sheets": [{"id": "sheet-0", "stock_id": job.stocks[0].id}],
        "placements": [{"part_id": library.parts.last().unwrap().id, "copy_index": 0, "sheet_id": "sheet-0",
            "transform": {"translation": [0, 0], "rotation_radians": 0, "mirrored": false}}],
    }))
    .unwrap();
    nestbolt_core::export::dxf(
        &job,
        &layout,
        "sheet-0",
        &curves,
        nestbolt_core::export::Options {
            sheet_outline: false,
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn a_mirrored_copy_has_its_pockets_and_round_holes_on_the_other_side() {
    let files = [("side.dxf".to_owned(), side(5, 3))];
    let library = Library::import(&files, &options(&["side-1"])).unwrap();
    let ids: Vec<_> = library.parts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["side-1", "side-1-mirrored"]);
    let [left, right] = &library.parts[..] else {
        unreachable!()
    };
    assert_eq!(left.bounds_mm, right.bounds_mm);
    // The notch is at the bottom right of the left side, and at the bottom left of the right one.
    let has = |part: &nestbolt_core::project::LibraryPart, x: f64| {
        (part.polygon.outer.iter()).any(|p| (p[0] - x).abs() < 1e-9 && (p[1] - 10.0).abs() < 1e-9)
    };
    assert!(has(left, 80.0) && !has(left, 20.0));
    assert!(has(right, 20.0) && !has(right, 80.0));
    assert!(nestbolt_core::curves::signed_area(&right.polygon.outer) > 0.0);

    // It is stored and loaded as any other part, and its marks are where they belong.
    let text = serde_json::to_string(&library).unwrap();
    let loaded: Library = serde_json::from_str(&text).unwrap();
    assert_eq!(serde_json::to_string(&loaded).unwrap(), text);
    let (entities, _) = read(&nested(&files, &options(&["side-1"])));
    let mut holes: Vec<_> = (entities.iter())
        .filter(|e| e.0 == "DRILL")
        .map(|e| (e.1.as_str(), e.2.round(), e.3.round()))
        .collect();
    holes.sort_by(|a, b| a.2.total_cmp(&b.2));
    assert_eq!(holes, [("CIRCLE", 75.0, 25.0), ("CIRCLE", 75.0, 45.0)]);
    assert!((entities.iter().filter(|e| e.0 == "POCKET")).all(|e| (85.0..=95.0).contains(&e.2)));
    assert_eq!(entities.iter().filter(|e| e.0 == "POCKET").count(), 4);

    let error = Library::import(&files, &options(&["side-2"])).unwrap_err();
    assert!(
        error.to_string().contains("these files have: side-1"),
        "{error}"
    );
}

#[test]
fn lettering_on_a_mirrored_copy_stays_readable_in_its_place() {
    for live in [false, true] {
        let mut wanted = options(&["side-1"]);
        wanted.live_text = live;
        let files = [("side.dxf".to_owned(), side(5, 3))];
        let library = Library::import(&files, &wanted).unwrap();
        let label = |part: usize| {
            let artwork = library.parts[part].artwork.as_ref().unwrap();
            let element = (artwork.elements.iter())
                .find(|e| e.layer.as_deref() == Some("LABEL"))
                .unwrap();
            assert_eq!(element.lettering, !live);
            element.clone()
        };
        let [a, b, c, d, ..] = label(1).transform;
        // Turned over, the part has its label the same way round as before.
        let [oa, ob, oc, od, ..] = label(0).transform;
        assert_eq!((a, b, c, d), (oa, ob, oc, od), "live: {live}");
        if live {
            assert!(label(1).svg.contains("text-anchor=\"end\""));
            assert!((label(1).transform[4] - 60.0).abs() < 1e-9);
        }
    }
}

#[test]
fn layers_keep_their_colours_and_never_get_each_others() {
    let color = |text: &str, layer: &str| {
        let (_, layers) = read(text);
        layers.iter().find(|l| l.0 == layer).unwrap().1
    };
    // Blue is for shared cuts, so the pocket gets another, but not the drill's green.
    let text = nested(&[("side.dxf".into(), side(5, 3))], &options(&[]));
    assert_eq!(color(&text, "DRILL"), 3);
    assert_ne!(color(&text, "POCKET"), 3);
    // Magenta and yellow both stay.
    let text = nested(&[("side.dxf".into(), side(6, 2))], &options(&[]));
    assert_eq!((color(&text, "POCKET"), color(&text, "DRILL")), (6, 2));
    // Two files with the colours the other way round: each layer has one in all of them.
    let files = [("a.dxf".into(), side(6, 2)), ("b.dxf".into(), side(2, 6))];
    let library = Library::import(&files, &options(&[])).unwrap();
    let mut colors =
        std::collections::BTreeMap::<String, std::collections::BTreeSet<String>>::new();
    for element in library
        .parts
        .iter()
        .flat_map(|p| &p.artwork.as_ref().unwrap().elements)
    {
        let color = element.svg.split("stroke=\"").nth(1).unwrap()[..7].to_owned();
        colors
            .entry(element.layer.clone().unwrap())
            .or_default()
            .insert(color);
    }
    assert!(colors.values().all(|c| c.len() == 1), "{colors:?}");
    assert_ne!(colors["POCKET"], colors["DRILL"]);
}

#[test]
fn drawn_sheets_stay_as_they_are_beside_a_mirrored_copy() {
    // Two parts on an L-shaped leftover, and one part on a leftover of its own.
    let files = [
        (
            "plate.svg".to_owned(),
            r#"<svg width="600mm" viewBox="0 0 600 300"><g id="SHEET"><path d="M0 0H600V300H200V200H0Z"/></g>
            <g id="CUT"><path d="M20 20H80V40H40V70H20Z"/><path d="M120 20H180V40H140V70H120Z"/></g></svg>"#
                .to_owned(),
        ),
        (
            "rest.svg".to_owned(),
            r#"<svg width="300mm" viewBox="0 0 300 200"><g id="SHEET"><path d="M0 0H300V200H90Z"/></g>
            <g id="CUT"><path d="M120 20H180V40H140V70H120Z"/></g></svg>"#
                .to_owned(),
        ),
    ];
    for sheet_layers in [None, Some(vec!["SHEET".to_owned()])] {
        let wanted = |mirrored: &[&str]| Options {
            layers: None,
            engrave_layers: None,
            sheet_layers: sheet_layers.clone(),
            ..options(mirrored)
        };
        let sheets = |outlines: &[_]| serde_json::to_value(outlines).unwrap();
        let drawn = Library::import(&files, &wanted(&[])).unwrap();
        assert_eq!((drawn.parts.len(), drawn.sheet_outlines.len()), (3, 2));
        for id in ["plate-1", "plate-2", "rest-1"] {
            let library = Library::import(&files, &wanted(&[id])).unwrap();
            assert_eq!(library.parts.len(), 4, "{id}");
            assert_eq!(library.warnings, drawn.warnings, "{id}");
            assert_eq!(
                sheets(&library.sheet_outlines),
                sheets(&drawn.sheet_outlines),
                "{id}"
            );
        }
        // The sheet of one file by itself, with the options its parts were imported with.
        let (name, text) = &files[0];
        let sheet = SheetImport::read(name, text, &wanted(&["plate-1"])).unwrap();
        assert_eq!(sheets(&sheet.outlines), sheets(&drawn.sheet_outlines[..1]));
    }
}
