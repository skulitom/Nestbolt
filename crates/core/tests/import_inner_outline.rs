//! Closed outlines inside a part that have further outlines inside: parts drawn in the waste of
//! a larger one, or marking that breaks one part up. The import says so, whatever colours and
//! layers it finds, and `around-holes` keeps the outline on the part.
use nestbolt_core::{
    import::{Import, ImportReport, Options, import_dxf, import_svg},
    project::{Library, SheetImport},
};

/// An entity: its kind, layer, colour number, and the pairs that place it.
fn entity(kind: &str, layer: &str, aci: Option<u8>, pairs: &[(u8, f64)]) -> String {
    let color = aci.map_or_else(String::new, |n| format!("62\n{n}\n"));
    let place: String = pairs.iter().map(|(k, v)| format!("{k}\n{v}\n")).collect();
    format!("0\n{kind}\n8\n{layer}\n{color}{place}")
}
fn circle(layer: &str, aci: Option<u8>, [x, y]: [f64; 2], r: f64) -> String {
    entity("CIRCLE", layer, aci, &[(10, x), (20, y), (40, r)])
}
fn line(layer: &str, aci: Option<u8>, a: [f64; 2], b: [f64; 2]) -> String {
    let ends = [(10, a[0]), (20, a[1]), (11, b[0]), (21, b[1])];
    entity("LINE", layer, aci, &ends)
}
/// A square around a point, as one closed polyline.
fn square(layer: &str, aci: Option<u8>, [x, y]: [f64; 2], half: f64) -> String {
    let corners = corners([x, y], half);
    let points = corners.iter().flat_map(|p| [(10, p[0]), (20, p[1])]);
    let pairs: Vec<_> = [(90, 4.0), (70, 1.0)].into_iter().chain(points).collect();
    entity("LWPOLYLINE", layer, aci, &pairs)
}
fn corners([x, y]: [f64; 2], h: f64) -> [[f64; 2]; 4] {
    [
        [x - h, y - h],
        [x + h, y - h],
        [x + h, y + h],
        [x - h, y + h],
    ]
}
/// The same square as four lines, each on a layer and in a colour of its own.
fn sides(on: [(&str, Option<u8>); 4], half: f64) -> String {
    let c = corners([0.0, 0.0], half);
    let side = |i: usize| line(on[i].0, on[i].1, c[i], c[(i + 1) % 4]);
    (0..4).map(side).collect()
}
fn drawing(entities: &str) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
}
fn read(entities: &str) -> Import {
    import_dxf(&drawing(entities), &Options::default()).unwrap()
}
fn engraving(entities: &str, names: &[&str]) -> Import {
    import_dxf(&drawing(entities), &engrave(names)).unwrap()
}
fn engrave(names: &[&str]) -> Options {
    Options {
        engrave_layers: Some(names.iter().map(|s| (*s).to_owned()).collect()),
        ..Options::default()
    }
}
/// What the import asks about: its outlines, the parts inside them, and how many `around-holes` takes.
type Asked = Option<(usize, usize, usize)>;
const fn around(outlines: usize, parts: usize, taken: usize) -> Asked {
    Some((outlines, parts, taken))
}
fn asks(report: &ImportReport) -> Asked {
    let found = report.outlines_around_parts.as_ref()?;
    Some((found.outlines, found.parts.len(), found.taken))
}
/// How many holes each part has, in order.
fn holes(import: &Import) -> Vec<usize> {
    let mut holes: Vec<_> = import.parts.iter().map(|p| p.holes.len()).collect();
    holes.sort_unstable();
    holes
}
/// The engraving layers of all marks on the parts.
fn marks(import: &Import) -> Vec<&str> {
    let artwork = import.parts.iter().filter_map(|p| p.artwork.as_ref());
    let elements = artwork.flat_map(|a| &a.elements);
    elements.filter_map(|e| e.layer.as_deref()).collect()
}
const AROUND: &str = "ENGRAVE-AROUND-HOLES";

