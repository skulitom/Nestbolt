//! What a nest gives when not every part has a place: the best layout, what it lacks
//! and why, and whether it may be cut. And that a place is found when there is one.
use nestbolt_core::{
    clock::Timing,
    control::{Stop, was_stopped},
    project::{
        CuttingReport, Failure, Library, MissingReason, NotAllPlaced, Request, read_request,
    },
    sheets::{Options, SheetResult},
};
use nestbolt_validator::job::Layout;
use serde_json::{Value, json};

/// A drawing in mm. Its shapes become part-1, part-2 and so on.
fn library(shapes: &str) -> Library {
    let text = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="400mm" height="400mm" viewBox="0 0 400 400">{shapes}</svg>"#
    );
    Library::import(&[("part.svg".into(), text)], &Default::default()).unwrap()
}

/// Four of these fit on a [`sheet`], and the areas alone allow five.
fn squares() -> Library {
    library(r#"<rect width="40" height="40"/>"#)
}

fn sheet(count: u32) -> Value {
    json!({"id": "plate", "width_mm": 95, "height_mm": 95, "count": count})
}

fn request(quantities: &[u32], sheet: Value, more: Value) -> Request {
    let parts = quantities.iter().zip(1..);
    let part = |(n, i): (&u32, i32)| json!({"id": format!("part-{i}"), "quantity": n});
    let mut request = json!({
        "parts": parts.map(part).collect::<Vec<_>>(),
        "sheets": [sheet], "spacing_mm": 1
    });
    let fields = more.as_object().unwrap().clone();
    request.as_object_mut().unwrap().extend(fields);
    read_request(request).unwrap()
}

/// A budget that does not depend on the computer's speed.
fn options() -> Options<'static> {
    Options {
        seconds: 1.0,
        timing: Timing::Work,
        time_limit: Some(300.0),
        ..Default::default()
    }
}

type Found = (SheetResult, CuttingReport);

fn nest(library: &Library, request: &Request) -> anyhow::Result<Found> {
    request.prepare(library)?.optimize(options(), |_, _| {})
}

fn refused(found: anyhow::Result<Found>) -> NotAllPlaced {
    match found {
        Ok((result, _)) => panic!("{} parts are placed", result.layout.placements.len()),
        Err(error) => error.downcast().unwrap(),
    }
}

/// The parts without a place: how many copies, which part and why.
fn lacks(report: &CuttingReport) -> Vec<(u32, &str, MissingReason)> {
    let parts = report.missing.iter().flat_map(|missing| &missing.parts);
    parts
        .map(|p| (p.missing, p.id.as_str(), p.reason))
        .collect()
}

#[test]
fn a_sheet_that_is_enough_holds_every_part() {
    // Without a limit a search finds these on one sheet, by packing two sheets ever
    // tighter. With one sheet there is no second one to start from.
    let library = library(
        r#"<polygon points="0,0 90,0 90,30 30,30 30,80 0,80"/>
           <polygon points="100,0 180,0 100,60"/>
           <polygon points="200,0 260,0 240,40 220,40"/>"#,
    );
    for quantities in [[1, 3, 8], [4, 2, 1]] {
        let sheet = json!({"width_mm": 250, "height_mm": 150, "count": 1});
        let request = request(&quantities, sheet, json!({}));
        let (result, report) = nest(&library, &request).unwrap();
        assert!(report.validation.valid && report.missing.is_none());
        assert!(result.repeatable && !result.cut_short);
        assert_eq!(result.layout.sheets.len(), 1);
        let placed = result.layout.placements.len();
        assert_eq!(placed as u32, quantities.iter().sum::<u32>());
        // The same again, bit for bit.
        let (again, _) = nest(&library, &request).unwrap();
        let layout = |l: &Layout| serde_json::to_string(l).unwrap();
        assert_eq!(layout(&again.layout), layout(&result.layout));
    }
}

