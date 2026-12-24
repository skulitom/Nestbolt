//! A search told to stop ends soon, wherever it is, and keeps its best complete layout.
use nestbolt_core::{
    clock::Timing,
    control::{Stop, was_stopped},
    import::Options as ImportOptions,
    project::{Library, PreparedRequest, Request},
    sheets::{Options, SheetResult},
};
use nestbolt_validator::job::{Mode, validate};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// A search that ignores the stop goes on for its whole five minutes. A stop
/// takes a fraction of a second; the rest is for a busy computer.
const BUDGET: f64 = 300.0;
const SOON: f64 = 30.0;

fn library(shapes: &str) -> Library {
    let text = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="2000mm" height="200mm" viewBox="0 0 2000 200">{shapes}</svg>"#
    );
    Library::import(&[("parts.svg".into(), text)], &ImportOptions::default()).unwrap()
}

/// `count` different pointed outlines, which keep a search busy for its whole time.
fn stars(count: usize) -> String {
    outlines(count, 45.0)
}

fn small_stars(count: usize) -> String {
    outlines(count, 12.0)
}

fn outlines(count: usize, radius: f64) -> String {
    (0..count)
        .map(|i| {
            let n = 7 + i % 5;
            let points: Vec<_> = (0..n)
                .map(|k| {
                    let a = std::f64::consts::TAU * k as f64 / n as f64;
                    let r = radius * (0.45 + 0.055 * ((i * 7 + k * 5) % 11) as f64);
                    let x = radius + (2.0 * radius + 10.0) * i as f64 + r * a.cos();
                    format!("{x:.3},{:.3}", radius + r * a.sin())
                })
                .collect();
            format!(
                r#"<polygon points="{}" fill="none" stroke="black"/>"#,
                points.join(" ")
            )
        })
        .collect()
}

fn request(library: &Library, quantity: u32, sheet: Value, more: Value) -> PreparedRequest {
    let mut request = json!({
        "parts": library.parts.iter().map(|p| json!({"id": p.id, "quantity": quantity})).collect::<Vec<_>>(),
        "sheets": [sheet],
        "spacing_mm": 1.0
    });
    for (key, value) in more.as_object().unwrap() {
        request[key] = value.clone();
    }
    let request: Request = serde_json::from_value(request).unwrap();
    request.prepare(library).unwrap()
}

/// Search for `seconds`, then stop. Whatever the search was doing, it must end
/// soon with a checked complete layout, or say that it had none yet.
fn stop_after(
    name: &str,
    job: &PreparedRequest,
    searches: usize,
    timing: Timing,
    seconds: f64,
) -> Option<SheetResult> {
    let stop = Stop::default();
    let options = Options {
        seconds: BUDGET,
        // Reach the search after the first layouts soon.
        warm_fraction: 0.001,
        timing,
        stop: Some(&stop),
        ..Options::default()
    };
    let mut layouts = 0;
    let (result, after) = std::thread::scope(|scope| {
        let raised = scope.spawn(|| {
            std::thread::sleep(Duration::from_secs_f64(seconds));
            stop.stop();
            Instant::now()
        });
        let result = job.optimize_best(options, searches, |_| layouts += 1);
        let after = raised.join().unwrap().elapsed().as_secs_f64();
        (result, after)
    });
    eprintln!("{name}: ended {after:.3} s after a stop at {seconds} s, {layouts} reports");
    assert!(after < SOON, "{name}: {after} s after the stop");
    let (result, report) = match result {
        Ok(found) => found,
        Err(error) => {
            assert!(was_stopped(&error), "{name}: {error:#}");
            assert_eq!(layouts, 0, "{name}: a layout was found and lost");
            return None;
        }
    };
    assert!(report.validation.valid, "{name}");
    assert!(validate(&job.job, &result.layout).unwrap().valid, "{name}");
    let wanted: u32 = job.job.parts.iter().map(|p| p.quantity).sum();
    if job.job.mode == Mode::All {
        assert_eq!(result.layout.placements.len(), wanted as usize, "{name}");
    }
    // Times go into reports: none may be endless, and the work depends on this run.
    let times = result.history.iter().map(|p| p.elapsed_seconds);
    for time in times.chain([result.elapsed_seconds, result.accepted_at_seconds]) {
        assert!(time < BUDGET, "{name}: {:?}", result.history);
    }
    assert!(!result.repeatable, "{name}");
    Some(result)
}