/// Flanges as shops draw them: a bore, bolt holes, and a square for marking around some of them,
/// in every way that its lines can be drawn. One answer to what the import says makes each one part.
#[test]
fn a_flange_with_a_square_around_its_holes_is_one_part_after_one_answer() {
    let red = Some(1);
    let mut flange = circle("0", None, [0.0, 0.0], 365.0) + &circle("0", None, [0.0, 0.0], 120.0);
    for i in 0..12 {
        let (sin, cos) = (f64::from(i) * std::f64::consts::PI / 6.0).sin_cos();
        flange += &circle("0", None, [352.0 * cos, 352.0 * sin], 6.25);
    }
    let inner = |aci| -> String {
        let bolts = [
            [130.0, 130.0],
            [-130.0, 130.0],
            [-130.0, -130.0],
            [130.0, -130.0],
        ];
        bolts.iter().map(|&p| circle("0", aci, p, 6.25)).collect()
    };
    let whole = |layer, aci| square(layer, aci, [0.0, 0.0], 210.0);
    let lines = |colors: [Option<u8>; 4]| sides(colors.map(|c| ("0", c)), 210.0);
    let (color, layer, outline) = ("aci:1", "MARK", "around-holes");
    let kinds = [
        ("red polyline", whole("0", red), color),
        ("red lines", lines([red; 4]), color),
        ("first side white", lines([None, red, red, red]), outline),
        ("second side white", lines([red, None, red, red]), outline),
        ("last side white", lines([red, red, red, None]), outline),
        (
            "red over white",
            whole("0", None) + &whole("0", red),
            outline,
        ),
        (
            "white over red",
            whole("0", red) + &whole("0", None),
            outline,
        ),
        (
            "red over white lines",
            lines([None; 4]) + &lines([red; 4]),
            outline,
        ),
        (
            "white over red lines",
            lines([red; 4]) + &lines([None; 4]),
            outline,
        ),
        ("same colour", whole("0", None), outline),
        ("colour 0", whole("0", Some(0)), outline),
        ("layer MARK", whole("MARK", red), layer),
        ("layer HOLES", whole("HOLES", red), outline),
        (
            "white over layer MARK",
            whole("MARK", red) + &whole("0", None),
            outline,
        ),
        (
            "sides on two layers",
            sides([("0", red), ("0", red), ("L1", red), ("L1", red)], 210.0),
            color,
        ),
        (
            "touching the bolt holes",
            square("0", red, [0.0, 0.0], 136.25),
            color,
        ),
    ];
    for (kind, mark, offered) in kinds {
        for entities in [
            flange.clone() + &inner(None) + &mark,
            mark.clone() + &flange + &inner(None),
        ] {
            let import = read(&entities);
            assert!(import.parts.len() > 1, "{kind}");
            let report = &import.report;
            let own = report.splitting_colors.iter().filter(|c| !c.shared);
            let colors = own.map(|c| &*c.color);
            let layers = report.holes_from_other_layers.iter();
            let parts = asks(report).map(|found| {
                assert_eq!(found, (1, import.parts.len() - 1, 1), "{kind}");
                outline
            });
            let says: Vec<_> = (colors.chain(layers.map(|l| &*l.layers[0])))
                .chain(parts)
                .collect();
            assert_eq!(
                (&says[..], report.notes().len()),
                (&[offered][..], 1),
                "{kind}"
            );
            let answered = engraving(&entities, &[offered]);
            assert_eq!(
                (answered.parts.len(), holes(&answered)),
                (1, vec![17]),
                "{kind}"
            );
            assert!(!marks(&answered).is_empty(), "{kind}");
            assert_eq!(answered.report.notes(), [""; 0], "{kind}");
        }
    }
    // Bolt holes in the colour of the square: engraving that colour would not cut them, and says so.
    let entities = flange.clone() + &inner(red) + &whole("0", red);
    let found = &read(&entities).report.splitting_colors[0];
    assert_eq!((found.outlines, found.holes, found.shared), (1, 4, false));
    assert_eq!(holes(&engraving(&entities, &[color])), [13]);
    assert_eq!(holes(&engraving(&entities, &[outline])), [17]);
    // A square that does not close, or that another line goes on from, stops a library and says where.
    let c = corners([0.0, 0.0], 210.0);
    let open = line("0", red, [c[0][0] + 0.5, c[0][1]], c[1])
        + &(1..4)
            .map(|i| line("0", red, c[i], c[(i + 1) % 4]))
            .collect::<String>();
    let forked = lines([red; 4]) + &line("0", red, c[0], [-220.0, -220.0]);
    for mark in [open, forked] {
        let text = drawing(&(flange.clone() + &inner(None) + &mark));
        for options in [Options::default(), engrave(&[outline])] {
            let error = Library::import(&[("a.dxf".into(), text.clone())], &options).unwrap_err();
            assert!(
                format!("{error:#}").contains("open path from (-"),
                "{error:#}"
            );
        }
    }
}

