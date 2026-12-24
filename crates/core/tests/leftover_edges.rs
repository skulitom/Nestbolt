//! A leftover's own edges: the distance kept from them, and how exports draw them.
use nestbolt_core::import::Options;
use nestbolt_core::project::{Library, Request, outcome};
use nestbolt_validator::{RigidTransform, Units, job};

/// A closed DXF outline on one layer.
fn ring(layer: &str, points: &[[f64; 2]]) -> String {
    (0..points.len())
        .map(|i| {
            let ([x0, y0], [x1, y1]) = (points[i], points[(i + 1) % points.len()]);
            format!("0\nLINE\n8\n{layer}\n10\n{x0}\n20\n{y0}\n11\n{x1}\n21\n{y1}\n")
        })
        .collect()
}

fn drawing(entities: &str) -> String {
    format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
    )
}

/// A 300 x 200 mm sheet without its top right 120 x 100 mm.
const ELL: [[f64; 2]; 6] = [
    [0.0, 0.0],
    [300.0, 0.0],
    [300.0, 100.0],
    [180.0, 100.0],
    [180.0, 200.0],
    [0.0, 200.0],
];

fn library() -> Library {
    let square = [[0.0, 0.0], [40.0, 0.0], [40.0, 40.0], [0.0, 40.0]];
    let hole = [[10.0, 10.0], [20.0, 10.0], [20.0, 20.0], [10.0, 20.0]];
    let plate = drawing(&(ring("CUT", &square) + &ring("CUT", &hole)));
    Library::import(
        &[
            ("plate.dxf".into(), plate),
            ("scrap.dxf".into(), drawing(&ring("SHEET", &ELL))),
        ],
        &Options::default(),
    )
    .unwrap()
}

fn request(margins: f64, edge_spacing: f64) -> Request {
    nestbolt_core::project::read_request(serde_json::json!({
        "parts": [{"id": "plate-1", "quantity": 1}],
        "sheets": [{"id": "leftover", "from_import": "scrap-sheet-1", "count": 1, "margins_mm": margins}],
        "spacing_mm": 3, "edge_spacing_mm": edge_spacing
    }))
    .unwrap()
}

/// One plate with its lower left corner at `at`.
fn layout(at: [f64; 2]) -> job::Layout {
    job::Layout {
        version: 1,
        units: Units::Mm,
        sheets: vec![job::Sheet {
            id: "sheet-0".into(),
            stock_id: "leftover".into(),
        }],
        placements: vec![job::Placement {
            part_id: "plate-1".into(),
            copy_index: 0,
            sheet_id: "sheet-0".into(),
            transform: RigidTransform {
                translation: at,
                ..Default::default()
            },
        }],
    }
}

#[test]
fn a_margin_that_misses_the_leftovers_own_edge_is_pointed_out() {
    let library = library();
    let said = |margins: f64, edge_spacing: f64, at: [f64; 2]| {
        let (job, _) = request(margins, edge_spacing).job(&library).unwrap();
        let layout = layout(at);
        let report = job::validate(&job, &layout).unwrap();
        (report.valid, outcome(&job, &layout, &report))
    };
    // 3 mm under the notch, 8 mm or more from everything else.
    let near = [200.0, 57.0];
    let (valid, text) = said(8.0, 0.0, near);
    assert!(valid);
    assert!(
        text.contains("1 part is closer than 8 mm to the edge of leftover"),
        "{text}"
    );
    let (valid, text) = said(8.0, 0.0, [200.0, 51.9]);
    assert!(valid && !text.contains("closer"), "{text}");
    // Edge spacing follows the outline, so such a layout is not valid.
    assert!(!said(0.0, 8.0, near).0);
}

#[test]
fn exports_draw_the_leftover_as_it_is() {
    let library = library();
    let request = request(0.0, 8.0);
    let layout = layout([20.0, 20.0]);
    for format in ["dxf", "svg"] {
        let text = library
            .export_sheet(&request, &layout, "sheet-0", format, Some(true))
            .unwrap();
        let back = Library::import(&[(format!("back.{format}"), text)], &Options::default());
        let back = back.unwrap();
        let sheet = &back.sheet_outlines[0];
        assert_eq!((sheet.width_mm, sheet.height_mm), (300.0, 200.0));
        let edges = nestbolt_validator::Footprint::from_polygons(
            &sheet.outline_mm,
            Units::Mm,
            RigidTransform::default(),
        )
        .unwrap();
        assert!((edges.area() - 48_000.0).abs() < 1e-3, "{format}");
        assert_eq!(back.parts.len(), 1);
    }
    // In a DXF the hole comes before the outer contour, which frees the part.
    let dxf = library
        .export_sheet(&request, &layout, "sheet-0", "dxf", None)
        .unwrap();
    let entities = dxf.split("\nENTITIES\n").nth(1).unwrap();
    let hole = entities.find("\n10\n30\n20\n30\n").unwrap();
    let outer = entities.find("\n10\n20\n20\n20\n").unwrap();
    assert!(hole < outer);
}
