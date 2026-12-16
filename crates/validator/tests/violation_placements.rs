//! `Violation::placements` names, as data, the placements a violation's message
//! names (issue #61).
use nestbolt_validator::{RigidTransform, Units, job::*};

const JOB: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/validation-job.json"
);
const LAYOUT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/validation-layout.json"
);

fn part(id: &str, quantity: u32) -> Part {
    Part {
        id: id.into(),
        quantity,
        geometry: vec![rectangle(0.0, 0.0, 10.0, 10.0)],
        rotations: Rotations::Step { degrees: 90.0 },
        allow_mirror: false,
        priority: 1.0,
    }
}

fn stock(id: &str, count: Option<u32>) -> Stock {
    Stock {
        id: id.into(),
        width: 100.0,
        height: 100.0,
        count,
        margins: Margins::default(),
        outline: vec![],
        defects: vec![],
    }
}

fn sheet(id: &str, stock_id: &str) -> Sheet {
    Sheet {
        id: id.into(),
        stock_id: stock_id.into(),
    }
}

fn placement(part_id: &str, copy: u32, sheet: &str, x: f64, y: f64) -> Placement {
    Placement {
        part_id: part_id.into(),
        copy_index: copy,
        sheet_id: sheet.into(),
        transform: RigidTransform {
            translation: [x, y],
            ..Default::default()
        },
    }
}

fn job(parts: Vec<Part>, stocks: Vec<Stock>, edge_clearance: f64) -> Job {
    Job {
        version: 1,
        name: "placements".into(),
        units: Units::Mm,
        parts,
        stocks,
        clearance: 1.0,
        edge_clearance,
        mode: Mode::All,
    }
}

fn layout(sheets: Vec<Sheet>, placements: Vec<Placement>) -> Layout {
    Layout {
        version: 1,
        units: Units::Mm,
        sheets,
        placements,
    }
}

/// Every violation's `placements` are exactly the numbers its message starts
/// with, in the same order; job-level messages name no placement.
fn assert_matches_message(report: &Report) {
    for v in &report.violations {
        let expected = match v.placements.as_slice() {
            [] => None,
            [one] => Some(format!("placement {one}: ")),
            [a, b] => Some(format!("placements {a}/{b}: ")),
            more => panic!("unexpected placements {more:?} for {v:?}"),
        };
        match expected {
            Some(prefix) => assert!(v.message.starts_with(&prefix), "{v:?}"),
            None => assert!(!v.message.starts_with("placement"), "{v:?}"),
        }
    }
}

fn find<'a>(report: &'a Report, code: &str) -> Vec<&'a [usize]> {
    report
        .violations
        .iter()
        .filter(|v| v.code == code)
        .map(|v| v.placements.as_slice())
        .collect()
}

#[test]
fn overlapping_example_names_both_placements_in_message_order() {
    // The maintainer's run on issue #61: placement 3 (`bracket`, copy 1)
    // moved from x = 110 to x = 85 so that it overlaps placement 2.
    let job: Job = serde_json::from_str(&std::fs::read_to_string(JOB).unwrap()).unwrap();
    let mut layout: Layout =
        serde_json::from_str(&std::fs::read_to_string(LAYOUT).unwrap()).unwrap();
    assert_eq!(layout.placements[3].transform.translation, [110.0, 10.0]);
    layout.placements[3].transform.translation[0] = 85.0;
    let report = validate(&job, &layout).unwrap();
    assert!(!report.valid);
    let found: Vec<_> = report
        .violations
        .iter()
        .map(|v| (v.code, v.placements.clone(), v.message.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (
                "overlap",
                vec![2, 3],
                "placements 2/3: overlap ratio 0.42857142857142855"
            ),
            (
                "clearance",
                vec![2, 3],
                "placements 2/3: insufficient clearance"
            ),
            (
                "total_overlap",
                vec![2],
                "placement 2: cumulative overlap ratio 0.42857142857142855"
            ),
            (
                "total_overlap",
                vec![3],
                "placement 3: cumulative overlap ratio 0.42857142857142855"
            ),
        ]
    );
    let json = serde_json::to_value(&report).unwrap();
    assert_eq!(
        json["violations"][0],
        serde_json::json!({
            "code": "overlap",
            "message": "placements 2/3: overlap ratio 0.42857142857142855",
            "placements": [2, 3],
        })
    );
    assert_eq!(json["violations"][3]["placements"], serde_json::json!([3]));
}

#[test]
fn pair_placements_follow_layout_order_not_sweep_order() {
    // Placement 0 lies to the right of placement 1, so the left-edge sweep
    // meets placement 1 first; the message and the data still say 0/1.
    let job = job(vec![part("a", 2)], vec![stock("s", None)], 0.0);
    let layout = layout(
        vec![sheet("one", "s")],
        vec![
            placement("a", 0, "one", 25.0, 0.0),
            placement("a", 1, "one", 20.0, 0.0),
        ],
    );
    let report = validate(&job, &layout).unwrap();
    assert_eq!(find(&report, "overlap"), [&[0, 1][..]]);
    assert_eq!(find(&report, "clearance"), [&[0, 1][..]]);
    assert_eq!(find(&report, "total_overlap"), [&[0][..], &[1][..]]);
    assert_matches_message(&report);
}

