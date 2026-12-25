//! Rolls: parts are packed from the end of a roll, and everything that is said and written of a
//! layout is about the piece that is cut off it.
use nestbolt_core::{
    clock::Timing,
    offcut::{OffcutMode, Options as OffcutOptions, for_request as offcuts},
    project::{CutOff, CuttingReport, Library, Request, cut_off_note, outcome, read_request},
    quote,
    sheets::{Options, SheetResult},
};
use serde_json::{Value, json};

/// A pattern piece of 90 × 200 mm. Two lie side by side on a roll of 200 mm.
fn library() -> Library {
    let text = r#"<svg xmlns="http://www.w3.org/2000/svg" width="90mm" height="200mm" viewBox="0 0 90 200"><rect width="90" height="200"/></svg>"#;
    Library::import(&[("piece.svg".into(), text.into())], &Default::default()).unwrap()
}

fn request(quantity: u32, sheets: Value) -> Request {
    read_request(json!({
        "parts": [{"id": "piece-1", "quantity": quantity, "rotations": [0, 180]}],
        "sheets": sheets, "spacing_mm": 2, "edge_spacing_mm": 1
    }))
    .unwrap()
}

fn nest(library: &Library, request: &Request) -> anyhow::Result<(SheetResult, CuttingReport)> {
    let options = Options {
        seconds: 1.0,
        timing: Timing::Work,
        time_limit: Some(300.0),
        ..Default::default()
    };
    request.prepare(library)?.optimize(options, |_, _| {})
}

#[test]
fn a_roll_is_used_from_its_end_and_the_report_says_how_much_to_cut_off() {
    let library = library();
    let request = request(
        8,
        json!([{"id": "denim", "width_mm": 200, "roll": true, "margins_mm": 5}]),
    );
    let (result, report) = nest(&library, &request).unwrap();
    assert!(report.validation.valid);
    // Four rows of 200 mm with 2 mm between them, and 6 mm at both ends.
    let [
        CutOff {
            sheet_id,
            width_mm,
            length_mm,
        },
    ] = &report.cut_off[..]
    else {
        panic!("{:?}", report.cut_off);
    };
    assert_eq!((sheet_id.as_str(), *width_mm), ("sheet-0", 200.0));
    assert!((818.0..819.0).contains(length_mm), "{length_mm}");
    assert_eq!(cut_off_note(&report.cut_off), " Cut 0.82 m off the roll.");

    // The figures are of that piece, and none of it is left over.
    let metrics = report.validation.metrics.as_ref().unwrap();
    assert!((metrics.full_stock_area - 200.0 * length_mm).abs() < 1.0);
    assert!(metrics.utilization > 0.87, "{}", metrics.utilization);
    let same = result.validation.metrics.as_ref().unwrap();
    assert_eq!(same.full_stock_area, metrics.full_stock_area);
    let prepared = request.prepare(&library).unwrap();
    let job = prepared.job_for(&result.layout).unwrap();
    let words = outcome(&job, &result.layout, &result.validation);
    assert!(
        words.starts_with("All 8 parts are on 1 sheet of 200 × 81"),
        "{words}"
    );
    assert!(!words.contains("offcut"), "{words}");

    // So is all that is made of the layout, from the request as it was given.
    let again = request.cutting_report(&library, &result.layout).unwrap();
    assert!(again.validation.valid);
    assert_eq!(again.cut_off, report.cut_off);
    let svg = library
        .export_sheet(&request, &result.layout, "sheet-0", "svg", Some(true))
        .unwrap();
    assert!(
        svg.contains("width=\"200mm\" height=\"81"),
        "{}",
        &svg[..300]
    );
    let page = library
        .job_sheet(&request, &result.layout, &Default::default())
        .unwrap();
    assert!(page.contains("denim, cut off the roll"), "{page}");
    for mode in [OffcutMode::Rectangular, OffcutMode::Exact] {
        let options = OffcutOptions {
            mode,
            ..Default::default()
        };
        let left = offcuts(&request, &library, &result.layout, None, options).unwrap();
        assert!(left.remnants.iter().all(|r| r.height_mm < 820.0));
    }
    let pricing = quote::Pricing {
        material_cost_per_m2: Some(10.0),
        ..Default::default()
    };
    let cost = quote::for_request(&request, &library, &result.layout, &pricing).unwrap();
    let material = serde_json::to_value(&cost).unwrap().to_string();
    assert!(material.contains("1.6"), "{material}");
}

#[test]
fn a_roll_that_is_too_short_gives_one_piece_after_the_other() {
    let library = library();
    // Room for two rows on each.
    let request = request(
        6,
        json!([{"width_mm": 200, "height_mm": 450, "roll": true, "margins_mm": 5}]),
    );
    let (result, report) = nest(&library, &request).unwrap();
    assert_eq!(result.layout.sheets.len(), 2);
    let mut lengths: Vec<f64> = report.cut_off.iter().map(|c| c.length_mm.round()).collect();
    lengths.sort_by(f64::total_cmp);
    assert_eq!(lengths, [212.0, 414.0]);
    assert!(
        request
            .cutting_report(&library, &result.layout)
            .unwrap()
            .validation
            .valid
    );
}