#[test]
fn what_cannot_be_is_said_before_any_search() {
    let library = library(
        r#"<rect width="40" height="40"/><rect y="50" width="120" height="10"/>
           <rect y="70" width="96" height="96"/><rect y="170" width="300" height="100"/>"#,
    );
    // The last part is not asked for, so its size does not matter.
    let prepared = |allow| {
        let more = json!({"allow_missing": allow, "edge_spacing_mm": 2});
        let request = request(&[3, 1, 2, 0], sheet(5), more);
        request.prepare(&library).unwrap()
    };
    let error = refused(prepared(false).optimize(options(), |_, _| panic!("it searches")));
    let missing = &error.missing;
    assert!(!missing.searched);
    assert_eq!(missing.reason, MissingReason::TooLarge);
    let large = [
        (1, "part-2", MissingReason::TooLarge),
        (2, "part-3", MissingReason::TooLarge),
    ];
    assert_eq!(lacks(&error.report), large);
    let sizes = missing.parts.iter().map(|p| [p.width_mm, p.height_mm]);
    let sizes: Vec<_> = sizes.collect();
    assert_eq!(sizes, [[120.0, 10.0], [96.0, 96.0]]);
    let inside = missing.largest_sheet_mm.map(|side| side.round());
    assert_eq!(inside, [91.0, 91.0]);
    assert_eq!(missing.metrics.requested_parts, 6);
    assert!(error.result.layout.placements.is_empty());
    let step = error.next_step("add --allow-missing");
    assert_eq!(
        step.unwrap(),
        "To nest the other parts, add --allow-missing"
    );

    // Allowed: the others are nested, and what is left out is still listed.
    let (result, report) = prepared(true).optimize(options(), |_, _| {}).unwrap();
    assert_eq!(result.layout.placements.len(), 3);
    assert_eq!(lacks(&report), large);
    assert!(report.missing.as_ref().unwrap().searched);
    assert!(!report.validation.valid && report.cuttable().is_ok());
}

