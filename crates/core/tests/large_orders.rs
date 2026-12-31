//! Orders of many sheets, and orders with only so many sheets to use.
#![cfg(feature = "search")]
use nestbolt_core::{
    clock::Timing,
    sheets::{Incomplete, Options, SheetResult, optimize},
};
use nestbolt_validator::job::{Job, validate};

/// Ten times a set of twelve garment pieces: about 25 sheets by area.
fn job(count: Option<u32>) -> Job {
    let text = include_str!("../../../benchmarks/datasets/B/b-fu-nest-mb-given.json");
    let mut job: Job = serde_json::from_str(text).unwrap();
    for part in &mut job.parts {
        part.quantity *= 10;
    }
    job.stocks[0].count = count;
    job
}

fn run(job: &Job) -> anyhow::Result<SheetResult> {
    let options = Options {
        seconds: 6.0,
        timing: Timing::Work,
        time_limit: Some(300.0),
        ..Options::default()
    };
    optimize(job, options, |_, _| {})
}

#[test]
fn a_large_order_repeats_the_sheets_of_a_small_one() {
    let job = job(None);
    let result = run(&job).unwrap();
    assert!(result.validation.valid && validate(&job, &result.layout).unwrap().valid);
    assert!(result.history.iter().any(|p| p.stage == "repeat"));
    // The first layout takes 45, and the last sheets alone would leave most of it.
    assert!(result.warm_start.sheets_used >= 44);
    let sheets = result.layout.sheets.len();
    assert!(sheets <= 37, "{sheets} sheets");
    let again = run(&job).unwrap();
    assert_eq!(
        serde_json::to_string(&again.layout).unwrap(),
        serde_json::to_string(&result.layout).unwrap()
    );
}

#[test]
fn a_limit_of_sheets_is_held_against_the_result_not_the_first_layout() {
    let limited = job(Some(38));
    let result = run(&limited).unwrap();
    assert!(result.validation.valid && result.layout.sheets.len() <= 38);
    assert!(validate(&limited, &result.layout).unwrap().valid);
    assert!(result.history.iter().all(|p| p.sheets <= 38));

    // Enough by area, but not in a real layout: it says how much fits.
    let error = run(&job(Some(27))).unwrap_err();
    let incomplete = error.downcast_ref::<Incomplete>().unwrap();
    assert!((60..120).contains(&incomplete.placed.len()));
}

#[test]
fn sheets_with_the_same_parts_in_the_same_places_need_one_file() {
    use nestbolt_core::project::{same_sheets, same_sheets_note};
    let place = |part: &str, copy: u32, sheet: &str, x: f64, turn: f64| {
        serde_json::json!({"part_id": part, "copy_index": copy, "sheet_id": sheet,
            "transform": {"translation": [x, 5.0], "rotation_radians": turn, "mirrored": false}})
    };
    let full = std::f64::consts::TAU;
    let layout = serde_json::from_value(serde_json::json!({"version": 1, "units": "mm",
        "sheets": [{"id": "sheet-0", "stock_id": "a"}, {"id": "sheet-1", "stock_id": "a"},
            {"id": "sheet-2", "stock_id": "a"}, {"id": "sheet-3", "stock_id": "b"}, {"id": "sheet-4", "stock_id": "a"}],
        "placements": [
            place("x", 0, "sheet-0", 5.0, 0.0), place("y", 0, "sheet-0", 50.00049, 1.0),
            // In another order, and with a float's last digits.
            place("y", 1, "sheet-1", 50.0, 1.0), place("x", 1, "sheet-1", 5.0 + 1e-9, full - 1e-12),
            place("x", 2, "sheet-2", 5.0, 0.0), place("y", 2, "sheet-2", 51.0, 1.0),
            place("x", 3, "sheet-3", 5.0, 0.0), place("y", 3, "sheet-3", 50.0, 1.0),
            // A hair apart, on two sides of a half thousandth.
            place("x", 4, "sheet-4", 5.0, 0.0), place("y", 4, "sheet-4", 50.0005, 1.0)]}))
    .unwrap();
    assert_eq!(
        same_sheets(&layout, &[]),
        [("sheet-0", vec!["sheet-1", "sheet-4"])]
    );
    assert_eq!(
        same_sheets_note(&layout, &[]),
        " Some sheets are the same, so 3 different cut files are enough for 5 sheets: cut sheet-0 3 times \
         (also for sheet-1, sheet-4)."
    );
    // A sheet that is already cut has no file for the others.
    let cut = ["sheet-0".to_owned()];
    assert_eq!(same_sheets(&layout, &cut), [("sheet-1", vec!["sheet-4"])]);
    assert!(
        same_sheets_note(&layout, &cut).contains("3 different cut files are enough for 4 sheets")
    );
}