#[test]
fn a_roll_that_lacks_room_says_what_is_missing_of_the_piece_that_is_cut_off() {
    let library = library();
    let mut request = request(
        6,
        json!([{"width_mm": 200, "height_mm": 450, "count": 1, "roll": true, "margins_mm": 5}]),
    );
    request.allow_missing = true;
    let (result, report) = nest(&library, &request).unwrap();
    assert_eq!(result.layout.placements.len(), 4);
    let missing = report.missing.as_ref().unwrap();
    assert!((missing.metrics.full_stock_area - 200.0 * report.cut_off[0].length_mm).abs() < 1.0);
    assert!(report.cuttable().is_ok());
}

#[test]
fn a_piece_that_is_cut_off_already_is_not_cut_off_again() {
    let library = library();
    let mut request = request(4, json!([{"width_mm": 200, "roll": true, "margins_mm": 5}]));
    let (first, _) = nest(&library, &request).unwrap();
    // Two more are wanted after that piece was cut.
    request.parts[0].quantity = 6;
    request.keep = Some(first.layout.clone());
    request.cut_sheets = vec!["sheet-0".into()];
    let (result, report) = nest(&library, &request).unwrap();
    assert!(report.validation.valid);
    assert_eq!(result.layout.sheets.len(), 2);
    let [piece] = &report.cut_off[..] else {
        panic!("{:?}", report.cut_off);
    };
    assert_eq!(
        (piece.sheet_id.as_str(), piece.length_mm.round()),
        ("sheet-1", 212.0)
    );
}

#[test]
fn beside_a_sheet_that_does_not_hold_everything_the_parts_are_still_at_the_end_of_the_roll() {
    let library = library();
    let sheet = json!({"id": "plate", "width_mm": 300, "height_mm": 210, "count": 1});
    let roll = json!({"id": "denim", "width_mm": 200, "roll": true, "margins_mm": 5});
    let lengths = |quantity: u32, sheets: Value| {
        let (result, report) = nest(&library, &request(quantity, sheets)).unwrap();
        let sizes: Vec<_> = (result.layout.sheets.iter())
            .map(|s| s.stock_id.clone())
            .collect();
        (sizes, report.cut_off.first().map(|c| c.length_mm.round()))
    };
    // The plate has room for three of the eight pieces.
    let (sizes, length) = lengths(8, json!([sheet, roll]));
    assert_eq!((sizes, length), (vec!["denim".to_owned()], Some(818.0)));
    // It is used when it is asked for, and the other five are together on the roll.
    let mut first = sheet.clone();
    first["use_first"] = json!(true);
    let (sizes, length) = lengths(8, json!([first, roll]));
    assert_eq!(sizes, ["plate", "denim"]);
    assert_eq!(length, Some(616.0));
    // A plate that holds them all takes part in the choice.
    let (sizes, _) = lengths(3, json!([sheet, roll]));
    assert_eq!(sizes.len(), 1);
}

#[test]
fn what_a_roll_cannot_be_is_refused() {
    let library = library();
    let refused = |request: &Request| format!("{:#}", request.prepare(&library).err().unwrap());
    let mut fill = request(8, json!([{"width_mm": 200, "roll": true}]));
    fill.mode = nestbolt_validator::job::Mode::FillArea;
    assert!(refused(&fill).contains("as long as needed"));
    let spot = json!([[0, 0], [9, 0], [9, 9]]);
    let marked = request(
        8,
        json!([{"width_mm": 200, "roll": true, "defects_mm": [{"outer": spot, "holes": []}]}]),
    );
    assert!(refused(&marked).contains("a roll has no outline and no defects"));
    // One that is all margin, or too narrow, is refused like such a sheet.
    for (narrow, words) in [
        (
            json!([{"width_mm": 20, "roll": true, "margins_mm": 10}]),
            "margins consume the entire stock",
        ),
        (json!([{"width_mm": 80, "roll": true}]), "piece-1"),
    ] {
        let error = nest(&library, &request(2, narrow)).err().unwrap();
        assert!(format!("{error:#}").contains(words), "{error:#}");
    }
}

#[test]
fn the_length_to_cut_off_is_rounded_up_to_a_centimetre() {
    let piece = |width_mm, length_mm| CutOff {
        sheet_id: "sheet-0".into(),
        width_mm,
        length_mm,
    };
    let note = |pieces: &[CutOff]| cut_off_note(pieces);
    assert_eq!(note(&[]), "");
    assert_eq!(note(&[piece(1500.0, 4746.2)]), " Cut 4.75 m off the roll.");
    assert_eq!(note(&[piece(1500.0, 4750.0)]), " Cut 4.75 m off the roll.");
    assert_eq!(
        note(&[piece(1500.0, 10_000.0), piece(1500.0, 4198.0)]),
        " Cut 10 m and 4.2 m off the roll."
    );
    assert_eq!(
        note(&[piece(1500.0, 3000.0), piece(1370.0, 900.0)]),
        " Cut 3 m off the roll that is 1500 mm wide. Cut 0.9 m off the roll that is 1370 mm wide."
    );
}
