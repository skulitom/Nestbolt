use std::{
    fs,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

const JOB: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/validation-job.json"
);
const LAYOUT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../examples/validation-layout.json"
);

#[test]
fn validates_nested_example_and_prints_independently_computed_metrics() {
    let result = Command::new(env!("CARGO_BIN_EXE_nestbolt"))
        .args(["validate", "--job", JOB, "--layout", LAYOUT])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["valid"], true);
    assert_eq!(report["metrics"]["placed_parts"], 4);
    assert_eq!(report["metrics"]["placed_area"], 2250.0);
}

#[test]
fn invalid_layout_has_a_failing_exit_code_and_no_quality_score() {
    let mut layout: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(LAYOUT).unwrap()).unwrap();
    layout["placements"].as_array_mut().unwrap().pop();
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "nestbolt-layout-test-{}-{unique}.json",
        std::process::id()
    ));
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    serde_json::to_writer(file, &layout).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_nestbolt"))
        .args(["validate", "--job", JOB, "--layout"])
        .arg(&path)
        .output()
        .unwrap();
    fs::remove_file(path).unwrap();
    assert!(!result.status.success());
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(report["valid"], false);
    assert!(report["metrics"].is_null());
}

#[test]
fn violations_name_their_placements_as_data() {
    // Issue #61: placement 3 moved from x = 110 to x = 85 overlaps placement 2.
    let mut layout: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(LAYOUT).unwrap()).unwrap();
    layout["placements"][3]["transform"]["translation"][0] = 85.into();
    // Copy 1 of the bracket is also missing, a violation of the whole layout.
    layout["placements"][3]["copy_index"] = 0.into();
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "nestbolt-overlap-test-{}-{unique}.json",
        std::process::id()
    ));
    fs::write(&path, serde_json::to_vec(&layout).unwrap()).unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_nestbolt"))
        .args(["validate", "--job", JOB, "--layout"])
        .arg(&path)
        .output()
        .unwrap();
    fs::remove_file(path).unwrap();
    assert!(!result.status.success());
    let report: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    let found: Vec<_> = report["violations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| (v["code"].as_str().unwrap(), v.get("placements").cloned()))
        .collect();
    assert_eq!(
        found,
        [
            ("copy", Some(serde_json::json!([3]))),
            ("quantity", None),
            ("overlap", Some(serde_json::json!([2, 3]))),
            ("clearance", Some(serde_json::json!([2, 3]))),
            ("total_overlap", Some(serde_json::json!([2]))),
            ("total_overlap", Some(serde_json::json!([3]))),
        ]
    );
    assert_eq!(
        report["violations"][2]["message"],
        "placements 2/3: overlap ratio 0.42857142857142855"
    );
}