#[test]
fn single_placement_codes_name_their_placement() {
    let job = job(vec![part("a", 4)], vec![stock("s", None)], 1.0);
    let mut mirrored = placement("a", 2, "one", 30.0, 30.0);
    mirrored.transform.mirrored = true;
    let mut rotated = placement("a", 3, "one", 50.0, 50.0);
    rotated.transform.rotation_radians = std::f64::consts::FRAC_PI_4;
    let mut broken = placement("a", 3, "one", 70.0, 10.0);
    broken.transform.translation = [f64::NAN, 10.0];
    let layout = layout(
        vec![sheet("one", "s")],
        vec![
            placement("a", 0, "one", 0.5, 70.0),    // 0: edge_clearance
            placement("a", 1, "one", 95.0, 20.0),   // 1: containment, edge_clearance
            mirrored,                               // 2: mirror
            rotated,                                // 3: rotation
            placement("ghost", 0, "one", 0.0, 0.0), // 4: part_id
            placement("a", 9, "nowhere", 0.0, 0.0), // 5: copy, sheet_id
            broken,                                 // 6: copy (duplicate 3), transform
        ],
    );
    let report = validate(&job, &layout).unwrap();
    assert_matches_message(&report);
    assert_eq!(find(&report, "edge_clearance"), [&[0][..], &[1][..]]);
    assert_eq!(find(&report, "containment"), [&[1][..]]);
    assert_eq!(find(&report, "mirror"), [&[2][..]]);
    assert_eq!(find(&report, "rotation"), [&[3][..]]);
    assert_eq!(find(&report, "part_id"), [&[4][..]]);
    assert_eq!(find(&report, "copy"), [&[5][..], &[6][..]]);
    assert_eq!(find(&report, "sheet_id"), [&[5][..]]);
    assert_eq!(find(&report, "transform"), [&[6][..]]);
    let json = serde_json::to_value(&report).unwrap();
    for v in json["violations"].as_array().unwrap() {
        assert_eq!(v["placements"].as_array().map(Vec::len), Some(1), "{v}");
    }
}

#[test]
fn a_sheet_without_usable_area_names_the_placement() {
    let mut covered = stock("s", None);
    covered.defects = vec![rectangle(0.0, 0.0, 100.0, 100.0)];
    let job = Job {
        mode: Mode::FillArea,
        ..job(vec![part("a", 1)], vec![covered], 0.0)
    };
    let layout = layout(
        vec![sheet("one", "s")],
        vec![placement("a", 0, "one", 10.0, 10.0)],
    );
    let report = validate(&job, &layout).unwrap();
    assert_eq!(find(&report, "containment"), [&[0][..]]);
    assert_matches_message(&report);
}

#[test]
fn job_and_layout_violations_name_no_placement_and_omit_the_field() {
    let job = job(
        vec![part("a", 2)],
        vec![stock("s", Some(1)), stock("t", None)],
        0.0,
    );
    let layout = layout(
        vec![
            sheet("one", "s"),
            sheet("one", "s"),    // sheet_id: duplicate
            sheet("two", "gone"), // stock_id
            sheet("three", "t"),  // empty_sheet
        ],
        vec![placement("a", 0, "one", 10.0, 10.0)], // quantity: copy 1 missing
    );
    let report = validate(&job, &layout).unwrap();
    assert!(!report.valid);
    let codes: Vec<_> = report.violations.iter().map(|v| v.code).collect();
    for code in [
        "sheet_id",
        "stock_id",
        "stock_limit",
        "quantity",
        "empty_sheet",
    ] {
        assert!(codes.contains(&code), "{code} missing from {codes:?}");
    }
    assert!(report.violations.iter().all(|v| v.placements.is_empty()));
    assert_matches_message(&report);
    let json = serde_json::to_value(&report).unwrap();
    for v in json["violations"].as_array().unwrap() {
        let keys: Vec<_> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["code", "message"], "{v}");
    }

    let mut inches = layout.clone();
    inches.units = Units::Inch;
    let report = validate(&job, &inches).unwrap();
    assert_eq!(find(&report, "units"), [&[] as &[usize]]);
    let json = serde_json::to_string(&report.violations).unwrap();
    assert_eq!(
        json,
        r#"[{"code":"units","message":"layout units differ from original job"}]"#
    );
}

#[test]
fn violations_can_be_built_outside_the_crate() {
    let whole = Violation::new("quantity", "part a: expected 2, found 1");
    assert!(whole.placements.is_empty());
    let pair = Violation::at("overlap", [2, 3], "placements 2/3: overlap ratio 0.5");
    assert_eq!(pair.placements, [2, 3]);
    assert_eq!(
        serde_json::to_value(&pair).unwrap(),
        serde_json::json!({
            "code": "overlap",
            "message": "placements 2/3: overlap ratio 0.5",
            "placements": [2, 3],
        })
    );
    assert_eq!(
        serde_json::to_value(&whole).unwrap(),
        serde_json::json!({"code": "quantity", "message": "part a: expected 2, found 1"})
    );
}