/// What the import says, and when it does not ask.
#[test]
fn outlines_around_parts_are_counted_when_nothing_tells_them_apart() {
    let at = |x: f64| [x, 0.0];
    let plate = |x| square("0", None, at(x), 50.0);
    let window = |x| square("0", None, at(x), 30.0);
    let part = |x| square("0", None, at(x), 10.0);
    let one = plate(0.0) + &window(0.0) + &part(0.0);
    let import = read(&one);
    // What is cut stays as it was: small parts are drawn in the waste of large ones too.
    assert_eq!(
        (holes(&import), import.warnings.len()),
        (vec![0, 1], import.report.entries.len())
    );
    assert_eq!(asks(&import.report), around(1, 1, 1));
    assert_eq!(
        import.report.notes(),
        [
            "1 closed shape (part-2) lies inside a hole of another part and became a part of its own. If the outline around it is marking, engraving or a countersink, name \"around-holes\" for engraving (--engrave-layers, or engrave_layers in MCP). If the parts are drawn inside one border, delete the border in the drawing or choose the layers or colours to cut"
        ]
    );
    let two = one.clone() + &plate(200.0) + &window(200.0) + &part(185.0) + &part(215.0);
    let import = read(&two);
    assert_eq!(asks(&import.report), around(2, 3, 2));
    assert_eq!(
        import.report.notes(),
        [
            "3 closed shapes (part-2, part-4, part-5) lie inside holes of other parts and became parts of their own. If the outlines around them are marking, engraving or a countersink, name \"around-holes\" for engraving (--engrave-layers, or engrave_layers in MCP), which takes all 2 outlines of this kind in the drawing. If only some are marking, give the marking a layer or colour of its own. If the parts are drawn inside one border, delete the border in the drawing or choose the layers or colours to cut"
        ]
    );
    let bores: String = (0..10)
        .map(|i| circle("0", None, [5.0 * f64::from(i) - 22.5, 0.0], 2.0))
        .collect();
    let note = &read(&(plate(0.0) + &window(0.0) + &bores)).report.notes()[0];
    assert!(note.starts_with("10 closed shapes (part-2, part-3, part-4, part-5, part-6, part-7, part-8, part-9 and 2 more) lie inside a hole of another part and became parts of their own. If the outline around them is "));

    let asked = |entities: &str, options: &Options| {
        asks(&import_dxf(&drawing(entities), options).unwrap().report)
    };
    let automatic = Options::default();
    // Plain holes, and what its own colour or layer tells: those have questions of their own.
    for quiet in [
        plate(0.0) + &window(0.0),
        plate(0.0) + &square("0", Some(1), at(0.0), 30.0) + &part(0.0),
        plate(0.0) + &square("MARK", None, at(0.0), 30.0) + &part(0.0),
        square("SHEET", None, at(0.0), 50.0)
            + &square("SHEET", None, at(0.0), 30.0)
            + &square("SHEET", None, at(0.0), 10.0),
    ] {
        assert_eq!(asked(&quiet, &automatic), None, "{quiet}");
    }
    // A colour or a layer that parts are drawn in too helps nobody, nor does one that is cut by its name.
    let red = plate(200.0) + &square("0", Some(1), at(200.0), 30.0) + &part(200.0);
    let red_part = square("0", Some(1), at(400.0), 40.0);
    assert_eq!(
        asked(&(red.clone() + &red_part), &automatic),
        around(1, 1, 1)
    );
    let marked = plate(0.0) + &square("MARK", None, at(0.0), 30.0) + &part(0.0);
    let beside = marked + &square("MARK", None, at(400.0), 40.0);
    assert_eq!(asked(&beside, &automatic), around(1, 1, 1));
    for (outer, inner) in [("0", "HOLES"), ("CUT", "CUT inside")] {
        let named = square(outer, None, at(0.0), 50.0)
            + &square(inner, Some(1), at(0.0), 30.0)
            + &square(outer, None, at(0.0), 10.0);
        assert_eq!(asked(&named, &automatic), around(1, 1, 1), "{inner}");
    }
    // Marking that its own colour or layer tells apart keeps that question, also beside a part in
    // the waste of another one, which is asked about by itself. The word would take both.
    for (layer, color, name) in [("0", Some(1), "aci:1"), ("MARK", None, "MARK")] {
        let marked = plate(200.0) + &square(layer, color, at(200.0), 30.0) + &part(200.0);
        let both = one.clone() + &marked;
        let report = read(&both).report;
        let colors = report
            .splitting_colors
            .iter()
            .map(|c| (&c.color, c.outlines));
        let layers = (report.holes_from_other_layers.iter()).map(|l| (&l.layers[0], l.holes));
        let told: Vec<_> = colors.chain(layers).collect();
        assert_eq!(told, [(&name.to_owned(), 1)]);
        assert_eq!(asks(&report), around(1, 1, 2));
        assert_eq!(
            report.outlines_around_parts.as_ref().unwrap().parts,
            ["part-2"]
        );
        let notes = report.notes();
        assert!(
            notes.len() == 2
                && notes[0].contains(name)
                && notes[1].contains("takes all 2 outlines")
        );
        let import = engraving(&both, &[name]);
        assert_eq!(
            (holes(&import), asks(&import.report)),
            (vec![0, 1, 1], around(1, 1, 1))
        );
    }
    // A pocket on a layer of its own stays with its layer, and a frame on a layer that parts are on does not.
    let pocket = |x, half| square("POCKET", None, at(x), half);
    let pockets =
        plate(600.0) + &pocket(600.0, 30.0) + &plate(800.0) + &pocket(800.0, 30.0) + &part(800.0);
    for (beside, asked_about, holes) in [
        ("", around(1, 1, 2), 2),
        (&*pocket(1000.0, 40.0), around(2, 2, 2), 1),
    ] {
        let report = read(&(one.clone() + &pockets + beside)).report;
        assert_eq!(asks(&report), asked_about);
        assert_eq!(report.holes_from_other_layers.unwrap().holes, holes);
    }

    // Somebody who chose what is cut knows, a sheet has no parts, and an SVG drawing is never asked about.
    let listed = Options {
        layers: Some(vec!["0".into()]),
        ..Options::default()
    };
    let coloured = Options {
        colors: Some(vec!["7".into()]),
        ..Options::default()
    };
    assert_eq!((asked(&one, &listed), asked(&one, &coloured)), (None, None));
    let sheet = SheetImport::read("s.dxf", &drawing(&one), &automatic).unwrap();
    assert_eq!(asks(&sheet.imports[0].report), None);
    let svg = r##"<svg width="100mm" height="100mm" viewBox="0 0 100 100" fill="none" stroke="#000"><path d="M0 0h100v100h-100z"/><path d="M20 20h60v60h-60z"/><path d="M40 40h20v20h-20z"/></svg>"##;
    for options in [automatic, engrave(&["around-holes"])] {
        let import = import_svg(svg, &options).unwrap();
        assert_eq!((import.parts.len(), asks(&import.report)), (2, None));
    }
}

