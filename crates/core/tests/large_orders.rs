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