#[test]
fn with_nothing_left_to_nest_a_job_is_refused_all_the_same() {
    let library = library(r#"<rect width="120" height="10"/>"#);
    let request = request(&[2], sheet(1), json!({"allow_missing": true}));
    let error = refused(nest(&library, &request));
    assert_eq!(error.missing.reason, MissingReason::TooLarge);
    assert!(!error.missing.searched);
    // Leaving these out would leave nothing, so that is not offered.
    assert_eq!(error.next_step("add --allow-missing"), None);
}

#[test]
fn too_little_area_is_told_apart_from_a_place_that_was_not_found() {
    let library = squares();
    // The margins and a defect are no room for parts.
    let small = json!({"id": "plate", "width_mm": 95, "height_mm": 95, "count": 2, "margins_mm": 2.5,
        "defects_mm": [{"outer": [[0, 0], [12.5, 0], [12.5, 12.5], [0, 12.5]]}]});
    let error = refused(nest(&library, &request(&[11], small, json!({}))));
    let area = error.missing.area.unwrap();
    assert!((area.parts_mm2 - 11.0 * 1600.0).abs() < 1.0, "{area:?}");
    assert!((area.sheets_mm2 - 2.0 * 8000.0).abs() < 1.0, "{area:?}");
    assert_eq!((area.sheets, area.sheets_needed), (2, 3));
    assert_eq!(error.missing.reason, MissingReason::TooLittleArea);
    // Which copies would be the missing ones is not known before a search.
    assert!(error.missing.parts.is_empty() && !error.missing.searched);

    // Five squares have the area of one sheet, but only four have a place.
    let error = refused(nest(&library, &request(&[5], sheet(1), json!({}))));
    assert_eq!(error.missing.reason, MissingReason::NotFound);
    assert!(error.missing.searched && error.missing.area.is_none());
    let one = [(1, "part-1", MissingReason::NotFound)];
    assert_eq!(lacks(&error.report), one);
    assert_eq!(error.result.layout.placements.len(), 4);
    let step = error.next_step("add --allow-missing").unwrap();
    assert_eq!(
        step,
        "To keep the layout that was found, add --allow-missing"
    );
}

#[test]
fn a_layout_without_some_parts_keeps_every_other_rule() {
    let library = squares();
    let four = request(&[4], sheet(2), json!({"spacing_mm": 3}));
    let (kept, _) = nest(&library, &four).unwrap();
    let kerf = json!({"kerf_mm": 0.2, "length_mm": 1.5});
    let cases = [
        json!({}),
        json!({"lead_in": kerf}),
        json!({"common_line": {"kerf_mm": 0.2, "search_bonus": true}}),
        json!({"placement_anchor": "bottom-right"}),
        json!({"quick_start": true}),
        json!({"edge_spacing_mm": 2, "sheets": [{"id": "plate", "width_mm": 95, "height_mm": 95, "count": 2, "use_first": true}]}),
        json!({"keep": kept.layout}),
        json!({"keep": kept.layout, "cut_sheets": ["sheet-0"]}),
    ];
    for case in cases {
        let ask = |allow: bool| {
            let mut more = json!({"spacing_mm": 3, "allow_missing": allow});
            let fields = case.as_object().unwrap().clone();
            more.as_object_mut().unwrap().extend(fields);
            request(&[9], sheet(2), more)
        };
        let error = refused(nest(&library, &ask(false)));
        assert!(error.report.cuttable().is_err(), "{case}");
        let (result, report) = nest(&library, &ask(true)).unwrap();
        let one = [(1, "part-1", MissingReason::NotFound)];
        assert_eq!(lacks(&report), one, "{case}");
        assert_eq!(result.layout.placements.len(), 8, "{case}");
        // The best layout is the same one, whether it is wanted or not.
        let layout = |l: &Layout| serde_json::to_string(l).unwrap();
        assert_eq!(layout(&error.result.layout), layout(&result.layout));

        // It never counts as valid, and only the missing copy is held against it.
        for report in [&report.validation, &result.validation] {
            assert!(!report.valid && report.metrics.is_none(), "{case}");
            let codes: Vec<_> = report.violations.iter().map(|v| v.code).collect();
            assert_eq!(codes, ["quantity"], "{case}");
        }
        assert_eq!(report.cuttable().unwrap().violation_count, 0, "{case}");
        assert_eq!(report.lead_in.is_some(), case.get("lead_in").is_some());

        // The exports say no without the person's yes, and draw every part with it.
        let draw = |request: &Request| {
            library.export_sheet(request, &result.layout, "sheet-1", "svg", None)
        };
        let said = format!("{:#}", draw(&ask(false)).unwrap_err());
        assert!(said.contains("Missing: 1 × part-1"), "{case}: {said}");
        assert!(said.contains("set allow_missing to true"), "{case}: {said}");
        assert!(draw(&ask(true)).unwrap().contains("<path"), "{case}");

        // Any other mistake is still refused.
        let mut overlapping = result.layout.clone();
        overlapping.placements[1].transform = overlapping.placements[0].transform;
        overlapping.placements[1].sheet_id = overlapping.placements[0].sheet_id.clone();
        let report = ask(true).cutting_report(&library, &overlapping).unwrap();
        assert!(report.missing.is_none() && report.cuttable().is_err());
    }
}

#[test]
fn a_nest_without_time_names_the_seconds_it_was_given() {
    let library = squares();
    let first = json!([
        {"id": "left", "width_mm": 50, "height_mm": 50, "count": 1, "use_first": true},
        {"id": "plate", "width_mm": 95, "height_mm": 95}
    ]);
    for more in [json!({}), json!({"sheets": first})] {
        let request = request(&[9], sheet(9), more.clone());
        // Leftovers get a search of their own with a part of the time. That part is
        // not what the person set.
        let hurry = Options {
            seconds: 1e-6,
            first_layout_seconds: 0.0,
            ..Default::default()
        };
        let found = request.prepare(&library).unwrap();
        let error = refused(found.optimize(hurry, |_, _| {}));
        let said = error.to_string();
        assert!(
            said.starts_with("no complete layout within 0.000001 s: "),
            "{more}: {said}"
        );
        assert_eq!(lacks(&error.report).len(), 1);
        // There is no layout to keep.
        assert_eq!(error.next_step("add --allow-missing"), None);
    }
}

#[test]
fn of_several_searches_a_layout_without_some_parts_can_be_the_best() {
    let library = squares();
    for allow in [false, true] {
        let request = request(&[5], sheet(1), json!({"allow_missing": allow}));
        let prepared = request.prepare(&library).unwrap();
        let found = prepared.optimize_best(options(), 2, |_| {});
        let (result, report) = match allow {
            true => found.unwrap(),
            false => NotAllPlaced::or_its_layout(found).unwrap(),
        };
        assert_eq!(result.layout.placements.len(), 4);
        assert_eq!(lacks(&report), [(1, "part-1", MissingReason::NotFound)]);
        assert!(result.repeatable);
    }
}

#[test]
fn a_fill_lists_the_parts_it_left_out() {
    let library = library(r#"<rect width="40" height="40"/><rect y="50" width="30" height="40"/>"#);
    let fill = |quantities: &[u32], mode: &str| {
        let request = request(quantities, sheet(1), json!({"mode": mode}));
        nest(&library, &request).unwrap().1
    };
    for mode in ["fill_area", "fill_priority"] {
        let report = fill(&[4, 3], mode);
        assert!(
            report.validation.valid && report.missing.is_none(),
            "{mode}"
        );
        // A row of three small parts and one of two large ones is the most.
        let left = report.left_out.iter();
        let left: Vec<_> = left.map(|p| (&p.id[..], p.missing, p.requested)).collect();
        assert_eq!(left, [("part-1", 2, 4)], "{mode}");
        // Of one design, a quantity above what fits is only the most to try.
        assert!(fill(&[9], mode).left_out.is_empty(), "{mode}");
        // Nothing is left out here.
        assert!(fill(&[1, 1], mode).left_out.is_empty(), "{mode}");
    }
}

#[test]
fn more_parts_than_one_nest_takes_are_refused_with_the_part_that_has_the_most() {
    let library = library(r#"<rect width="40" height="40"/><rect y="50" width="9" height="9"/>"#);
    let refused = |quantities: &[u32]| {
        let found = request(quantities, sheet(1), json!({})).prepare(&library);
        found.err().map(|error| error.to_string())
    };
    assert_eq!(refused(&[1, 9999]), None);
    assert_eq!(
        refused(&[2, 9999]).unwrap(),
        "the quantities add up to 10001 parts, and one nest takes at most 10000: \
         the most are 9999 × part-2"
    );
    // Not an overflow.
    let said = refused(&[4_000_000_000, 1_000_000_000]).unwrap();
    assert!(said.contains("5000000000 parts"), "{said}");
}

#[test]
fn programs_get_a_code_and_the_parts_beside_the_words() {
    let squares = squares();
    let failure = |found: anyhow::Result<Found>| {
        let error = found.err().unwrap();
        let failure = serde_json::to_value(Failure::of(&error)).unwrap();
        assert_eq!(failure["message"], error.to_string());
        // Once is enough.
        assert!(failure["missing"].get("message").is_none(), "{failure}");
        failure
    };
    let wide = library(r#"<rect width="40" height="40"/><rect y="50" width="120" height="10"/>"#);
    let large = failure(nest(&wide, &request(&[1, 2], sheet(1), json!({}))));
    assert_eq!(large["code"], "part_too_large");
    assert_eq!(large["part"], "part-2");
    let part = &large["missing"]["parts"][0];
    let two = json!({"id": "part-2", "missing": 2, "requested": 2, "width_mm": 120.0, "height_mm": 10.0,
        "reason": "too_large"});
    assert_eq!(part, &two);

    let few = failure(nest(&squares, &request(&[5], sheet(1), json!({}))));
    assert_eq!(few["code"], "parts_missing");
    assert_eq!(few["missing"]["parts"][0]["missing"], 1);
    assert!(few.get("part").is_none());
    let area = failure(nest(&squares, &request(&[6], sheet(1), json!({}))));
    assert_eq!(area["code"], "parts_missing");
    assert_eq!(area["missing"]["reason"], "too_little_area");
    let hurry = Options {
        seconds: 1e-6,
        first_layout_seconds: 0.0,
        ..Default::default()
    };
    let prepared = request(&[4], sheet(1), json!({}))
        .prepare(&squares)
        .unwrap();
    let late = failure(prepared.optimize(hurry, |_, _| {}));
    assert_eq!(late["code"], "no_layout_in_time");
}

#[test]
fn a_nest_stopped_by_hand_gives_what_has_a_place_to_those_who_want_it() {
    let library = squares();
    let first = json!([
        {"id": "left", "width_mm": 50, "height_mm": 50, "count": 1, "use_first": true},
        {"id": "plate", "width_mm": 95, "height_mm": 95, "count": 1}
    ]);
    // Neither has room for the last square, and these searches never give up before
    // their time ends. The second one is still filling the leftover when it stops.
    for (quantity, more) in [(5, json!({})), (6, json!({"sheets": first}))] {
        for (allow, searches) in [(false, 1), (true, 1), (true, 2)] {
            let mut request = request(&[quantity], sheet(1), more.clone());
            request.allow_missing = allow;
            let prepared = request.prepare(&library).unwrap();
            let stop = Stop::default();
            let options = Options {
                seconds: 300.0,
                stop: Some(&stop),
                ..Default::default()
            };
            let found = std::thread::scope(|scope| {
                scope.spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    stop.stop();
                });
                prepared.optimize_best(options, searches, |_| {})
            });
            if !allow {
                let error = found.err().unwrap();
                assert!(was_stopped(&error), "{more}: {error:#}");
                continue;
            }
            let (result, report) = found.unwrap();
            assert!(!result.repeatable && result.elapsed_seconds < 200.0);
            let placed = result.layout.placements.len();
            match quantity {
                5 => assert_eq!(placed, 4),
                _ => assert!((1..6).contains(&placed), "{placed}"),
            }
            assert!(report.cuttable().is_ok());
            let missing = report.missing.unwrap();
            let words = "the search was stopped before every part had a place";
            assert!(missing.message.starts_with(words), "{}", missing.message);
            assert!(
                !missing.message.contains("more time"),
                "{}",
                missing.message
            );
        }
    }
}