/// Stops spread over the first layouts and the search after them.
fn stop_anywhere(name: &str, job: &PreparedRequest, searches: usize, timing: Timing) {
    for seconds in [0.0, 0.2, 1.0, 3.0] {
        stop_after(name, job, searches, timing, seconds);
    }
}

fn sheet(width: f64, height: f64) -> Value {
    json!({"width_mm": width, "height_mm": height})
}

#[test]
fn a_stop_ends_a_search_over_several_sheets() {
    let library = library(&stars(16));
    let job = request(&library, 3, sheet(400.0, 300.0), json!({}));
    stop_anywhere("one search", &job, 1, Timing::Wall);
    stop_anywhere("three searches", &job, 3, Timing::Wall);
    stop_anywhere("repeatable", &job, 1, Timing::Work);
}

#[test]
fn a_stop_ends_a_search_on_one_sheet() {
    let library = library(&stars(16));
    // Sparrow's own strip search, which looks at its deadline only now and then.
    let job = request(&library, 6, sheet(1000.0, 1000.0), json!({}));
    stop_anywhere("Sparrow", &job, 1, Timing::Wall);
}

#[test]
fn a_stop_ends_a_search_for_as_many_as_fit() {
    let library = library(&stars(1));
    let one = json!({"width_mm": 500, "height_mm": 500, "count": 1});
    let job = request(&library, 200, one, json!({"mode": "fill_area"}));
    stop_anywhere("count", &job, 1, Timing::Wall);
    let library = self::library(&stars(16));
    let two = json!({"width_mm": 500, "height_mm": 500, "count": 2});
    let job = request(&library, 40, two, json!({"mode": "fill_area"}));
    stop_anywhere("fill", &job, 1, Timing::Wall);
}

#[test]
fn a_stop_ends_a_search_with_small_parts_in_holes() {
    // Wide frames, each with room for many of the small outlines.
    let frames: String = (0..6)
        .map(|i| {
            let x = 1000.0 + 150.0 * f64::from(i);
            format!(
                r#"<path fill="none" stroke="black" d="M{x} 5h140v140h-140Z M{} 10h130v130h-130Z"/>"#,
                x + 5.0
            )
        })
        .collect();
    let library = library(&(small_stars(24) + &frames));
    let job = request(&library, 8, sheet(700.0, 500.0), json!({}));
    assert!(
        job.job
            .parts
            .iter()
            .any(|p| !p.geometry[0].holes.is_empty())
    );
    stop_anywhere("holes", &job, 1, Timing::Wall);
}

#[test]
fn a_stop_ends_a_search_with_shared_cuts_or_kept_parts() {
    let shapes: String = (0..8)
        .map(|i| {
            format!(
                r#"<rect x="{}" y="5" width="{}" height="{}" fill="none" stroke="black"/>"#,
                10 + 120 * i,
                40 + 7 * i,
                30 + 5 * i
            )
        })
        .collect();
    let library = library(&shapes);
    let common = json!({"spacing_mm": 0.2, "common_line": {"kerf_mm": 0.2}});
    let job = request(&library, 6, sheet(500.0, 400.0), common);
    stop_anywhere("shared cuts", &job, 1, Timing::Wall);
    // A leftover to use first, then new sheets: several searches in a row.
    let first = json!({"sheets": [
        {"id": "leftover", "width_mm": 300, "height_mm": 200, "count": 1, "use_first": true},
        {"width_mm": 500, "height_mm": 400}
    ]});
    let job = request(&library, 12, sheet(500.0, 400.0), first);
    stop_anywhere("leftover first", &job, 1, Timing::Wall);
}

#[test]
fn a_search_told_to_stop_before_it_starts_has_nothing_to_give() {
    let library = library(&stars(2));
    let job = request(&library, 1, sheet(400.0, 300.0), json!({}));
    let stop = Stop::default();
    stop.stop();
    for searches in [1, 2] {
        let options = Options {
            seconds: 1.0,
            stop: Some(&stop),
            ..Options::default()
        };
        let error = job.optimize_best(options, searches, |_| {}).unwrap_err();
        assert!(was_stopped(&error), "{error:#}");
        assert_eq!(
            error.to_string(),
            "stopped before every part had a place",
            "{searches}"
        );
    }
}