/// `around-holes` takes the outlines around something inside a part, and nothing else.
#[test]
fn around_holes_keeps_parts_and_plain_holes() {
    let at = |x: f64, y: f64| [x, y];
    let plate = square("0", None, [0.0, 0.0], 50.0);
    // Two frames in each other around a bore, a plain hole in the colour of the frames, a mark that
    // is open, and another plate with a hole.
    let frames =
        square("0", None, at(-15.0, 0.0), 30.0) + &square("0", Some(1), at(-15.0, 0.0), 28.0);
    let bore = circle("0", None, at(-15.0, 0.0), 5.0);
    let plain = square("0", Some(1), at(35.0, 0.0), 5.0);
    let other =
        square("0", Some(1), at(200.0, 0.0), 50.0) + &circle("0", Some(1), at(200.0, 0.0), 9.0);
    let entities = plate.clone() + &frames + &bore + &plain + &other;
    let import = engraving(&entities, &["around-holes"]);
    assert_eq!(
        (holes(&import), marks(&import)),
        (vec![1, 2], vec![AROUND; 2])
    );
    assert_eq!(asks(&import.report), None);
    assert_eq!(import.warnings.len(), 1); // that the marks move with their part
    // Each part keeps the colours of its own lines.
    let colors = |i: usize| {
        import.parts[i]
            .artwork
            .as_ref()
            .unwrap()
            .contour_colors
            .join(" ")
    };
    assert_eq!(
        [colors(0), colors(1)],
        ["#000000 #000000 #ff0000", "#ff0000 #ff0000"]
    );

    // With open lines engraved as well, a frame of lines, drawn twice, is still engraved once.
    let loose = sides(
        [("0", None), ("0", Some(1)), ("0", None), ("0", None)],
        30.0,
    );
    let mark = line("0", None, at(40.0, -5.0), at(40.0, 5.0));
    let entities = plate.clone() + &loose + &loose + &circle("0", None, [0.0, 0.0], 5.0) + &mark;
    let import = engraving(&entities, &["open", "Around-Holes"]);
    let mut on = marks(&import);
    on.sort_unstable();
    assert_eq!(
        (holes(&import), on),
        (vec![1], vec![AROUND, "ENGRAVE-OPEN"])
    );
    // Laser software runs one step for each colour.
    let elements = &import.parts[0].artwork.as_ref().unwrap().elements;
    let stroke = |i: usize| elements[i].svg.split("stroke=\"").nth(1).map(|s| &s[..7]);
    assert!(stroke(0).is_some() && stroke(0) != stroke(1));

    // A frame drawn twice, not quite in one place, so that the two cross each other.
    let twice: String = [0.0, 0.05]
        .iter()
        .map(|d| square("0", None, [*d, *d], 30.0))
        .collect();
    let marked = plate.clone() + &twice + &circle("0", None, [0.0, 0.0], 5.0);
    let import = engraving(&marked, &["around-holes"]);
    assert_eq!((holes(&import), marks(&import)), (vec![1], vec![AROUND; 2]));
    assert_eq!(import.report.notes(), [""; 0]);
    // However often that takes, a plate in a stock outline of the same drawing is no marking.
    let sheet = square("SHEET", None, [0.0, 0.0], 90.0);
    let stocked = engraving(&(sheet + &marked), &["around-holes"]);
    let sizes = (stocked.parts.iter()).map(|p| (p.bounds[2] - p.bounds[0]).round());
    assert_eq!(sizes.collect::<Vec<_>>(), [180.0, 10.0]);
    // A ring in the waste of a part is engraved with the part's hole, and what lies in the ring is a hole.
    let ring = circle("0", None, [0.0, 0.0], 25.0) + &circle("0", None, [0.0, 0.0], 20.0);
    let waste = square("0", None, [0.0, 0.0], 30.0) + &ring + &circle("0", None, [0.0, 0.0], 5.0);
    let import = engraving(&(plate.clone() + &waste), &["around-holes"]);
    assert_eq!((holes(&import), marks(&import)), (vec![1], vec![AROUND; 3]));

    // A circle through the bolt holes is no hole either, though it cannot be engraved across them.
    let bolts: String = [(30.0, 0.0), (0.0, 30.0), (-30.0, 0.0), (0.0, -30.0)]
        .iter()
        .map(|&(x, y)| circle("0", None, [x, y], 4.0))
        .collect();
    let pitch = circle("0", None, [0.0, 0.0], 30.0);
    let entities = plate.clone() + &pitch + &bolts;
    assert!(read(&entities).parts.len() > 1);
    let import = engraving(&entities, &["around-holes"]);
    assert_eq!((holes(&import), marks(&import).len()), (vec![4], 0));
    assert_eq!(
        import.warnings,
        [
            "1 outline around holes touches what is cut, so it is neither cut nor engraved and is left out of the files"
        ]
    );
    assert_eq!(import.report.entries.len(), 1);
    let second = pitch.replace("40\n30\n", "40\n31\n");
    let import = engraving(&(entities + &second), &["around-holes"]);
    assert!(
        import.warnings[0].starts_with("2 outlines around holes touch what is cut, so they are ")
    );
}

/// The word needs no layer of that name, and another name still does.
#[test]
fn a_library_takes_around_holes_for_all_its_drawings() {
    let flange = drawing(
        &(square("0", None, [0.0, 0.0], 50.0)
            + &square("0", None, [0.0, 0.0], 30.0)
            + &circle("0", None, [0.0, 0.0], 5.0)),
    );
    let plain = drawing(&square("0", None, [0.0, 0.0], 40.0));
    let files = [("a.dxf".to_owned(), flange), ("b.dxf".to_owned(), plain)];
    let library = Library::import(&files, &Options::default()).unwrap();
    assert!(
        library
            .warnings
            .iter()
            .any(|w| w.starts_with("a.dxf: 1 closed shape (a-2) lies inside a hole"))
    );
    let library = Library::import(&files, &engrave(&["around-holes"])).unwrap();
    assert_eq!(library.parts.len(), 2);
    let error = Library::import(&files, &engrave(&["around-hole"])).unwrap_err();
    assert!(format!("{error:#}").contains("unknown engraving layer or colour \"around-hole\""));
}
