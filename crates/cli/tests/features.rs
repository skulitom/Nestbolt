//! End-to-end tests of every v1 feature through the CLI: `import` real SVG/DXF
//! drawings, `nest` a request with a repeatable work budget, then check the
//! written layout with the separate `validate` command. One test per plan item.
use std::{
    f64::consts::PI,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde_json::{Value, json};

#[path = "../../core/tests/support/folder.rs"]
mod folder;
use folder::Folder;

fn example(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name)
}

fn temp(name: &str) -> Folder {
    Folder::new(&format!("feature-{name}"))
}

fn nestbolt(args: &[&std::ffi::OsStr]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_nestbolt"))
        .args(args)
        .env("RAYON_NUM_THREADS", "1")
        .output()
        .unwrap()
}

fn import(dir: &Path, inputs: &[PathBuf]) -> PathBuf {
    let library = dir.join("library.json");
    let mut args: Vec<&std::ffi::OsStr> = vec!["import".as_ref()];
    args.extend(inputs.iter().map(|p| p.as_os_str()));
    args.extend(["--output".as_ref(), library.as_os_str()]);
    let out = nestbolt(&args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    library
}

#[test]
fn lightburn_repair_prerequisites_reject_without_partial_files() {
    let dir = temp("lightburn-repair");
    for (name, source, message) in [
        (
            "uncached-text.lbrn2",
            include_str!("../../core/tests/fixtures/uncached-text.lbrn2"),
            "re-save text in LightBurn",
        ),
        (
            "mixed-fixed.lbrn2",
            include_str!("../../core/tests/fixtures/mixed-fixed.lbrn2"),
            "group movable artwork separately",
        ),
    ] {
        let input = dir.join(name);
        fs::write(&input, source).unwrap();
        let library = dir.join(format!("{name}.json"));
        let imported = nestbolt(&[
            "import".as_ref(),
            input.as_os_str(),
            "--output".as_ref(),
            library.as_os_str(),
        ]);
        assert!(!imported.status.success());
        assert!(String::from_utf8_lossy(&imported.stderr).contains(message));
        assert!(!library.exists());
        let request = dir.join("request.json");
        fs::write(&request, r#"{"sheets":[{"width_mm":100,"height_mm":100}]}"#).unwrap();
        let output = dir.join(format!("{name}-nested"));
        let nested = nestbolt(&[
            "nest".as_ref(),
            "--library".as_ref(),
            input.as_os_str(),
            "--request".as_ref(),
            request.as_os_str(),
            "--out-dir".as_ref(),
            output.as_os_str(),
            "--seconds".as_ref(),
            "1".as_ref(),
        ]);
        assert!(!nested.status.success());
        assert!(String::from_utf8_lossy(&nested.stderr).contains(message));
        assert!(!output.exists() || fs::read_dir(output).unwrap().next().is_none());
        assert_eq!(fs::read_to_string(input).unwrap(), source);
    }
    // A rejected file does not poison a subsequent supported import.
    let repaired = dir.join("supported.lbrn2");
    fs::write(
        &repaired,
        include_str!("../../core/tests/fixtures/roundtrip.lbrn2"),
    )
    .unwrap();
    assert!(import(&dir, &[repaired]).exists());
}

#[test]
fn quick_start_flag_and_request_nest_validate_and_preserve_the_choice() {
    let dir = temp("quick-start");
    let library = import(&dir, &[example("parts.svg")]);
    for flag in [false, true] {
        let mut request = json!({"parts":[{"id":"parts-3","quantity":8}],
            "sheets":[{"width_mm":300,"height_mm":150,"count":1}],
            "spacing_mm":1,"edge_spacing_mm":1});
        if !flag {
            request["quick_start"] = json!(true);
        }
        let input = dir.join(format!("request-{flag}.json"));
        let output = dir.join(format!("out-{flag}"));
        fs::write(&input, serde_json::to_vec(&request).unwrap()).unwrap();
        let mut args = vec![
            "nest".as_ref(),
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            input.as_os_str(),
            "--out-dir".as_ref(),
            output.as_os_str(),
            "--seconds".as_ref(),
            "1".as_ref(),
            "--repeatable".as_ref(),
            "--time-limit".as_ref(),
            "30".as_ref(),
        ];
        if flag {
            args.push("--quick-start".as_ref());
        }
        let nested = nestbolt(&args);
        assert!(
            nested.status.success(),
            "{}",
            String::from_utf8_lossy(&nested.stderr)
        );
        let saved: Value =
            serde_json::from_slice(&fs::read(output.join("request.json")).unwrap()).unwrap();
        assert_eq!(saved["quick_start"], true);
        let checked = nestbolt(&[
            "validate".as_ref(),
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            output.join("request.json").as_os_str(),
            "--layout".as_ref(),
            output.join("layout.json").as_os_str(),
        ]);
        assert!(
            checked.status.success(),
            "{}",
            String::from_utf8_lossy(&checked.stderr)
        );
        let report: Value = serde_json::from_slice(&checked.stdout).unwrap();
        assert_eq!(report["metrics"]["placed_parts"], 8);
        let report: Value =
            serde_json::from_slice(&fs::read(output.join("report.json")).unwrap()).unwrap();
        assert!(!report["files"].as_array().unwrap().is_empty());
    }
}

#[test]
fn lightburn_leads_export_cutting_files_beside_the_preserved_project() {
    let dir = temp("lightburn-leads");
    let source = dir.join("lead-group.lbrn2");
    fs::write(
        &source,
        include_str!("../../core/tests/fixtures/lead-group.lbrn2"),
    )
    .unwrap();
    let library = import(&dir, &[source]);
    let run = nest(
        &dir,
        &library,
        json!({
            "parts":[{"id":"lead-group-unit-1","quantity":2}],
            "sheets":[{"width_mm":150,"height_mm":100}],"spacing_mm":0.2,"edge_spacing_mm":1,
            "lead_in":{"kerf_mm":0.2}
        }),
        "1",
    );
    assert_eq!(run.report["validation"]["valid"], true);
    assert_eq!(run.report["lead_in"]["expected_contours"], 10);
    assert_eq!(run.report["lead_in"]["reserved_contours"], 8);
    assert_eq!(run.report["lead_in"]["flagged_contours"], 2);
    assert_eq!(run.report["files"].as_array().unwrap().len(), 3);
    let checked = nestbolt(&[
        "validate".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        run.dir.join("request.json").as_os_str(),
        "--layout".as_ref(),
        run.dir.join("layout.json").as_os_str(),
    ]);
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let checked: Value = serde_json::from_slice(&checked.stdout).unwrap();
    assert_eq!(checked["lead_in"], run.report["lead_in"]);
    let again = dir.join("again");
    let exported = nestbolt(&[
        "export".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        run.dir.join("request.json").as_os_str(),
        "--layout".as_ref(),
        run.dir.join("layout.json").as_os_str(),
        "--out-dir".as_ref(),
        again.as_os_str(),
    ]);
    assert!(
        exported.status.success(),
        "{}",
        String::from_utf8_lossy(&exported.stderr)
    );
    for name in run.report["files"].as_array().unwrap() {
        let name = name.as_str().unwrap();
        let text = fs::read_to_string(run.dir.join(name)).unwrap();
        assert_eq!(text, fs::read_to_string(again.join(name)).unwrap());
        if name.ends_with(".lbrn2") {
            assert!(text.contains("<Notes>Preserve original starts"));
            assert!(text.contains("<leadIn Value=\"0\"/>"));
            assert!(!text.contains("LEADIN"));
        } else {
            assert!(name.contains("-cuts."));
            assert!(text.contains("LEADIN"));
        }
    }
}

#[test]
fn lead_flags_defaults_validation_and_repeat_export_match_the_request() {
    let dir = temp("leads");
    let source = dir.join("leads.svg");
    fs::write(&source, include_str!("../../core/tests/fixtures/leads.svg")).unwrap();
    let library = import(&dir, &[source]);
    let request = dir.join("request.json");
    fs::write(
        &request,
        serde_json::to_vec(&json!({"parts":[{"id":"leads-1","quantity":2}],
        "sheets":[{"width_mm":60,"height_mm":35}],"spacing_mm":0.2,"edge_spacing_mm":1}))
        .unwrap(),
    )
    .unwrap();
    let output = dir.join("nested");
    let run = nestbolt(&[
        "nest".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        request.as_os_str(),
        "--out-dir".as_ref(),
        output.as_os_str(),
        "--seconds".as_ref(),
        "1".as_ref(),
        "--repeatable".as_ref(),
        "--time-limit".as_ref(),
        "30".as_ref(),
        "--lead-in".as_ref(),
        "--kerf".as_ref(),
        "0.2".as_ref(),
        "--lead-style".as_ref(),
        "arc".as_ref(),
    ]);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let report: Value = serde_json::from_slice(&run.stdout).unwrap();
    let leads = &report["lead_in"];
    assert_eq!(leads["expected_contours"], 6);
    assert_eq!(leads["reserved_contours"], 4);
    assert_eq!(leads["flagged_contours"], 2);
    assert_eq!(leads["validation"]["source_checked"], true);
    assert_eq!(
        leads["validation"]["coverage"],
        json!({
            "expected_contours": 6, "reserved_contours": 4, "flagged_contours": 2
        })
    );
    assert_eq!(
        leads["parts"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|p| p["reservations"].as_array().unwrap())
            .filter(|r| r["shortened"] == true)
            .count(),
        2
    );
    assert_eq!(leads["options"]["style"], "arc");
    assert_eq!(leads["options"]["length_mm"], 3.0);
    assert!(
        (report["validation"]["metrics"]["placed_area"]
            .as_f64()
            .unwrap()
            - 391.68)
            .abs()
            < 1e-6
    );
    let checked = nestbolt(&[
        "validate".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        output.join("request.json").as_os_str(),
        "--layout".as_ref(),
        output.join("layout.json").as_os_str(),
    ]);
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    let checked: Value = serde_json::from_slice(&checked.stdout).unwrap();
    assert_eq!(checked["lead_in"], *leads);
    assert_eq!(checked["metrics"], report["validation"]["metrics"]);
    let again = dir.join("again");
    let exported = nestbolt(&[
        "export".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        output.join("request.json").as_os_str(),
        "--layout".as_ref(),
        output.join("layout.json").as_os_str(),
        "--out-dir".as_ref(),
        again.as_os_str(),
    ]);
    assert!(
        exported.status.success(),
        "{}",
        String::from_utf8_lossy(&exported.stderr)
    );
    for file in report["files"].as_array().unwrap() {
        let file = file.as_str().unwrap();
        let first = fs::read_to_string(output.join(file)).unwrap();
        assert!(first.contains("LEADIN"));
        assert_eq!(first, fs::read_to_string(again.join(file)).unwrap());
    }
}

#[test]
fn common_line_cli_flags_override_spacing_and_export_compensated_paths() {
    let dir = temp("common-line");
    let source = dir.join("panel.svg");
    fs::write(
        &source,
        include_str!("../../core/tests/fixtures/common-panels.svg"),
    )
    .unwrap();
    let library = import(&dir, &[source]);
    let request = dir.join("request.json");
    let output = dir.join("common");
    fs::write(
        &request,
        serde_json::to_vec(&json!({"parts":[{"id":"panel-1","quantity":2}],
        "sheets":[{"width_mm":86,"height_mm":36}],"spacing_mm":5,"edge_spacing_mm":1}))
        .unwrap(),
    )
    .unwrap();
    for bonus in [false, true] {
        let output = output.join(if bonus { "on" } else { "off" });
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "nest".as_ref(),
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            request.as_os_str(),
            "--out-dir".as_ref(),
            output.as_os_str(),
            "--seconds".as_ref(),
            "1".as_ref(),
            "--repeatable".as_ref(),
            "--time-limit".as_ref(),
            "15".as_ref(),
            "--common-line".as_ref(),
            "--kerf".as_ref(),
            "0.2".as_ref(),
        ];
        if bonus {
            args.push("--common-line-bonus".as_ref());
            args.push("--common-line-part-in-hole".as_ref());
        }
        let run = nestbolt(&args);
        assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
        );
        let report: Value = serde_json::from_slice(&run.stdout).unwrap();
        assert_eq!(report["validation"]["valid"], true);
        assert_eq!(report["parts_in_holes"], 0);
        assert!(
            (report["common_line"][0]["shared_length_mm"]
                .as_f64()
                .unwrap()
                - 30.0)
                .abs()
                < 0.01
        );
        let job: Value =
            serde_json::from_slice(&fs::read(output.join("job.json")).unwrap()).unwrap();
        assert_eq!(job["clearance"], 0.2);
        let request: Value =
            serde_json::from_slice(&fs::read(output.join("request.json")).unwrap()).unwrap();
        assert_eq!(request["common_line"]["kerf_mm"], 0.2);
        assert_eq!(request["common_line"]["search_bonus"], bonus);
        assert_eq!(
            request["common_line"]
                .get("allow_part_in_hole")
                .and_then(Value::as_bool),
            bonus.then_some(true)
        );
        for file in report["files"].as_array().unwrap() {
            let text = fs::read_to_string(output.join(file.as_str().unwrap())).unwrap();
            assert!(text.contains("COMMON"));
        }
    }
}

#[test]
fn common_line_tool_paths_cut_shared_edges_once_on_the_drawn_lines() {
    let dir = temp("tool-paths");
    let source = dir.join("panel.svg");
    fs::write(
        &source,
        include_str!("../../core/tests/fixtures/common-panels.svg"),
    )
    .unwrap();
    let library = import(&dir, &[source]);
    let request = dir.join("request.json");
    let output = dir.join("nested");
    fs::write(
        &request,
        serde_json::to_vec(&json!({"parts":[{"id":"panel-1","quantity":2}],
        "sheets":[{"width_mm":86,"height_mm":36}],"spacing_mm":5,"edge_spacing_mm":1}))
        .unwrap(),
    )
    .unwrap();
    let mut args: Vec<&std::ffi::OsStr> = vec![
        "nest".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        request.as_os_str(),
        "--out-dir".as_ref(),
        output.as_os_str(),
        "--seconds".as_ref(),
        "1".as_ref(),
        "--repeatable".as_ref(),
        "--time-limit".as_ref(),
        "15".as_ref(),
        "--common-line".as_ref(),
        "--common-line-bonus".as_ref(),
        "--tool-paths".as_ref(),
    ];
    let run = nestbolt(&args);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let report: Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(report["validation"]["valid"], true);
    let common = &report["common_line"][0];
    assert_eq!(common["kerf_mm"], 0.0);
    assert!((common["shared_length_mm"].as_f64().unwrap() - 30.0).abs() < 0.01);
    let job: Value = serde_json::from_slice(&fs::read(output.join("job.json")).unwrap()).unwrap();
    assert_eq!(job["clearance"], 0.0);
    let saved: Value =
        serde_json::from_slice(&fs::read(output.join("request.json")).unwrap()).unwrap();
    assert_eq!(saved["common_line"]["tool_paths"], true);
    let svg = fs::read_to_string(output.join("sheet-0.svg")).unwrap();
    let cut = svg.split(r#"<g id="CUT""#).nth(1).unwrap();
    let cut = cut.split("</g>").next().unwrap();
    // Both outlines lose their shared edge: open paths only.
    assert_eq!(cut.matches("<path").count(), 2);
    assert!(!cut.contains('Z'));
    assert!(svg.contains(r#"<g id="COMMON""#));

    // Two open outline pieces and the shared edge: three pierces.
    let saved_request = output.join("request.json");
    let layout = output.join("layout.json");
    let quote = nestbolt(&[
        "quote".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        saved_request.as_os_str(),
        "--layout".as_ref(),
        layout.as_os_str(),
    ]);
    assert!(
        quote.status.success(),
        "{}",
        String::from_utf8_lossy(&quote.stderr)
    );
    let quote: Value = serde_json::from_slice(&quote.stdout).unwrap();
    assert_eq!(quote["total_pierces"], 3);

    // The drawn lines already include the kerf.
    args.push("--kerf".as_ref());
    args.push("0.2".as_ref());
    let run = nestbolt(&args);
    assert!(!run.status.success());
}

#[test]
fn lightburn_import_and_direct_nest_preserve_editable_units_and_sheet_files() {
    let dir = temp("lightburn");
    let source = dir.join("roundtrip.lbrn2");
    let original = include_str!("../../core/tests/fixtures/roundtrip.lbrn2");
    fs::write(&source, original).unwrap();
    let library = import(&dir, std::slice::from_ref(&source));
    let saved: Value = serde_json::from_slice(&fs::read(&library).unwrap()).unwrap();
    assert_eq!(saved["lightburn"]["xml"], original);
    assert_eq!(saved["parts"][0]["components"].as_array().unwrap().len(), 2);
    let request =
        json!({"sheets":[{"width_mm":34,"height_mm":24}],"spacing_mm":1,"edge_spacing_mm":0.5});
    let request_path = dir.join("lightburn-request.json");
    fs::write(&request_path, serde_json::to_vec(&request).unwrap()).unwrap();
    for input in [&library, &source] {
        let run = nest(&dir, input, request.clone(), "1");
        assert_eq!(run.metrics()["placed_parts"], 3);
        assert_eq!(run.job["parts"][0]["geometry"].as_array().unwrap().len(), 2);
        let files = run.report["files"].as_array().unwrap();
        assert!(files.len() >= 2);
        for (i, file) in files.iter().enumerate() {
            assert_eq!(file.as_str().unwrap(), format!("roundtrip_sheet-{i}.lbrn2"));
            let xml = fs::read_to_string(run.dir.join(file.as_str().unwrap())).unwrap();
            assert!(xml.contains("Original MIT rigid-unit integration fixture"));
            assert!(xml.contains("<kerf Value=\"0.2\""));
            let doc = nestbolt_core::lightburn::Document::read(&xml, 0.005).unwrap();
            assert!(doc.scene.mirror_x);
            assert!(
                doc.scene
                    .shapes
                    .iter()
                    .any(|s| s.fixed && s.bounds_mm == Some([0.0, 0.0, 34.0, 24.0]))
            );
        }
        let reexport = run.dir.join("without-outline");
        let output = nestbolt(&[
            "export".as_ref(),
            "--library".as_ref(),
            input.as_os_str(),
            "--request".as_ref(),
            request_path.as_os_str(),
            "--layout".as_ref(),
            run.dir.join("layout.json").as_os_str(),
            "--out-dir".as_ref(),
            reexport.as_os_str(),
            "--sheet-outline".as_ref(),
            "false".as_ref(),
        ]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        for file in fs::read_dir(reexport).unwrap() {
            let xml = fs::read_to_string(file.unwrap().path()).unwrap();
            let doc = nestbolt_core::lightburn::Document::read(&xml, 0.005).unwrap();
            assert!(
                !doc.scene
                    .shapes
                    .iter()
                    .any(|s| s.fixed && s.bounds_mm == Some([0.0, 0.0, 34.0, 24.0]))
            );
        }
    }
}

#[test]
fn standalone_lightburn_open_lines_nest_without_becoming_closed_cuts() {
    let dir = temp("open-lines");
    let source = dir.join("open-lines.lbrn2");
    let original = include_str!("../../core/tests/fixtures/open-lines.lbrn2");
    fs::write(&source, original).unwrap();
    let library = import(&dir, std::slice::from_ref(&source));
    let saved: Value = serde_json::from_slice(&fs::read(&library).unwrap()).unwrap();
    assert_eq!(saved["lightburn"]["xml"], original);
    assert_eq!(saved["parts"].as_array().unwrap().len(), 4);
    for input in [&library, &source] {
        let run = nest(
            &dir,
            input,
            json!({"sheets":[{"width_mm":100,"height_mm":80}],"spacing_mm":1,"edge_spacing_mm":1}),
            "1",
        );
        assert_eq!(run.metrics()["placed_parts"], 4);
        let mut paths = 0;
        for file in run.report["files"].as_array().unwrap() {
            let xml = fs::read_to_string(run.dir.join(file.as_str().unwrap())).unwrap();
            let doc = nestbolt_core::lightburn::Document::read(&xml, 0.005).unwrap();
            for shape in doc.scene.shapes.iter().filter(|s| !s.fixed) {
                assert_eq!(shape.kind, "Path");
                assert_eq!(shape.paths.len(), 1);
                assert!(!shape.paths[0].closed);
                paths += 1;
            }
            assert!(xml.contains("<Notes Value=\"Keep these paths open\"/>"));
        }
        assert_eq!(paths, 4);
    }
}

#[test]
fn legacy_lightburn_nests_and_exports_modern_paths() {
    let dir = temp("legacy-lightburn");
    let source = dir.join("legacy.lbrn");
    let original = include_str!("../../core/tests/fixtures/legacy.lbrn");
    fs::write(&source, original).unwrap();
    let library = import(&dir, std::slice::from_ref(&source));
    let saved: Value = serde_json::from_slice(&fs::read(library).unwrap()).unwrap();
    assert_eq!(saved["lightburn"]["xml"], original);
    let run = nest(
        &dir,
        &source,
        json!({"sheets":[{"width_mm":34,"height_mm":14}],"spacing_mm":1,"edge_spacing_mm":0.5}),
        "1",
    );
    assert_eq!(run.metrics()["placed_parts"], 1);
    assert_eq!(run.report["files"], json!(["legacy_sheet-0.lbrn2"]));
    let xml = fs::read_to_string(run.dir.join("legacy_sheet-0.lbrn2")).unwrap();
    let doc = nestbolt_core::lightburn::Document::read(&xml, 0.005).unwrap();
    assert_eq!(doc.scene.format_version, 1);
    assert_eq!(xml.matches("<VertList>").count(), 2);
    assert_eq!(xml.matches("<PrimList>").count(), 2);
    assert!(xml.contains("Future=\"a &amp; b\""));
    assert!(xml.contains("StartV=\"1\""));
}

#[test]
fn svg_point_lists_preserve_cutouts_or_fail_before_writing_the_library() {
    let dir = temp("point-lists");
    let input = dir.join("frame.svg");
    fs::write(
        &input,
        include_str!("../../core/tests/fixtures/compact-points.svg"),
    )
    .unwrap();
    let path = import(&dir, std::slice::from_ref(&input));
    let library: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(library["parts"][0]["holes"].as_array().unwrap().len(), 1);
    assert!((library["parts"][0]["area_mm2"].as_f64().unwrap() - 1000.0).abs() < 1e-9);
    fs::write(
        &input,
        include_str!("../../core/tests/fixtures/malformed-points.svg"),
    )
    .unwrap();
    let output = dir.join("broken.json");
    let result = nestbolt(&[
        "import".as_ref(),
        input.as_os_str(),
        "--output".as_ref(),
        output.as_os_str(),
    ]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("Correct the coordinate pairs"));
    assert!(!output.exists());
}

#[test]
fn svg_page_dimensions_and_dxf_width_warnings_reach_cli_imports() {
    let dir = temp("viewport-widths");
    let svg = dir.join("viewport.svg");
    let dxf = dir.join("width.dxf");
    fs::write(&svg, include_str!("../../core/tests/fixtures/viewport.svg")).unwrap();
    fs::write(
        &dxf,
        include_str!("../../core/tests/fixtures/polyline-width.dxf"),
    )
    .unwrap();
    let inch = dir.join("inch-hole.svg");
    fs::write(
        &inch,
        include_str!("../../core/tests/fixtures/inch-hole.svg"),
    )
    .unwrap();
    let path = import(&dir, &[svg, dxf, inch]);
    let library: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(library["parts"].as_array().unwrap().len(), 3);
    assert_eq!(library["parts"][2]["holes"].as_array().unwrap().len(), 1);
    for (value, expected) in library["parts"][0]["bounds_mm"]
        .as_array()
        .unwrap()
        .iter()
        .zip([65.4, -62.7, 85.4, -42.7])
    {
        assert!((value.as_f64().unwrap() - expected).abs() < 1e-9);
    }
    assert_eq!(
        library["parts"][1]["bounds_mm"],
        json!([0.0, 0.0, 10.0, 5.0])
    );
    assert!(
        library["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("polyline widths ignored"))
    );
}

#[test]
fn prearranged_sheet_is_discovered_and_used_without_nesting_the_boundary() {
    let dir = temp("imported-sheet");
    let source = dir.join("arranged.svg");
    fs::write(
        &source,
        include_str!("../../core/tests/fixtures/prearranged-sheet.svg"),
    )
    .unwrap();
    let library = dir.join("library.json");
    let imported = nestbolt(&[
        "import".as_ref(),
        source.as_os_str(),
        "--output".as_ref(),
        library.as_os_str(),
        "--sheet-layers".as_ref(),
        "SHEET".as_ref(),
    ]);
    assert!(
        imported.status.success(),
        "{}",
        String::from_utf8_lossy(&imported.stderr)
    );
    let response: Value = serde_json::from_slice(&imported.stdout).unwrap();
    assert_eq!(response["sheet_outlines"][0]["id"], "arranged-sheet-1");
    let disabled_library = dir.join("without-stock.json");
    let disabled = nestbolt(&[
        "import".as_ref(),
        source.as_os_str(),
        "--output".as_ref(),
        disabled_library.as_os_str(),
        "--sheet-layers".as_ref(),
    ]);
    assert!(
        disabled.status.success(),
        "{}",
        String::from_utf8_lossy(&disabled.stderr)
    );
    let disabled: Value = serde_json::from_slice(&disabled.stdout).unwrap();
    assert!(disabled["sheet_outlines"].as_array().unwrap().is_empty());
    let value: Value = serde_json::from_slice(&fs::read(&library).unwrap()).unwrap();
    assert_eq!(value["parts"].as_array().unwrap().len(), 2);
    assert_eq!(value["sheet_outlines"][0]["width_mm"], 200.0);
    let run = nest(
        &dir,
        &library,
        json!({"sheets":[{"from_import":"arranged-sheet-1","count":1}],"spacing_mm":1,"edge_spacing_mm":1}),
        "1",
    );
    assert_eq!(run.metrics()["placed_parts"], 2);
    assert_eq!(run.job["stocks"][0]["width"], 200.0);
    assert_eq!(
        run.job["stocks"][0]["outline"][0]["holes"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn explicit_gap_repair_reports_its_size_and_location() {
    let dir = temp("gap-repair");
    let source = dir.join("gap.svg");
    let library = dir.join("library.json");
    fs::write(&source,r#"<svg width="50mm" viewBox="0 0 50 50"><path id="outline" d="M0 0 H20 V20 H0 V0.2"/><rect x="30" width="10" height="10"/></svg>"#).unwrap();
    let failed = nestbolt(&[
        "import".as_ref(),
        source.as_os_str(),
        "--output".as_ref(),
        library.as_os_str(),
    ]);
    assert!(!failed.status.success());
    let error = String::from_utf8_lossy(&failed.stderr);
    assert!(error.contains("Close gaps up to 0.200000 mm"), "{error}");
    assert!(error.contains("add --close-gaps 0.2\n"), "{error}");
    assert!(String::from_utf8_lossy(&failed.stderr).contains("no partial library was created"));
    assert!(!library.exists());
    let repaired = nestbolt(&[
        "import".as_ref(),
        source.as_os_str(),
        "--output".as_ref(),
        library.as_os_str(),
        "--close-gaps".as_ref(),
        "0.2".as_ref(),
    ]);
    assert!(
        repaired.status.success(),
        "{}",
        String::from_utf8_lossy(&repaired.stderr)
    );
    let response: Value = serde_json::from_slice(&repaired.stdout).unwrap();
    assert_eq!(response["parts"].as_array().unwrap().len(), 2);
    assert_eq!(
        response["imports"][0]["report"]["closed_gaps"][0]["size_mm"],
        0.2
    );
    assert_eq!(
        response["imports"][0]["report"]["closed_gaps"][0]["from_mm"],
        json!([0.0, -0.2])
    );
}

#[test]
fn layers_and_colors_select_cuts_and_report_ignored_entities() {
    let dir = temp("layers");
    let source = dir.join("layers.svg");
    fs::write(&source,r##"<svg width="100mm" viewBox="0 0 100 100"><g id="CUT" stroke="black"><rect width="20" height="20"/></g><g id="SCORE" stroke="red"><rect x="40" width="10" height="10"/><text>label</text></g></svg>"##).unwrap();
    for (flag, value, expected_x) in [("--layers", "SCORE", 40.0), ("--colors", "#000000", 0.0)] {
        let out = dir.join(format!("{flag}.json"));
        let result = nestbolt(&[
            "import".as_ref(),
            source.as_os_str(),
            "--output".as_ref(),
            out.as_os_str(),
            flag.as_ref(),
            value.as_ref(),
        ]);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let library: Value = serde_json::from_slice(&fs::read(out).unwrap()).unwrap();
        assert_eq!(library["parts"][0]["bounds_mm"][0], expected_x);
        assert_eq!(library["parts"].as_array().unwrap().len(), 1);
        assert_eq!(
            library["imports"][0]["report"]["layers"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert!(
            library["warnings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w.as_str().unwrap().contains("text"))
        );
    }
}

#[test]
fn cleanup_counts_are_in_the_import_report() {
    let dir = temp("cleanup");
    let source = dir.join("cleanup.svg");
    fs::write(&source,r#"<svg width="100mm" viewBox="0 0 100 100"><path d="M0 0 H12 M8 0 H20 V20 H0 V0 M20 0 V20 M0 0 L0 0"/></svg>"#).unwrap();
    let library = import(&dir, &[source]);
    let value: Value = serde_json::from_slice(&fs::read(library).unwrap()).unwrap();
    assert_eq!(value["parts"].as_array().unwrap().len(), 1);
    assert_eq!(
        value["imports"][0]["report"]["cleanup"],
        json!({"duplicate_segments_removed":1,"zero_length_segments_removed":1,"overlapping_segments_merged":1})
    );
}

#[test]
fn closed_retraces_keep_holes_and_report_preserved_overlaps() {
    let dir = temp("closed-retrace");
    let source = dir.join("closed.svg");
    fs::write(
        &source,
        include_str!("../../core/tests/fixtures/closed-retrace.svg"),
    )
    .unwrap();
    let library = import(&dir, &[source]);
    let value: Value = serde_json::from_slice(&fs::read(library).unwrap()).unwrap();
    assert_eq!(value["parts"].as_array().unwrap().len(), 1);
    assert_eq!(value["parts"][0]["holes"].as_array().unwrap().len(), 1);
    assert_eq!(
        value["imports"][0]["report"]["cleanup"]["closed_path_overlaps_preserved"],
        2
    );
    let overlap = value["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .position(|w| w.as_str().unwrap().contains("keep closed paths connected"))
        .expect("retained overlap warning");
    assert_eq!(
        value["imports"][0]["report"]["entries"][overlap],
        json!({"kind":"overlaps_kept","sources":[{"layer":"0","entity":"path"},{"layer":"0","entity":"path"}]})
    );
}

#[test]
fn legacy_dxf_bytes_and_missing_units_are_explicit() {
    let dir = temp("encoding-units");
    let source = dir.join("legacy.dxf");
    let drawing = "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1009\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n8\nCUT_Ø\n70\n1\n90\n4\n10\n0\n20\n0\n10\n20\n20\n0\n10\n20\n20\n10\n10\n0\n20\n10\n0\nENDSEC\n0\nEOF\n";
    fs::write(
        &source,
        drawing.chars().map(|c| c as u8).collect::<Vec<_>>(),
    )
    .unwrap();
    for (unit, width) in [("1", 20.0), ("25.4", 508.0)] {
        let out = dir.join(format!("units-{unit}.json"));
        let result = nestbolt(&[
            "import".as_ref(),
            source.as_os_str(),
            "--output".as_ref(),
            out.as_os_str(),
            "--layers".as_ref(),
            "CUT_Ø".as_ref(),
            "--dxf-unit-mm".as_ref(),
            unit.as_ref(),
        ]);
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let library: Value = serde_json::from_slice(&fs::read(out).unwrap()).unwrap();
        assert_eq!(library["parts"][0]["bounds_mm"][2], width);
        assert_eq!(library["imports"][0]["report"]["units"]["declared"], false);
        assert_eq!(
            library["imports"][0]["report"]["units"]["possible_inches"],
            true
        );
    }
}

struct Nested {
    dir: PathBuf,
    report: Value,
    layout: Value,
    job: Value,
}

impl Nested {
    fn metrics(&self) -> &Value {
        &self.report["validation"]["metrics"]
    }

    /// The separate checker's verdict on the written job and layout.
    fn validate(&self) -> Value {
        let out = nestbolt(&[
            "validate".as_ref(),
            "--job".as_ref(),
            self.dir.join("job.json").as_os_str(),
            "--layout".as_ref(),
            self.dir.join("layout.json").as_os_str(),
        ]);
        let report: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(out.status.success(), report["valid"] == true);
        report
    }

    fn placements(&self, part: &str) -> Vec<&Value> {
        self.layout["placements"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["part_id"] == part)
            .collect()
    }
}

fn nest(dir: &Path, library: &Path, request: Value, seconds: &str) -> Nested {
    let request_path = dir.join(format!(
        "request-{}.json",
        fs::read_dir(dir).unwrap().count()
    ));
    fs::write(&request_path, serde_json::to_vec_pretty(&request).unwrap()).unwrap();
    let out_dir = dir.join(format!("run-{}", fs::read_dir(dir).unwrap().count()));
    let out = nestbolt(&[
        "nest".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        request_path.as_os_str(),
        "--out-dir".as_ref(),
        out_dir.as_os_str(),
        "--seconds".as_ref(),
        seconds.as_ref(),
        "--repeatable".as_ref(),
        // CI runners can be more than twice as slow as the reference PC; the
        // work budget stays the same, so the layout does too.
        "--time-limit".as_ref(),
        "120".as_ref(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let read = |name: &str| -> Value {
        serde_json::from_slice(&fs::read(out_dir.join(name)).unwrap()).unwrap()
    };
    let nested = Nested {
        report: read("report.json"),
        layout: read("layout.json"),
        job: read("job.json"),
        dir: out_dir,
    };
    assert_eq!(nested.report["validation"]["valid"], true);
    assert_eq!(nested.validate()["valid"], true, "the separate check fails");
    nested
}

fn sheet(w: f64, h: f64, margin: f64) -> Value {
    json!({"width_mm": w, "height_mm": h,
           "margins_mm": {"left": margin, "right": margin, "bottom": margin, "top": margin}})
}

// examples/parts.svg imports as parts-1 frame (80 x 60, 60 x 40 window),
// parts-2 washer (24 mm, 10 mm hole), parts-3 bracket, parts-4 elliptical tab.
const FRAME: &str = "parts-1";
const WASHER: &str = "parts-2";
const BRACKET: &str = "parts-3";
const TAB: &str = "parts-4";

#[test]
fn several_sheet_sizes_margins_and_capped_counts() {
    let dir = temp("sheets");
    let library = import(&dir, &[example("parts.svg")]);
    let mut small = sheet(120.0, 120.0, 10.0);
    small["id"] = json!("small");
    small["count"] = json!(1);
    let mut large = sheet(200.0, 150.0, 5.0);
    large["id"] = json!("large");
    let run = nest(
        &dir,
        &library,
        json!({"parts": [{"id": BRACKET, "quantity": 14}], "sheets": [small, large],
               "spacing_mm": 1, "edge_spacing_mm": 1}),
        "3",
    );
    assert_eq!(run.metrics()["placed_parts"], 14);
    let stocks: Vec<_> = run.layout["sheets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["stock_id"].as_str().unwrap().to_owned())
        .collect();
    assert!(stocks.iter().filter(|s| *s == "small").count() <= 1);
    assert!(stocks.len() >= 2, "14 brackets need more than one sheet");
    let job_stocks = run.job["stocks"].as_array().unwrap();
    assert_eq!(job_stocks[0]["count"], 1);
    assert_eq!(job_stocks[0]["margins"]["left"], 10.0);
    assert!(
        job_stocks[1]["count"].is_null(),
        "unlimited stays unlimited"
    );
}

#[test]
fn fewest_sheets_with_the_offcut_at_one_end() {
    let dir = temp("multi");
    let library = import(&dir, &[example("parts.svg")]);
    // 16 washers fit a 100 mm square in a 4 x 4 grid, so 20 need two sheets.
    let run = nest(
        &dir,
        &library,
        json!({"parts": [{"id": WASHER, "quantity": 20}], "sheets": [sheet(105.0, 105.0, 2.5)],
               "spacing_mm": 1, "edge_spacing_mm": 0}),
        "4",
    );
    let m = run.metrics();
    assert_eq!(m["placed_parts"], 20);
    assert_eq!(m["sheets_used"], 2);
    // Material is (sheets - 1) + used fraction of the last sheet: the leftover
    // washers are pushed together, leaving one offcut.
    assert!(m["normalized_material"].as_f64().unwrap() < 1.5, "{m}");
    assert!(m["trailing_offcut_area"].as_f64().unwrap() > 0.5 * 105.0 * 105.0);
}

#[test]
fn near_full_width_dxf_order_preserves_the_inserts_and_their_drill_circles() {
    let dir = temp("edge-fit-order");
    let order = example("edge-fit-order");
    let drawings = order.join("drawings");
    let library = import(
        &dir,
        &[
            drawings.join("01_Panel_4mm_S235JR_1stk.dxf"),
            drawings.join("02_Frame_4mm_S235JR_4stk.dxf"),
            drawings.join("03_Insert_4mm_S235JR_4stk.dxf"),
        ],
    );
    let request = serde_json::from_slice(&fs::read(order.join("request.json")).unwrap()).unwrap();
    let run = nest(&dir, &library, request, "1");
    assert_eq!(run.metrics()["placed_parts"], 9);
    assert_eq!(run.metrics()["sheets_used"], 5);
    assert_eq!(run.report["parts_in_holes"], 4);

    // The panel needs its own sheet. Each frame carries one two-hole insert.
    // Sheet order and placement can change as the search evolves.
    let mut exports = Vec::new();
    for i in 0..5 {
        let dxf = fs::read_to_string(run.dir.join(format!("sheet-{i}.dxf"))).unwrap();
        let count = |kind: &str| dxf.lines().filter(|line| *line == kind).count();
        exports.push((count("LWPOLYLINE"), count("CIRCLE")));
    }
    exports.sort_unstable();
    assert_eq!(exports, [(1, 0), (3, 2), (3, 2), (3, 2), (3, 2)]);
}

#[test]
fn small_parts_go_inside_holes() {
    let dir = temp("holes");
    let library = import(&dir, &[example("parts.svg")]);
    // The frame nearly fills the one sheet; the washers fit only in its window.
    let mut only = sheet(90.0, 70.0, 0.0);
    only["count"] = json!(1);
    let run = nest(
        &dir,
        &library,
        json!({"parts": [{"id": FRAME, "quantity": 1}, {"id": WASHER, "quantity": 2}],
               "sheets": [only], "spacing_mm": 1, "edge_spacing_mm": 1}),
        "2",
    );
    assert_eq!(run.metrics()["placed_parts"], 3);
    assert!(run.report["parts_in_holes"].as_u64().unwrap() >= 2);
}

#[test]
fn common_line_nests_two_inserts_in_the_only_available_window_when_enabled() {
    let dir = temp("common-holes");
    let library = import(&dir, &[example("parts.svg")]);
    for bonus in [false, true] {
        let output = dir.join(format!("bonus-{bonus}"));
        fs::create_dir(&output).unwrap();
        let run = nest(
            &output,
            &library,
            json!({
                "parts": [{"id": FRAME, "quantity": 1}, {"id": WASHER, "quantity": 2}],
                "sheets": [{"width_mm": 90, "height_mm": 70, "count": 1}],
                "spacing_mm": 1, "edge_spacing_mm": 1,
                "common_line": {"kerf_mm": 0.2, "search_bonus": bonus, "allow_part_in_hole": true}
            }),
            "2",
        );
        assert_eq!(run.metrics()["placed_parts"], 3);
        assert_eq!(run.report["parts_in_holes"], 2);
        assert_eq!(run.report["common_line"][0]["contours_without_common"], 6);
    }
}

#[test]
fn defects_and_remnant_outlines_stay_clear() {
    let dir = temp("defects");
    let library = import(&dir, &[example("parts.svg")]);
    let mut damaged = sheet(200.0, 100.0, 2.0);
    damaged["defects_mm"] =
        json!([{"outer": [[80, 30], [120, 30], [120, 70], [80, 70]], "holes": []}]);
    let mut remnant = sheet(150.0, 150.0, 0.0);
    // An L-shaped offcut: the top-right quarter is gone.
    remnant["outline_mm"] = json!([{"outer": [[0, 0], [150, 0], [150, 75], [75, 75], [75, 150], [0, 150]], "holes": []}]);
    remnant["count"] = json!(1);
    let run = nest(
        &dir,
        &library,
        json!({"parts": [{"id": TAB, "quantity": 30}], "sheets": [remnant, damaged],
               "spacing_mm": 1, "edge_spacing_mm": 1}),
        "3",
    );
    assert_eq!(run.metrics()["placed_parts"], 30);
    let stocks = run.job["stocks"].as_array().unwrap();
    assert_eq!(stocks[0]["outline"].as_array().unwrap().len(), 1);
    assert_eq!(stocks[1]["defects"].as_array().unwrap().len(), 1);
}

#[test]
fn part_and_edge_spacing_are_kept() {
    let dir = temp("spacing");
    let library = import(&dir, &[example("parts.svg")]);
    let run = nest(
        &dir,
        &library,
        json!({"parts": [{"id": BRACKET, "quantity": 6}, {"id": TAB, "quantity": 6}],
               "sheets": [sheet(200.0, 150.0, 0.0)], "spacing_mm": 3, "edge_spacing_mm": 4}),
        "3",
    );
    // The checked job adds the curve tolerance, so exact curves keep the gaps too.
    let gap = |k: &str| run.job[k].as_f64().unwrap();
    assert!(
        (3.0..3.05).contains(&gap("clearance")),
        "{}",
        run.job["clearance"]
    );
    assert!(
        (4.0..4.05).contains(&gap("edge_clearance")),
        "{}",
        run.job["edge_clearance"]
    );
    // The same layout fails a check that asks for far more spacing.
    let mut strict = run.job.clone();
    strict["clearance"] = json!(30.0);
    let strict_path = run.dir.join("strict-job.json");
    fs::write(&strict_path, serde_json::to_vec(&strict).unwrap()).unwrap();
    let out = nestbolt(&[
        "validate".as_ref(),
        "--job".as_ref(),
        strict_path.as_os_str(),
        "--layout".as_ref(),
        run.dir.join("layout.json").as_os_str(),
    ]);
    assert!(!out.status.success());
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["valid"], false);
}

#[test]
fn rotation_lists_steps_free_and_mirroring() {
    let dir = temp("rotation");
    let library = import(&dir, &[example("parts.svg")]);
    let run = nest(
        &dir,
        &library,
        json!({"parts": [
                  {"id": TAB, "quantity": 6, "rotations": {"kind": "list", "degrees": [0, 180]}},
                  {"id": BRACKET, "quantity": 4, "rotations": {"kind": "step", "degrees": 90}, "allow_mirror": true},
                  {"id": WASHER, "quantity": 4, "rotations": {"kind": "free"}},
                  {"id": FRAME, "quantity": 1, "rotations": {"kind": "list", "degrees": [0]}}],
               "sheets": [sheet(250.0, 200.0, 2.0)], "spacing_mm": 1, "edge_spacing_mm": 1}),
        "3",
    );
    let turns = |p: &Value| {
        let r = p["transform"]["rotation_radians"].as_f64().unwrap() / (PI / 2.0);
        r.rem_euclid(4.0)
    };
    let near = |x: f64, y: f64| (x - y).abs() < 1e-6 || (x - y).abs() > 4.0 - 1e-6;
    for p in run.placements(TAB) {
        assert!(near(turns(p), 0.0) || near(turns(p), 2.0), "{p}");
        assert_eq!(p["transform"]["mirrored"], false);
    }
    for p in run.placements(BRACKET) {
        assert!(near(turns(p), turns(p).round()), "{p}");
    }
    for p in run.placements(FRAME) {
        assert!(near(turns(p), 0.0), "{p}");
    }
    for p in run.placements(WASHER) {
        assert_eq!(p["transform"]["mirrored"], false);
    }
    assert_eq!(run.metrics()["placed_parts"], 15);
}

#[test]
fn free_rotation_fits_a_part_between_quarter_turns_or_names_it() {
    // A 1020 x 10 mm strip fits a 1000 x 300 mm sheet only about 12 to 16
    // degrees off a quarter turn; a 1100 mm strip is longer than the diagonal.
    let dir = temp("free-fit");
    let mut inputs = vec![];
    for (name, length) in [("strip", 1020), ("long", 1100)] {
        let path = dir.join(format!("{name}.dxf"));
        fs::write(
            &path,
            format!(
                "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
                 0\nLWPOLYLINE\n8\n0\n90\n4\n70\n1\n10\n0\n20\n0\n10\n{length}\n20\n0\n\
                 10\n{length}\n20\n10\n10\n0\n20\n10\n0\nENDSEC\n0\nEOF\n"
            ),
        )
        .unwrap();
        inputs.push(path);
    }
    let library = import(&dir, &inputs);
    let request = |id: &str| {
        json!({"parts": [{"id": id, "quantity": 1, "rotations": {"kind": "free"}}],
               "sheets": [sheet(1000.0, 300.0, 0.0)], "spacing_mm": 1, "edge_spacing_mm": 0})
    };
    let run = nest(&dir, &library, request("strip-1"), "3");
    let placed = run.placements("strip-1");
    assert_eq!(placed.len(), 1);
    let turns = placed[0]["transform"]["rotation_radians"].as_f64().unwrap() / (PI / 2.0);
    assert!((turns - turns.round()).abs() * 90.0 > 10.0, "{}", placed[0]);

    let request_path = dir.join("long-request.json");
    fs::write(&request_path, request("long-1").to_string()).unwrap();
    let out_dir = dir.join("long-run");
    let out = nestbolt(&[
        "nest".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        request_path.as_os_str(),
        "--out-dir".as_ref(),
        out_dir.as_os_str(),
        "--seconds".as_ref(),
        "30".as_ref(),
        "--repeatable".as_ref(),
    ]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("part long-1 does not fit any sheet at its allowed rotations"),
        "{stderr}"
    );
    assert!(!out_dir.join("layout.json").exists());
}

#[test]
fn quantities_from_one_to_hundreds() {
    let dir = temp("quantity");
    let library = import(&dir, &[example("parts.svg")]);
    let run = nest(
        &dir,
        &library,
        json!({"parts": [{"id": FRAME, "quantity": 1}, {"id": TAB, "quantity": 200}],
               "sheets": [sheet(600.0, 400.0, 5.0)], "spacing_mm": 1, "edge_spacing_mm": 1}),
        "5",
    );
    assert_eq!(run.metrics()["placed_parts"], 201);
    assert_eq!(run.placements(FRAME).len(), 1);
    assert_eq!(run.placements(TAB).len(), 200);
}

// Debug builds keep jagua-rs's and Sparrow's own consistency checks, which
// recheck the whole layout after every change: 2,001 parts would take minutes.
// check.py runs this test in release.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "upstream debug assertions slow thousands of parts"
)]
fn jobs_of_more_than_two_thousand_parts() {
    let dir = temp("large");
    let library = import(&dir, &[example("parts.svg")]);
    let run = nest(
        &dir,
        &library,
        json!({"parts": [{"id": WASHER, "quantity": 1001}, {"id": TAB, "quantity": 1000}],
               "sheets": [sheet(2000.0, 1250.0, 5.0)], "spacing_mm": 1, "edge_spacing_mm": 1}),
        "2",
    );
    assert_eq!(run.metrics()["placed_parts"], 2001);
    assert_eq!(run.placements(WASHER).len(), 1001);
    assert_eq!(run.placements(TAB).len(), 1000);
}

#[test]
fn fill_modes_place_the_most_area_or_priority() {
    let dir = temp("fill");
    let library = import(&dir, &[example("parts.svg")]);
    let mut one = sheet(100.0, 100.0, 0.0);
    one["count"] = json!(1);
    let area = nest(
        &dir,
        &library,
        json!({"parts": [{"id": WASHER, "quantity": 40}], "sheets": [one.clone()],
               "spacing_mm": 1, "edge_spacing_mm": 0, "mode": "fill_area"}),
        "3",
    );
    let placed = area.metrics()["placed_parts"].as_u64().unwrap();
    assert!((10..40).contains(&placed), "{placed}");
    let priority = nest(
        &dir,
        &library,
        json!({"parts": [{"id": BRACKET, "quantity": 2, "priority": 10},
                         {"id": WASHER, "quantity": 40, "priority": 1}],
               "sheets": [one], "spacing_mm": 1, "edge_spacing_mm": 0, "mode": "fill_priority"}),
        "3",
    );
    assert_eq!(priority.placements(BRACKET).len(), 2);
    assert!(priority.metrics()["placed_priority"].as_f64().unwrap() >= 20.0);
    let levels = &priority.metrics()["placed_by_priority"];
    assert_eq!(
        levels[0],
        json!({"priority": 10.0, "placed": 2, "requested": 2})
    );
    assert_eq!(levels[1]["requested"], 40);
    assert!(area.metrics().get("placed_by_priority").is_none());
}

#[test]
fn svg_and_dxf_in_curves_out_and_re_export() {
    let dir = temp("formats");
    let library = import(
        &dir,
        &[
            example("fidelity/curves-mm.svg"),
            example("fidelity/plate-in.dxf"),
        ],
    );
    let parts: Value = serde_json::from_slice(&fs::read(&library).unwrap()).unwrap();
    let ids: Vec<_> = parts["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap().to_owned())
        .collect();
    assert!(ids.iter().any(|i| i.starts_with("plate-in")));
    assert!(ids.iter().any(|i| i.starts_with("curves-mm")));
    let request = json!({"parts": [], "sheets": [sheet(400.0, 300.0, 5.0)],
                         "spacing_mm": 1, "edge_spacing_mm": 1});
    let run = nest(&dir, &library, request.clone(), "3");
    let svg = fs::read_to_string(run.dir.join("sheet-0.svg")).unwrap();
    let dxf = fs::read_to_string(run.dir.join("sheet-0.dxf")).unwrap();
    assert!(svg.contains(r##"<g id="CUT" fill="none" stroke="#000000""##));
    assert!(dxf.contains("2\nCUT\n70\n0\n62\n7\n420\n0\n"));
    assert!(dxf.contains("\n8\nCUT\n62\n256\n"));
    // Curves are transformed, not re-polygonised: SVG arcs/Béziers and DXF arcs.
    assert!(
        svg.contains(" A ") || svg.contains(" C "),
        "no curves in SVG"
    );
    assert!(
        dxf.contains("\nARC\n") || dxf.contains("\nELLIPSE\n"),
        "no arcs in DXF"
    );
    // `export` re-writes the same files from the layout.
    let again = dir.join("export");
    let request_path = dir.join("export-request.json");
    fs::write(&request_path, serde_json::to_vec(&request).unwrap()).unwrap();
    let out = nestbolt(&[
        "export".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        request_path.as_os_str(),
        "--layout".as_ref(),
        run.dir.join("layout.json").as_os_str(),
        "--out-dir".as_ref(),
        again.as_os_str(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(fs::read_to_string(again.join("sheet-0.svg")).unwrap(), svg);
    assert_eq!(fs::read_to_string(again.join("sheet-0.dxf")).unwrap(), dxf);
    // The exported drawing imports again with every part.
    let back_dir = temp("formats-back");
    let back = import(&back_dir, &[run.dir.join("sheet-0.svg")]);
    let back: Value = serde_json::from_slice(&fs::read(back).unwrap()).unwrap();
    assert_eq!(
        back["parts"].as_array().unwrap().len() as u64,
        run.metrics()["placed_parts"].as_u64().unwrap()
    );
}

#[test]
fn repeatable_budgets_give_the_same_layout() {
    let dir = temp("repeat");
    let library = import(&dir, &[example("parts.svg")]);
    let request: Value =
        serde_json::from_slice(&fs::read(example("nest-request.json")).unwrap()).unwrap();
    let first = nest(&dir, &library, request.clone(), "2");
    let second = nest(&dir, &library, request, "2");
    assert_eq!(first.report["repeatable"], true);
    assert_eq!(first.layout, second.layout);
}

#[test]
fn several_searches_keep_the_best_seed() {
    let dir = temp("threads");
    let library = import(&dir, &[example("parts.svg")]);
    let run = |name: &str, seed: &str, more: &[&str]| {
        let out_dir = dir.join(name);
        let request = example("nest-request.json");
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "nest".as_ref(),
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            request.as_os_str(),
            "--out-dir".as_ref(),
            out_dir.as_os_str(),
            "--seconds".as_ref(),
            "1".as_ref(),
            "--time-limit".as_ref(),
            "120".as_ref(),
            "--repeatable".as_ref(),
            "--seed".as_ref(),
            seed.as_ref(),
        ];
        args.extend(more.iter().map(std::ffi::OsStr::new));
        let out = nestbolt(&args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let read = |file: &str| -> Value {
            serde_json::from_slice(&fs::read(out_dir.join(file)).unwrap()).unwrap()
        };
        (read("layout.json"), read("report.json"))
    };
    let material = |report: &Value| {
        report["validation"]["metrics"]["material_area"]
            .as_f64()
            .unwrap()
    };
    let alone: Vec<_> = ["5", "6", "7"].iter().map(|s| run(s, s, &[])).collect();
    let (layout, report) = run("together", "5", &["--threads", "3"]);
    assert_eq!(
        (&report["searches"], &alone[0].1["searches"]),
        (&3.into(), &1.into())
    );
    assert_eq!(report["repeatable"], true);
    // The first of the best ones, exactly as it is alone.
    let best = alone
        .iter()
        .map(|(_, r)| material(r))
        .fold(f64::MAX, f64::min);
    let first = alone.iter().find(|(_, r)| material(r) == best).unwrap();
    assert_eq!((&report["seed"], &layout), (&first.1["seed"], &first.0));
}

#[test]
fn a_failure_counts_the_parts_of_the_search_that_placed_the_most() {
    let dir = temp("fullest");
    let library = import(&dir, &[example("parts.svg")]);
    let mut job: Value =
        serde_json::from_slice(&fs::read(example("nest-request.json")).unwrap()).unwrap();
    // An offcut with room for most of the 32 parts.
    let outline = [
        [0, 0],
        [230, 0],
        [230, 110],
        [138, 110],
        [138, 200],
        [0, 200],
    ];
    job["sheets"] = json!([{"width_mm": 230, "height_mm": 200, "count": 1,
        "outline_mm": [{"outer": outline}]}]);
    let request = dir.join("offcut.json");
    fs::write(&request, job.to_string()).unwrap();
    let held = |seed: &str, threads: &str| -> u32 {
        let out = nestbolt(&[
            "nest".as_ref(),
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            request.as_os_str(),
            "--out-dir".as_ref(),
            dir.join(format!("out-{seed}-{threads}")).as_os_str(),
            "--seconds".as_ref(),
            "1".as_ref(),
            "--time-limit".as_ref(),
            "120".as_ref(),
            "--repeatable".as_ref(),
            "--seed".as_ref(),
            seed.as_ref(),
            "--threads".as_ref(),
            threads.as_ref(),
        ]);
        let errors = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        let (_, count) = errors.split_once("The best layout found holds ").unwrap();
        count.split_once(" of 32 parts").unwrap().0.parse().unwrap()
    };
    let alone = ["5", "6", "7"].map(|seed| held(seed, "1"));
    assert_eq!(held("5", "3"), *alone.iter().max().unwrap(), "{alone:?}");
}

#[test]
fn a_failure_counts_the_parts_inside_others() {
    let dir = temp("held");
    let drawing = dir.join("frame.svg");
    // A frame that takes many of the small squares, and a larger square.
    fs::write(
        &drawing,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm"
        viewBox="0 0 200 100"><path fill-rule="evenodd" d="M0 0h48v48h-48zM4 4h40v40h-40z"/>
        <path d="M60 0h5v5h-5z"/><path d="M80 0h20v20h-20z"/></svg>"#,
    )
    .unwrap();
    let library = import(&dir, &[drawing]);
    let clipped = json!([{"outer": [[0, 0], [100, 0], [100, 90], [90, 100], [0, 100]]}]);
    // 88 of the 112 have a place. Counting a filled frame as one part, the
    // plain sheet gave 24 and the clipped one 68.
    for (name, outline, least) in [("plain", None, 50), ("clipped", Some(clipped), 76)] {
        let mut sheet = json!({"width_mm": 100, "height_mm": 100, "count": 1});
        if let Some(outline) = outline {
            sheet["outline_mm"] = outline;
        }
        let request = dir.join(format!("{name}.json"));
        let job = json!({
            "parts": [{"id": "frame-1", "quantity": 4}, {"id": "frame-2", "quantity": 100},
                {"id": "frame-3", "quantity": 8}],
            "sheets": [sheet], "spacing_mm": 1, "edge_spacing_mm": 0
        });
        fs::write(&request, job.to_string()).unwrap();
        let out = nestbolt(&[
            "nest".as_ref(),
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            request.as_os_str(),
            "--out-dir".as_ref(),
            dir.join(name).as_os_str(),
            "--seconds".as_ref(),
            "2".as_ref(),
            "--time-limit".as_ref(),
            "120".as_ref(),
            "--repeatable".as_ref(),
        ]);
        let errors = String::from_utf8_lossy(&out.stderr);
        let (_, count) = errors
            .split_once("The best layout found holds ")
            .unwrap_or_else(|| panic!("{name}: {errors}"));
        let held: u32 = count
            .split_once(" of 112 parts")
            .unwrap()
            .0
            .parse()
            .unwrap();
        assert!(held > least, "{name}: {held}");
    }
}

#[test]
fn version_names_the_command() {
    let out = nestbolt(&["--version".as_ref()]);
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8(out.stdout).unwrap().trim(),
        format!("nestbolt {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn lightburn_import_diagnostics_reach_cli_and_saved_library() {
    let dir = temp("native-diagnostics");
    let source = include_str!("../../core/tests/fixtures/native-diagnostics.lbrn2");
    let input = dir.join("native-diagnostics.lbrn2");
    let output = dir.join("library.json");
    fs::write(&input, source).unwrap();
    let result = nestbolt(&[
        "import".as_ref(),
        input.as_os_str(),
        "--output".as_ref(),
        output.as_os_str(),
    ]);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let reply: Value = serde_json::from_slice(&result.stdout).unwrap();
    let saved: Value = serde_json::from_slice(&fs::read(output).unwrap()).unwrap();
    assert_eq!(saved["lightburn"]["xml"], source);
    assert_eq!(saved["parts"].as_array().unwrap().len(), 4);
    assert_eq!(reply["warnings"], saved["warnings"]);
    let values: Vec<_> = reply["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap())
        .collect();
    assert_eq!(
        values.len(),
        values
            .iter()
            .copied()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        "each import explanation appears once"
    );
    let messages = reply["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    for required in [
        "LightBurn shape 2 (Path): nesting uses a bounding rectangle",
        "LightBurn shape 5 (Text): nesting uses a bounding rectangle",
        "LightBurn shape 7 (Bitmap): nesting uses a bounding rectangle",
        "native endpoint fallback for missing Bezier control points",
        "straight line segments with both controls absent: 1",
        "using embedded cached font outlines",
        "local fonts are not consulted",
    ] {
        assert!(messages.contains(required), "{messages}");
    }
    for excluded in [
        "LightBurn shape 1 (Text): nesting uses a bounding rectangle",
        "LightBurn shape 3 (Path): nesting uses a bounding rectangle",
    ] {
        assert!(!messages.contains(excluded), "{messages}");
    }
}

#[test]
fn offcut_quote_and_lightburn_send_work_end_to_end() {
    let dir = temp("shop-features");
    let library = import(&dir, &[example("parts.svg")]);
    let request_path = dir.join("request.json");
    fs::write(
        &request_path,
        serde_json::to_vec(&json!({
            "name": "shop-run",
            "parts": [{"id": "parts-3", "quantity": 4}],
            "sheets": [{"width_mm": 400, "height_mm": 300, "margins_mm": {"left": 5, "right": 5, "bottom": 5, "top": 5}}],
            "spacing_mm": 1.0,
            "edge_spacing_mm": 1.0
        }))
        .unwrap(),
    )
    .unwrap();
    let nest_dir = dir.join("nested");
    let nested = nestbolt(&[
        "nest".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        request_path.as_os_str(),
        "--out-dir".as_ref(),
        nest_dir.as_os_str(),
        "--seconds".as_ref(),
        "1".as_ref(),
        "--repeatable".as_ref(),
        "--time-limit".as_ref(),
        "30".as_ref(),
    ]);
    assert!(
        nested.status.success(),
        "{}",
        String::from_utf8_lossy(&nested.stderr)
    );
    let layout_path = nest_dir.join("layout.json");

    // 1) Extract reusable rectangular offcut and verify closed-loop re-import.
    let offcut_dir = dir.join("offcuts");
    let offcut_out = nestbolt(&[
        "offcut".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        request_path.as_os_str(),
        "--layout".as_ref(),
        layout_path.as_os_str(),
        "--out-dir".as_ref(),
        offcut_dir.as_os_str(),
        "--mode".as_ref(),
        "rectangular".as_ref(),
    ]);
    assert!(
        offcut_out.status.success(),
        "{}",
        String::from_utf8_lossy(&offcut_out.stderr)
    );
    let offcut_json: Value = serde_json::from_slice(&offcut_out.stdout).unwrap();
    assert!(
        !offcut_json["report"]["remnants"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(offcut_dir.join("offcut-report.json").exists());
    let offcut_svg = offcut_json["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f.as_str().unwrap().ends_with(".svg"))
        .unwrap()
        .as_str()
        .unwrap();
    let reimport_dir = dir.join("reimport");
    fs::create_dir_all(&reimport_dir).unwrap();
    let reimported = import(&reimport_dir, &[PathBuf::from(offcut_svg)]);
    let reimported_lib: Value = serde_json::from_slice(&fs::read(reimported).unwrap()).unwrap();
    assert!(
        !reimported_lib["sheet_outlines"]
            .as_array()
            .unwrap()
            .is_empty(),
        "exported offcut SVG should auto-discover on SHEET layer"
    );

    // 2) Quote JSON, CSV, and Markdown with shop pricing parameters.
    let quote_out = nestbolt(&[
        "quote".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        request_path.as_os_str(),
        "--layout".as_ref(),
        layout_path.as_os_str(),
        "--sheet-cost".as_ref(),
        "24.0".as_ref(),
        "--credit-offcut".as_ref(),
        "--cut-speed".as_ref(),
        "1200".as_ref(),
        "--pierce-seconds".as_ref(),
        "1.0".as_ref(),
        "--machine-rate".as_ref(),
        "60".as_ref(),
        "--setup-cost".as_ref(),
        "5.0".as_ref(),
        "--currency".as_ref(),
        "GBP".as_ref(),
    ]);
    assert!(
        quote_out.status.success(),
        "{}",
        String::from_utf8_lossy(&quote_out.stderr)
    );
    let quote_json: Value = serde_json::from_slice(&quote_out.stdout).unwrap();
    assert_eq!(quote_json["placed_parts"], 4);
    assert!(quote_json["net_cut_length_mm"].as_f64().unwrap() > 100.0);
    assert_eq!(quote_json["costs"]["currency"], "GBP");
    assert!(quote_json["costs"]["offcut_credit"].as_f64().unwrap() > 0.0);
    assert!(quote_json["costs"]["total_cost"].as_f64().unwrap() > 5.0);

    let csv_out = nestbolt(&[
        "quote".as_ref(),
        "--library".as_ref(),
        library.as_os_str(),
        "--request".as_ref(),
        request_path.as_os_str(),
        "--layout".as_ref(),
        layout_path.as_os_str(),
        "--format".as_ref(),
        "csv".as_ref(),
    ]);
    assert!(csv_out.status.success());
    assert!(String::from_utf8_lossy(&csv_out.stdout).contains("TOTAL,"));

    // 3) Send exported sheet to a local mock LightBurn 2.2 REST API listener.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        use std::io::{Read, Write};
        use std::net::Shutdown;
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
        let mut raw = Vec::new();
        let mut buf = [0_u8; 4096];
        let mut expected = None;
        while let Ok(n) = stream.read(&mut buf) {
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            if expected.is_none()
                && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
            {
                let end = pos + 4;
                let head = String::from_utf8_lossy(&raw[..end]);
                let cl = head
                    .lines()
                    .find_map(|line| {
                        let (k, v) = line.split_once(':')?;
                        k.trim()
                            .eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                expected = Some(end + cl);
            }
            if expected.is_some_and(|need| raw.len() >= need) {
                break;
            }
        }
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
            .unwrap();
        let _ = stream.flush();
        let _ = stream.shutdown(Shutdown::Both);
        String::from_utf8_lossy(&raw).into_owned()
    });
    let sheet_svg = nest_dir.join("sheet-0.svg");
    let send_out = Command::new(env!("CARGO_BIN_EXE_nestbolt"))
        .args(["lightburn-send", "--file"])
        .arg(&sheet_svg)
        .arg("--port")
        .arg(port.to_string())
        .env("LIGHTBURN_API_TOKEN", "0".repeat(64))
        .output()
        .unwrap();
    assert!(
        send_out.status.success(),
        "{}",
        String::from_utf8_lossy(&send_out.stderr)
    );
    let received = server.join().unwrap();
    assert!(received.starts_with("POST /api/file/upload HTTP/1.1"));
    assert!(received.contains("X-Filename: sheet-0.svg\r\n"));
    let (headers, file) = received.split_once("\r\n\r\n").unwrap();
    assert!(headers.contains(&format!("Authorization: Bearer {}", "0".repeat(64))));
    assert_eq!(file.as_bytes(), fs::read(sheet_svg).unwrap());
}

#[test]
fn placement_anchor_round_trips_through_nest_validate_and_export() {
    let dir = temp("placement-anchor");
    let library = import(&dir, &[example("parts.svg")]);
    let execute = |name: &str, field: Option<&str>, flag: Option<&str>| {
        let mut request = json!({"parts":[{"id":"parts-3","quantity":2}],
            "sheets":[{"width_mm":180,"height_mm":100}],"spacing_mm":1,"edge_spacing_mm":1});
        if let Some(field) = field {
            request["placement_anchor"] = json!(field);
        }
        let input = dir.join(format!("{name}.json"));
        fs::write(&input, serde_json::to_vec(&request).unwrap()).unwrap();
        let out = dir.join(name);
        let mut args = vec![
            "nest".as_ref(),
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            input.as_os_str(),
            "--out-dir".as_ref(),
            out.as_os_str(),
            "--seconds".as_ref(),
            "0.5".as_ref(),
            "--repeatable".as_ref(),
            "--time-limit".as_ref(),
            "30".as_ref(),
            "--seed".as_ref(),
            "7".as_ref(),
        ];
        if let Some(flag) = flag {
            args.push("--anchor".as_ref());
            args.push(flag.as_ref());
        }
        (nestbolt(&args), out)
    };
    let mut plain = None;
    let mut anchored = None;
    for (name, field, flag, effective) in [
        ("absent", None, None, None),
        ("file-none", Some("none"), None, None),
        ("flag-none", None, Some("none"), None),
        ("cleared", Some("bottom-right"), Some("none"), None),
        (
            "from-file",
            Some("bottom-right"),
            None,
            Some("bottom-right"),
        ),
        (
            "from-flag",
            Some("bottom-left"),
            Some("bottom-right"),
            Some("bottom-right"),
        ),
    ] {
        let (output, out) = execute(name, field, flag);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let saved = out.join("request.json");
        let layout = out.join("layout.json");
        let req: Value = serde_json::from_slice(&fs::read(&saved).unwrap()).unwrap();
        assert_eq!(
            req.get("placement_anchor"),
            effective.map(|s| json!(s)).as_ref()
        );
        let bytes = fs::read(&layout).unwrap();
        let report: Value =
            serde_json::from_slice(&fs::read(out.join("report.json")).unwrap()).unwrap();
        assert_eq!(report["repeatable"], true);
        if effective.is_none() {
            assert!(report.get("placement_anchor").is_none());
            assert_eq!(&bytes, plain.get_or_insert_with(|| bytes.clone()));
            continue;
        }
        assert_eq!(&bytes, anchored.get_or_insert_with(|| bytes.clone()));
        assert_ne!(&bytes, plain.as_ref().unwrap());
        let parsed: Value = serde_json::from_slice(&bytes).unwrap();
        let moves = report["placement_anchor"].as_array().unwrap();
        assert_eq!(moves.len(), parsed["sheets"].as_array().unwrap().len());
        assert_eq!(moves[0]["sheet_id"], parsed["sheets"][0]["id"]);
        assert_eq!(moves[0]["moved"], true);
        assert!(moves[0].get("reason").is_none());
        let checked = nestbolt(&[
            "validate".as_ref(),
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            saved.as_os_str(),
            "--layout".as_ref(),
            layout.as_os_str(),
        ]);
        assert!(
            checked.status.success(),
            "{}",
            String::from_utf8_lossy(&checked.stderr)
        );
        let validated: Value = serde_json::from_slice(&checked.stdout).unwrap();
        assert_eq!(validated["valid"], true);
        let again = dir.join(format!("{name}-export"));
        let exported = nestbolt(&[
            "export".as_ref(),
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            saved.as_os_str(),
            "--layout".as_ref(),
            layout.as_os_str(),
            "--out-dir".as_ref(),
            again.as_os_str(),
        ]);
        assert!(
            exported.status.success(),
            "{}",
            String::from_utf8_lossy(&exported.stderr)
        );
        let svgs: Vec<_> = report["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .filter(|name| name.ends_with(".svg"))
            .collect();
        assert_eq!(svgs.len(), moves.len());
        for file in svgs {
            assert_eq!(
                fs::read(out.join(file)).unwrap(),
                fs::read(again.join(file)).unwrap()
            );
        }
    }
    for bad in ["top-left", "bottom_left"] {
        for file in [false, true] {
            let (output, _) = execute(
                &format!("bad-{bad}-{file}"),
                file.then_some(bad),
                (!file).then_some(bad),
            );
            assert!(!output.status.success());
            let err = String::from_utf8_lossy(&output.stderr);
            assert!(err.contains(bad) && err.contains("bottom-left"), "{err}");
            assert!(
                err.contains(if file {
                    "unknown variant"
                } else {
                    "invalid value"
                }),
                "{err}"
            );
        }
    }
}

#[test]
fn keep_adds_parts_to_a_layout_and_nests_again_around_chosen_parts() {
    let dir = temp("keep");
    let library = import(&dir, &[example("parts.svg")]);
    let request = |brackets: u32, washers: u32| {
        json!({"parts":[{"id":BRACKET,"quantity":brackets},{"id":WASHER,"quantity":washers}],
            "sheets":[sheet(300.0, 200.0, 0.0)],"spacing_mm":1,"edge_spacing_mm":1})
    };
    let first = nest(&dir, &library, request(3, 2), "0.5");
    let first_layout = first.dir.join("layout.json");
    let execute = |name: &str, request: &Value, extra: &[&std::ffi::OsStr]| {
        let input = dir.join(format!("{name}.json"));
        fs::write(&input, serde_json::to_vec(request).unwrap()).unwrap();
        let out = dir.join(name);
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "nest".as_ref(),
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            input.as_os_str(),
            "--out-dir".as_ref(),
            out.as_os_str(),
            "--seconds".as_ref(),
            "0.5".as_ref(),
            "--repeatable".as_ref(),
            "--time-limit".as_ref(),
            "120".as_ref(),
        ];
        args.extend(extra);
        (nestbolt(&args), out)
    };
    let read = |path: &Path| -> Value { serde_json::from_slice(&fs::read(path).unwrap()).unwrap() };
    // Reading a coordinate from JSON can change its last binary digit.
    let same = |kept: &Value, layout: &Value| {
        let found = layout["placements"].as_array().unwrap();
        for k in kept["placements"].as_array().unwrap() {
            let p = found
                .iter()
                .find(|p| p["part_id"] == k["part_id"] && p["copy_index"] == k["copy_index"])
                .unwrap_or_else(|| panic!("{k} is missing"));
            assert_eq!(p["sheet_id"], k["sheet_id"]);
            let (a, b) = (&p["transform"], &k["transform"]);
            assert_eq!(a["mirrored"], b["mirrored"]);
            for (x, y) in [
                (&a["translation"][0], &b["translation"][0]),
                (&a["translation"][1], &b["translation"][1]),
                (&a["rotation_radians"], &b["rotation_radians"]),
            ] {
                assert!(
                    (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() < 1e-9,
                    "{k} moved"
                );
            }
        }
    };
    let checked = |out: &Path| {
        let valid = nestbolt(&[
            "validate".as_ref(),
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            out.join("request.json").as_os_str(),
            "--layout".as_ref(),
            out.join("layout.json").as_os_str(),
        ]);
        assert!(
            valid.status.success(),
            "{}",
            String::from_utf8_lossy(&valid.stderr)
        );
    };

    // Add to a layout: every placement of the first run stays, more are added.
    let (added, out) = execute(
        "added",
        &request(5, 6),
        &["--keep".as_ref(), first_layout.as_os_str()],
    );
    assert!(
        added.status.success(),
        "{}",
        String::from_utf8_lossy(&added.stderr)
    );
    let layout = read(&out.join("layout.json"));
    same(&first.layout, &layout);
    assert_eq!(layout["placements"].as_array().unwrap().len(), 11);
    let report = read(&out.join("report.json"));
    assert_eq!(report["validation"]["valid"], true);
    assert_eq!(report["validation"]["metrics"]["placed_parts"], 11);
    assert_eq!(report["repeatable"], true);
    // The saved request holds what was kept, and the separate check passes.
    same(&first.layout, &read(&out.join("request.json"))["keep"]);
    checked(&out);

    // Lock some parts and nest the rest again: the request's own keep field.
    let mut brackets = first.layout.clone();
    brackets["placements"]
        .as_array_mut()
        .unwrap()
        .retain(|p| p["part_id"] == BRACKET);
    let mut locked = request(3, 2);
    locked["keep"] = brackets.clone();
    let (again, out) = execute("locked", &locked, &[]);
    assert!(
        again.status.success(),
        "{}",
        String::from_utf8_lossy(&again.stderr)
    );
    let layout = read(&out.join("layout.json"));
    same(&brackets, &layout);
    assert_eq!(layout["placements"].as_array().unwrap().len(), 5);
    checked(&out);

    // One source of kept placements, and kept parts that are a valid layout.
    let (both, out) = execute(
        "both",
        &locked,
        &["--keep".as_ref(), first_layout.as_os_str()],
    );
    assert!(!both.status.success() && !out.exists());
    assert!(String::from_utf8_lossy(&both.stderr).contains("use one"));
    let mut stacked = locked.clone();
    stacked["keep"]["placements"][1]["transform"] =
        stacked["keep"]["placements"][0]["transform"].clone();
    let (refused, out) = execute("stacked", &stacked, &[]);
    assert!(!refused.status.success() && !out.join("layout.json").exists());
    assert!(
        String::from_utf8_lossy(&refused.stderr)
            .contains("keep is not a valid layout for this request"),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
}

/// A drawing, a sheet size and nothing else; then the run folder alone.
#[test]
fn drawings_nest_in_one_step_and_the_run_folder_is_enough() {
    let dir = temp("one-step");
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_nestbolt"))
            .args(args)
            .current_dir(&dir)
            .env("RAYON_NUM_THREADS", "1")
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    };
    let done = |args: &[&str]| {
        let (ok, stdout, stderr) = run(args);
        assert!(ok, "{args:?}: {stderr}");
        (stdout, stderr)
    };
    let refused = |args: &[&str], reason: &str| {
        let (ok, _, stderr) = run(args);
        assert!(!ok && stderr.contains(reason), "{args:?}: {stderr}");
        assert!(
            !stderr.contains("warm"),
            "refused only after a search: {stderr}"
        );
    };
    let read = |path: &str| -> Value {
        serde_json::from_slice(&fs::read(dir.join(path)).unwrap()).unwrap()
    };
    fs::copy(example("parts.svg"), dir.join("parts.svg")).unwrap();
    let nest = ["nest", "parts.svg", "--sheet", "600x400"];
    // Little work, and a minute for a slow or busy computer to do it.
    let brief = ["--seconds", "2", "--repeatable", "--time-limit", "60"];

    let (stdout, stderr) = done(
        &[
            &nest[..],
            &brief,
            &["--quantity", "2", "--quantity", "parts-2=5"],
        ]
        .concat(),
    );
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["validation"]["metrics"]["placed_parts"], 11);
    let last: Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
    assert_eq!(last["out_dir"], "parts-nested");
    let summary = last["summary"].as_str().unwrap();
    assert!(
        summary.starts_with("All 11 parts are on 1 sheet of 600"),
        "{summary}"
    );
    // The margin is the whole distance to the edge: nothing is added to it.
    let request = read("parts-nested/request.json");
    assert_eq!(request["sheets"][0]["margins_mm"]["left"], 5.0);
    assert_eq!(request["spacing_mm"], 1.0);
    assert_eq!(request["edge_spacing_mm"], 0.0);

    assert!(!summary.contains("LEFT OUT") && report["left_out"].is_null());

    // Naming parts leaves the others out, as in a request file, and says which.
    let only = [
        "--quantity",
        "parts-2=3",
        "--quantity",
        "parts-4=0",
        "--out-dir",
        "washers",
    ];
    let (stdout, stderr) = done(&[&nest[..], &brief, &only].concat());
    let report: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(report["left_out"], json!(["parts-1", "parts-3"]));
    let left_out = "LEFT OUT, since no copies were asked for: parts-1 (parts.svg), parts-3 (parts.svg). \
                    For one of each, add --quantity 1.";
    assert!(stderr.contains(left_out), "{stderr}");
    let request = read("washers/request.json");
    assert_eq!(request["parts"].as_array().unwrap().len(), 1);
    assert_eq!(request["parts"][0]["quantity"], 3);

    let (quote, _) = done(&["quote", "parts-nested"]);
    assert!(serde_json::from_str::<Value>(&quote).unwrap().is_object());
    // A machine rate without a cutting speed prices no cutting: every format says so, the CSV beside it.
    let words =
        "The cut length is not in the time or the cost. Give the cutting speed to count it.";
    for format in ["json", "markdown", "csv"] {
        let costs = ["--sheet-cost", "8", "--machine-rate", "60"];
        let run = ["quote", "parts-nested", "--format", format];
        let (quote, stderr) = done(&[&run[..], &costs].concat());
        assert_eq!(stderr.matches("cut length").count(), 1, "{stderr}");
        assert!(stderr.contains("--cut-speed MM_PER_MIN"), "{stderr}");
        assert!(stderr.contains(words), "{stderr}");
        let said = usize::from(format != "csv");
        assert_eq!(quote.matches(words).count(), said, "{quote}");
        if format == "json" {
            let quote: Value = serde_json::from_str(&quote).unwrap();
            assert_eq!(quote["warnings"], json!([words]));
            assert_eq!(quote["cut_uncounted"], true);
        }
    }
    // From three washers to all eleven parts, at one price.
    let prices = ["--cut-speed", "600", "--machine-rate", "60"];
    let quoted = |more: &[&str]| -> Value {
        serde_json::from_str(&done(&[&["quote"], more, &prices].concat()).0).unwrap()
    };
    let cost = |quote: &Value| quote["costs"]["total_cost"].as_f64().unwrap();
    let since = quoted(&["parts-nested", "--passes", "2", "--since", "washers"]);
    let (now, was) = (
        quoted(&["parts-nested"]),
        quoted(&["washers", "--passes", "2"]),
    );
    assert!((cost(&since) - 2.0 * cost(&now)).abs() < 1e-6);
    assert_eq!(since["change"]["placed_parts"], 8);
    assert_eq!(since["change"]["sheets"], 0);
    let more = since["change"]["total_cost"].as_f64().unwrap();
    assert!((more - (cost(&since) - cost(&was))).abs() < 1e-6 && more > 0.0);
    assert!(now.get("change").is_none());
    // A free leftover before the full sheet in the list does not make the earlier full sheet free.
    let mut leftover = read("washers/request.json");
    let full = leftover["sheets"][0].clone();
    leftover["sheets"] =
        json!([{"width_mm": 300, "height_mm": 200, "count": 1, "use_first": true}, full]);
    fs::write(dir.join("leftover.json"), leftover.to_string()).unwrap();
    let again = [
        "nest",
        "--library",
        "washers/library.json",
        "--request",
        "leftover.json",
        "--out-dir",
        "leftover",
    ];
    done(&[&again[..], &brief].concat());
    let prices = [
        "--stock-cost",
        "sheet-type-1=0",
        "--stock-cost",
        "sheet-type-2=60",
    ];
    let (saved, _) = done(&[&["quote", "leftover", "--since", "washers"], &prices[..]].concat());
    let saved: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["change"]["material_cost"], -60.0);
    // The other way round, nobody can say what the leftover cost then. The refusal names the option.
    let back = [
        "quote",
        "washers",
        "--since",
        "leftover",
        "--stock-cost",
        "sheet-type-1=60",
    ];
    refused(&back, "--since-stock-cost \"sheet-type-1=COST\"");
    let (saved, _) = done(&[&back[..], &["--since-stock-cost", "sheet-type-1=5"]].concat());
    let saved: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved["change"]["material_cost"], 55.0);
    done(&["offcut", "parts-nested"]);
    assert!(
        dir.join("parts-nested/offcuts/offcut-report.json")
            .is_file()
    );
    done(&["export", "parts-nested", "--out-dir", "again"]);
    assert_eq!(
        fs::read(dir.join("again/sheet-0.svg")).unwrap(),
        fs::read(dir.join("parts-nested/sheet-0.svg")).unwrap()
    );
    refused(&["quote", "again"], "again has no library.json");

    // Another run gets its own folder; a folder in use stops it before the search.
    done(&[&nest[..], &brief].concat());
    assert!(dir.join("parts-nested-2/layout.json").is_file());
    let with = |more: &[&'static str]| [&nest[..], more].concat();
    refused(
        &with(&["--out-dir", "parts-nested"]),
        "already holds a job.json",
    );
    refused(
        &with(&["--quantity", "lid=2"]),
        "the parts are parts-1 (frame), parts-2",
    );
    refused(&with(&["--fill"]), "--fill takes one part");
    refused(
        &["nest", "parts.svg", "--sheet", "600"],
        "600x400, 24x12in or 600x400x3",
    );
    refused(
        &["nest", "parts.svg", "--sheet", "50x30"],
        "parts-3 is 50.0",
    );
    refused(
        &["nest", "--library", "parts.svg", "--sheet", "600x400"],
        "nestbolt nest parts.svg",
    );
    assert!(
        !dir.join("parts-nested-3").exists(),
        "a refused nest leaves no folder"
    );
}

/// PowerShell and cmd pass `*.svg` on as it is, and a shop with one part in each file knows it by
/// the file's name.
#[test]
fn drawings_are_named_by_a_pattern_and_their_only_part_by_the_file() {
    let dir = temp("pattern");
    // Leave room for the six squares but keep the name lookup in --fill=plate
    // from having to nest hundreds of copies on a busy test runner.
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_nestbolt"))
            .args(args)
            .args(["--sheet", "120x90", "--seconds", "1"])
            .current_dir(&dir)
            .env("RAYON_NUM_THREADS", "1")
            .output()
            .unwrap();
        (out.status.success(), String::from_utf8(out.stderr).unwrap())
    };
    let drawing = |name: &str, shapes: &str| {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="90mm" height="40mm" viewBox="0 0 90 40">{shapes}</svg>"#
        );
        fs::write(dir.join(name), svg).unwrap();
    };
    let square = r#"<rect width="30" height="30"/>"#;
    drawing("plate.svg", square);
    drawing("Cover #2.SVG", square);
    drawing(
        "kit.svg",
        r#"<rect id="lid" width="30" height="30"/><rect id="plate" x="40" width="20" height="10"/>"#,
    );
    drawing("notes.txt", square);
    // The sheets of an earlier run are no drawings, though its folder ends in .svg.
    fs::create_dir(dir.join("old.svg")).unwrap();
    let every = if cfg!(windows) {
        vec!["*.svg"]
    } else {
        vec!["Cover #2.SVG", "kit.svg", "plate.svg"]
    };
    let nest = |drawings: &[&str], more: &[&str]| run(&[&["nest"], drawings, more].concat());

    let (ok, errors) = nest(
        &every,
        &[
            "--quantity",
            "Cover #2=2",
            "--quantity",
            "plate.svg=3",
            "--quantity",
            "lid=1",
            "--out-dir",
            "run",
        ],
    );
    assert!(ok, "{errors}");
    let request: Value =
        serde_json::from_slice(&fs::read(dir.join("run/request.json")).unwrap()).unwrap();
    let asked = request["parts"].as_array().unwrap().iter();
    let asked: Vec<_> = asked
        .map(|p| (p["id"].as_str().unwrap(), p["quantity"].as_u64().unwrap()))
        .collect();
    assert_eq!(asked, [("Cover #2-1", 2), ("kit-1", 1), ("plate-1", 3)]);
    assert!(
        errors.contains("LEFT OUT, since no copies were asked for: kit-2 (kit.svg)."),
        "{errors}"
    );

    // A name in the drawing comes before a file's, as it always did.
    let (ok, errors) = nest(&every, &["--fill=plate", "--out-dir", "fill"]);
    assert!(ok, "{errors}");
    let request: Value =
        serde_json::from_slice(&fs::read(dir.join("fill/request.json")).unwrap()).unwrap();
    assert_eq!(request["parts"][0]["id"], "kit-2");

    // A LightBurn project by its name too, and a `#` in a name does not end it.
    let project =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../core/tests/fixtures/lead-group.lbrn2");
    fs::copy(project, dir.join("group.lbrn2")).unwrap();
    let (ok, errors) = nest(
        &["group.lbrn2"],
        &["--quantity", "group=2", "--out-dir", "group"],
    );
    assert!(ok, "{errors}");
    let (ok, errors) = nest(&["Cover #2.SVG"], &["--quantity", "Cover =2"]);
    assert!(
        !ok && errors.contains("no part is called \"Cover \""),
        "{errors}"
    );

    let (ok, errors) = nest(&["kit.svg"], &["--quantity", "kit=2"]);
    let several = r#""kit" holds 2 parts, so name one of them: kit-1 (lid), kit-2 (plate)"#;
    assert!(!ok && errors.contains(several), "{errors}");
    #[cfg(windows)]
    for (pattern, reason) in [
        ("*.dxf", "no file matches *.dxf"),
        ("gone\\*.svg", "cannot look for *.svg in gone"),
    ] {
        let (ok, errors) = nest(&[pattern], &[]);
        assert!(!ok && errors.contains(reason), "{errors}");
    }
}

#[test]
fn fill_places_as_many_copies_as_fit() {
    let dir = temp("fill");
    let drawing = dir.join("square.svg");
    fs::write(
        &drawing,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="20mm" height="20mm" viewBox="0 0 20 20"><rect width="20" height="20"/></svg>"#,
    )
    .unwrap();
    let out = nestbolt(&[
        "nest".as_ref(),
        drawing.as_os_str(),
        "--sheet".as_ref(),
        "115x73".as_ref(),
        "--fill".as_ref(),
        "--seconds".as_ref(),
        "3".as_ref(),
        "--out-dir".as_ref(),
        dir.join("run").as_os_str(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    // 105 x 63 mm is left inside the margins: five by three squares, 1 mm apart.
    assert_eq!(report["validation"]["metrics"]["placed_parts"], 15);
    assert_eq!(report["validation"]["metrics"]["sheets_used"], 1);
}

#[test]
fn parts_go_by_their_names_in_the_drawing_and_a_failure_says_how_many_fit() {
    let dir = temp("names");
    let drawing = dir.join("kit.svg");
    fs::write(
        &drawing,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="80mm" height="20mm" viewBox="0 0 80 20"><rect id="square" width="20" height="20"/><rect id="bar" x="30" width="40" height="10"/></svg>"#,
    )
    .unwrap();
    let run = |flags: &[&str]| {
        let mut args = vec!["nest".as_ref(), drawing.as_os_str()];
        args.extend(flags.iter().map(std::ffi::OsStr::new));
        let folder = dir.join(flags[0].trim_matches('-').replace('=', "-"));
        args.extend([
            "--seconds".as_ref(),
            "2".as_ref(),
            "--out-dir".as_ref(),
            folder.as_os_str(),
        ]);
        let out = nestbolt(&args);
        let errors = String::from_utf8_lossy(&out.stderr).into_owned();
        (out.status.success(), folder, errors)
    };
    let request = |folder: &std::path::Path| -> Value {
        serde_json::from_slice(&fs::read(folder.join("request.json")).unwrap()).unwrap()
    };

    let (ok, folder, errors) = run(&["--quantity=bar=2", "--sheet", "115x73"]);
    assert!(ok, "{errors}");
    assert_eq!(request(&folder)["parts"][0]["id"], "kit-2");
    // The bar's own area sets the count to try, not the first part's.
    let (ok, folder, errors) = run(&["--fill=bar", "--sheet", "115x73"]);
    assert!(ok, "{errors}");
    assert_eq!(request(&folder)["parts"][0]["id"], "kit-2");
    let (ok, _, errors) = run(&["--fill", "--sheet", "115x73"]);
    assert!(
        !ok && errors.contains("--fill=kit-1") && errors.contains("kit-2 (bar)"),
        "{errors}"
    );
    let (ok, _, errors) = run(&["--quantity=lid=2", "--sheet", "115x73"]);
    assert!(
        !ok && errors.contains("no part is called \"lid\""),
        "{errors}"
    );

    // 15 squares fit each sheet and the area alone allows 16.
    let (ok, _, errors) = run(&["--quantity=square=32", "--sheet", "115x73x2"]);
    assert!(
        !ok && errors
            .contains("holds 30 of 32 parts; at that rate all of them take about 3 sheets"),
        "{errors}"
    );

    // One square fits each of these. Kept copies count as placed, and the time
    // is the whole budget.
    let (ok, folder, errors) = run(&["--quantity=square=2", "--sheet", "40x40x3"]);
    assert!(ok, "{errors}");
    let layout = folder.join("layout.json");
    let keep = layout.to_str().unwrap();
    let (ok, _, errors) = run(&["--quantity=square=5", "--sheet", "40x40x3", "--keep", keep]);
    let expected = "in 2 s: allow more time, more sheets or fewer parts. The best layout found \
                    holds 3 of 5 parts; at that rate all of them take about 5 sheets";
    assert!(!ok && errors.contains(expected), "{errors}");

    // Nothing to show for a fill is a failure that leaves no folder.
    let (ok, folder, errors) = run(&["--fill=square", "--sheet", "25x25"]);
    assert!(
        !ok && errors.contains("not one copy of kit-1 fits") && errors.contains("20.0 × 20.0 mm"),
        "{errors}"
    );
    assert!(!folder.exists());
    // A sheet file already in the folder is found before the search.
    let folder = dir.join("rotations--90,90");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("sheet-0.svg"), "").unwrap();
    let (ok, _, errors) = run(&["--rotations=-90,90", "--sheet", "115x73"]);
    assert!(
        !ok && errors.contains("already holds sheet-0.svg") && !errors.contains("warm"),
        "{errors}"
    );
}

#[test]
fn an_svg_part_goes_by_the_name_of_its_group_or_its_label() {
    let dir = temp("svg-names");
    let drawing = dir.join("lamp.svg");
    fs::write(&drawing, r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape" width="420mm" height="300mm" viewBox="0 0 420 300"><g fill="none" stroke="#f00">
        <g id="side"><path d="M10 10H110V210H10Z"/><circle cx="60" cy="80" r="25"/></g>
        <path id="path103" inkscape:label="ring" d="M130 10H190V70H130Z"/>
        <path id="ring-inner" inkscape:label="side" d="M210 10H250V50H210Z"/>
        <g id="foot"><rect id="side-2" x="270" y="10" width="20" height="20"/></g></g></svg>"##).unwrap();
    let nest = |quantities: &[&str], folder: &str| {
        let folder = dir.join(folder);
        let mut args = vec![
            "nest".as_ref(),
            drawing.as_os_str(),
            "--sheet".as_ref(),
            "600x400".as_ref(),
        ];
        for quantity in quantities {
            args.extend(["--quantity".as_ref(), std::ffi::OsStr::new(quantity)]);
        }
        args.extend([
            "--seconds".as_ref(),
            "1".as_ref(),
            "--out-dir".as_ref(),
            folder.as_os_str(),
        ]);
        let out = nestbolt(&args);
        let errors = String::from_utf8_lossy(&out.stderr).into_owned();
        let request = fs::read(folder.join("request.json")).map(|text| {
            let request: Value = serde_json::from_slice(&text).unwrap();
            (request["parts"].as_array().unwrap().iter())
                .map(|p| format!("{}={}", p["id"].as_str().unwrap(), p["quantity"]))
                .collect::<Vec<_>>()
        });
        (request.unwrap_or_default(), errors)
    };
    let (asked, errors) = nest(&["ring=2", "ring-inner=3", "side-2=4"], "named");
    assert_eq!(asked, ["lamp-2=2", "lamp-3=3", "lamp-4=4"], "{errors}");
    // Two parts are called side, and the message says which is which.
    let (_, errors) = nest(&["side=2"], "twice");
    assert!(
        errors.contains("several parts are called \"side\"") && errors.contains("lamp-2 (ring)"),
        "{errors}"
    );
    let (_, errors) = nest(&["lid=2"], "none");
    assert!(
        errors
            .contains("the parts are lamp-1 (side), lamp-2 (ring), lamp-3 (side), lamp-4 (side-2)"),
        "{errors}"
    );

    // What a name meant before labels, it still means: here the only part of side.svg, and not the group in lamp.svg.
    let plate = |body: &str| {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100">{body}</svg>"##
        )
    };
    let nest = |body: &str, name: &str| {
        let folder = dir.join(name);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("side.svg"), plate(body)).unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_nestbolt"))
            .args([
                "nest",
                "side.svg",
                "../lamp.svg",
                "--sheet",
                "600x400",
                "--quantity",
                "side=4",
            ])
            .args(["--seconds", "1", "--out-dir", "run"])
            .current_dir(&folder)
            .output()
            .unwrap();
        let request = fs::read_to_string(folder.join("run/request.json")).unwrap_or_default();
        (request, String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let one = r#"<rect width="50" height="30"/>"#;
    let (request, errors) = nest(one, "file-of-one");
    let request: Value = serde_json::from_str(&request).expect(&errors);
    assert_eq!(request["parts"][0]["id"], "side-1");
    let (request, errors) = nest(
        &format!(r#"{one}<rect x="60" width="50" height="30"/>"#),
        "file-of-two",
    );
    assert!(
        request.is_empty() && errors.contains("\"side\" holds 2 parts, so name one of them"),
        "{errors}"
    );
}

#[test]
fn a_run_folder_repeats_the_layout_nested_from_the_drawing() {
    let dir = temp("rerun");
    let drawing = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/public/examples/mechanical.svg");
    let (first, second) = (dir.join("first"), dir.join("second"));
    let run = |args: &[&std::ffi::OsStr], out: &std::path::Path| {
        let mut all = vec!["nest".as_ref()];
        all.extend(args);
        let budget = [
            "--repeatable",
            "--seconds",
            "2",
            "--time-limit",
            "60",
            "--out-dir",
        ];
        all.extend(budget.map(std::ffi::OsStr::new));
        all.push(out.as_os_str());
        let result = nestbolt(&all);
        let errors = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{errors}");
    };
    run(
        &[drawing.as_os_str(), "--sheet".as_ref(), "600x400".as_ref()],
        &first,
    );
    let (library, request) = (first.join("library.json"), first.join("request.json"));
    run(
        &[
            "--library".as_ref(),
            library.as_os_str(),
            "--request".as_ref(),
            request.as_os_str(),
        ],
        &second,
    );
    for file in ["job.json", "layout.json"] {
        let read = |run: &std::path::Path| fs::read(run.join(file)).unwrap();
        assert!(read(&first) == read(&second), "{file} differs");
    }
}

/// A leftover drawn on SHEET, filled first and then kept beside full sheets, and not charged for.
#[test]
fn a_leftover_is_filled_first_and_can_be_free() {
    let dir = temp("leftover");
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_nestbolt"))
            .args(args)
            .current_dir(&dir)
            .env("RAYON_NUM_THREADS", "1")
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
        )
    };
    let done = |args: &[&str]| {
        let (ok, stdout, stderr) = run(args);
        assert!(ok, "{args:?}: {stderr}");
        (stdout, stderr)
    };
    let rectangle = |layer: &str, x: f64, w: f64, h: f64| {
        let at = [(x, 0.0), (x + w, 0.0), (x + w, h), (x, h)];
        (0..4)
            .map(|i| {
                let (a, b) = (at[i], at[(i + 1) % 4]);
                format!(
                    "0\nLINE\n8\n{layer}\n10\n{}\n20\n{}\n11\n{}\n21\n{}\n",
                    a.0, a.1, b.0, b.1
                )
            })
            .collect::<String>()
    };
    let dxf = |name: &str, entities: String| {
        fs::write(
            dir.join(name),
            format!(
                "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n\
                 0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n"
            ),
        )
        .unwrap();
    };
    let text = "0\nTEXT\n8\nENGRAVE\n10\n5\n20\n5\n40\n4\n1\nNO. 7\n";
    dxf("plate.dxf", rectangle("CUT", 0.0, 60.0, 40.0) + text);
    dxf("scrap.dxf", rectangle("SHEET", 0.0, 100.0, 100.0));
    let (imported, _) = done(&["import", "plate.dxf", "scrap.dxf", "--output", "lib.json"]);
    let imported: Value = serde_json::from_str(&imported).unwrap();
    assert!(
        imported["warnings"]
            .to_string()
            .contains("left out of the exported files"),
        "{imported}"
    );
    assert_eq!(imported["sheet_outlines"][0]["id"], "scrap-sheet-1");

    let leftover =
        serde_json::json!({"id": "leftover", "from_import": "scrap-sheet-1", "count": 1});
    let full = serde_json::json!({"id": "full", "width_mm": 300, "height_mm": 200});
    let request = |name: &str, extra: Value| {
        let mut request =
            serde_json::json!({"parts": [{"id": "plate-1", "quantity": 6}], "spacing_mm": 2});
        for (key, value) in extra.as_object().unwrap() {
            request[key] = value.clone();
        }
        fs::write(dir.join(name), request.to_string()).unwrap();
    };
    request(
        "leftover.json",
        serde_json::json!({"sheets": [leftover], "mode": "fill_area"}),
    );
    request("all.json", serde_json::json!({"sheets": [leftover, full]}));
    let nest = |request: &str, out: &str, more: &[&str]| {
        let base = [
            "nest",
            "--library",
            "lib.json",
            "--request",
            request,
            "--out-dir",
            out,
            "--seconds",
            "2",
            "--repeatable",
            "--time-limit",
            "60",
        ];
        let (_, stderr) = done(&[&base[..], more].concat());
        let last: Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
        last["summary"].as_str().unwrap().to_owned()
    };
    // Every part fits on one full sheet, so the leftover stays, and the summary says so.
    let summary = nest("all.json", "plain", &[]);
    assert!(
        summary.ends_with(" Not used: leftover (100 × 100 mm)."),
        "{summary}"
    );

    nest("leftover.json", "step1", &[]);
    let summary = nest("all.json", "step2", &["--keep", "step1/layout.json"]);
    assert!(
        summary.starts_with("All 6 parts are on 2 sheets"),
        "{summary}"
    );
    assert!(!summary.contains("Not used"), "{summary}");

    // The same in one run.
    let mut first = leftover.clone();
    first["use_first"] = true.into();
    request("first.json", serde_json::json!({"sheets": [first, full]}));
    let summary = nest("first.json", "one-run", &[]);
    assert!(
        summary.starts_with("All 6 parts are on 2 sheets"),
        "{summary}"
    );

    let material = |more: &[&str]| {
        let (quote, stderr) = done(&[&["quote", "step2", "--sheet-cost", "38"], more].concat());
        let quote: Value = serde_json::from_str(&quote).unwrap();
        (
            quote["costs"]["gross_material_cost"].as_f64().unwrap(),
            stderr,
        )
    };
    let (cost, stderr) = material(&[]);
    assert_eq!(cost, 76.0);
    assert!(stderr.contains("--stock-cost leftover=0"), "{stderr}");
    assert_eq!(
        material(&["--stock-cost", "leftover=0"]),
        (38.0, String::new())
    );
    // A free leftover, and nothing said of the full sheet: every format says so, the CSV beside it.
    let words = "1 sheet has no price and is not in the total: 1 of 300 × 200 mm (full).";
    for format in ["json", "markdown", "csv"] {
        let free = ["quote", "step2", "--stock-cost", "leftover=0"];
        let (quote, stderr) = done(&[&free[..], &["--format", format]].concat());
        assert!(stderr.contains(words), "{stderr}");
        assert_eq!(quote.contains(words), format != "csv", "{quote}");
    }
    let (quote, stderr) = done(&["quote", "step2", "--cut-speed", "600"]);
    assert!(!quote.contains("no price") && stderr.is_empty(), "{stderr}");
    for (wrong, reason) in [
        ("scrap=0", "this job has leftover, full"),
        ("leftover", "give a stock id and its cost"),
        ("leftover=-4", "nonnegative"),
    ] {
        let (ok, _, stderr) = run(&["quote", "step2", "--stock-cost", wrong]);
        assert!(!ok && stderr.contains(reason), "{wrong}: {stderr}");
    }
}

/// `--offcut-line` on nest and export: its own layer, the report, the summary, and an offcut
/// file that is what the line cuts off. A part larger than the sheet's rest gets no line.
#[test]
fn an_offcut_line_separates_what_is_left() {
    let dir = temp("offcut-line");
    fs::write(
        dir.join("plate.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100"><path id="plate" d="M0 0H200V100H0Z"/></svg>"#,
    )
    .unwrap();
    let library = import(&dir, &[dir.join("plate.svg")]);
    let request = dir.join("request.json");
    fs::write(
        &request,
        json!({"parts": [{"id": "plate-1", "quantity": 2, "rotations": {"kind": "list", "degrees": [0]}}],
            "sheets": [{"width_mm": 300, "height_mm": 500}], "spacing_mm": 2, "edge_spacing_mm": 1})
        .to_string(),
    )
    .unwrap();
    let nested = dir.join("nested");
    let run = |args: &[&str]| {
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
        let out = nestbolt(&args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    };
    let path = |p: &Path| p.to_str().unwrap().to_owned();
    let out = run(&[
        "nest",
        "--library",
        &path(&library),
        "--request",
        &path(&request),
        "--out-dir",
        &path(&nested),
        "--seconds",
        "1",
        "--threads",
        "1",
        "--offcut-line",
        "stepped",
        "--offcut-gap",
        "10",
    ]);
    let report: Value =
        serde_json::from_slice(&fs::read(nested.join("report.json")).unwrap()).unwrap();
    let line = &report["offcut_lines"][0];
    assert_eq!(line["gap_mm"], 10.0);
    assert!(line["paths_mm"][0].as_array().unwrap().len() >= 2, "{line}");
    let told = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(told.contains("The offcut line leaves"), "{told}");
    let saved: Value =
        serde_json::from_slice(&fs::read(nested.join("request.json")).unwrap()).unwrap();
    assert_eq!(
        saved["offcut_line"],
        json!({"shape": "stepped", "gap_mm": 10.0})
    );
    let svg = fs::read_to_string(nested.join("sheet-0.svg")).unwrap();
    assert!(svg.contains(r#"<g id="OFFCUT""#));

    // Another line for the same layout, without a new nest.
    let again = dir.join("again");
    let out = run(&[
        "export",
        &path(&nested),
        "--out-dir",
        &path(&again),
        "--offcut-line",
        "straight",
    ]);
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(said.contains("The offcut line leaves 300 × "), "{said}");
    let dxf = fs::read_to_string(again.join("sheet-0.dxf")).unwrap();
    assert_eq!(
        dxf.matches("AcDbLine\n").count(),
        1,
        "the plates are polylines"
    );
    // The offcut file is what the run's own line cuts off, or the one of that export.
    let offcut = |to: &str, more: &[&str]| -> Value {
        let to = path(&dir.join(to));
        let nested = path(&nested);
        let args = [&["offcut", &nested, "--out-dir", &to], more].concat();
        let told: Value = serde_json::from_slice(&run(&args).stdout).unwrap();
        told["report"]["remnants"][0]["area_mm2"].clone()
    };
    let near = |a: &Value, b: f64| (a.as_f64().unwrap() - b).abs() < 1.0;
    let own = line["pieces"][0]["area_mm2"].as_f64().unwrap();
    assert!(near(&offcut("left", &[]), own));
    let exported: Value = serde_json::from_str(said.lines().last().unwrap()).unwrap();
    let straight = &exported["offcut_lines"][0]["pieces"][0]["area_mm2"];
    let flags = ["--offcut-line", "straight"];
    assert!(near(
        &offcut("left-straight", &flags),
        straight.as_f64().unwrap()
    ));
    assert!(!near(straight, own));
    let cut = |more: &[&str]| {
        let quote = run(&[&["quote", &path(&nested)], more].concat());
        let quote: Value = serde_json::from_slice(&quote.stdout).unwrap();
        quote["quote"]["net_cut_length_mm"]
            .as_f64()
            .or(quote["net_cut_length_mm"].as_f64())
            .unwrap()
    };
    let lengths = [
        &line["length_mm"],
        &exported["offcut_lines"][0]["length_mm"],
    ];
    let [stepped, straight] = lengths.map(|v| v.as_f64().unwrap());
    assert!((cut(&[]) - cut(&flags) - stepped + straight).abs() < 1e-3);

    let refused = nestbolt(&[
        "export".as_ref(),
        nested.as_os_str(),
        "--out-dir".as_ref(),
        dir.join("no").as_os_str(),
        "--offcut-line".as_ref(),
        "straight".as_ref(),
        "--offcut-gap".as_ref(),
        "0".as_ref(),
    ]);
    assert!(!refused.status.success() && !dir.join("no").exists());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("from 0.1 to 1000 mm"));
}

/// `--skeleton-cuts` on nest, export, offcut and quote: its own layer, the report, the summary,
/// the price, and no offcut file of a sheet that is cut up.
#[test]
fn skeleton_cuts_break_up_the_scrap() {
    let dir = temp("skeleton-cuts");
    fs::write(
        dir.join("plate.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="200mm" height="100mm" viewBox="0 0 200 100"><path id="plate" d="M0 0H200V100H0Z"/></svg>"#,
    )
    .unwrap();
    let library = import(&dir, &[dir.join("plate.svg")]);
    let request = dir.join("request.json");
    fs::write(
        &request,
        json!({"parts": [{"id": "plate-1", "quantity": 2, "rotations": {"kind": "list", "degrees": [0]}}],
            "sheets": [{"width_mm": 300, "height_mm": 500}], "spacing_mm": 2, "edge_spacing_mm": 1})
        .to_string(),
    )
    .unwrap();
    let nested = dir.join("nested");
    let run = |args: &[&str]| {
        let args: Vec<&std::ffi::OsStr> = args.iter().map(|a| a.as_ref()).collect();
        let out = nestbolt(&args);
        let said = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{said}");
        (out.stdout, said)
    };
    let path = |p: &Path| p.to_str().unwrap().to_owned();
    let read = |file: &Path| -> Value { serde_json::from_slice(&fs::read(file).unwrap()).unwrap() };
    let (_, told) = run(&[
        "nest",
        "--library",
        &path(&library),
        "--request",
        &path(&request),
        "--out-dir",
        &path(&nested),
        "--seconds",
        "1",
        "--threads",
        "1",
        "--skeleton-cuts",
        "5",
    ]);
    let plan = &read(&nested.join("report.json"))["skeleton_cuts"];
    assert_eq!(
        (&plan["pieces"], &plan["kerf_mm"]),
        (&json!(5), &json!(0.3))
    );
    let sheet = &plan["sheets"][0];
    assert_eq!(sheet["piece_height_mm"], 100.0);
    assert_eq!(
        sheet["count"].as_u64().unwrap() as usize,
        sheet["cuts_mm"].as_array().unwrap().len()
    );
    assert!(
        told.contains("divide the scrap of sheet-0 into 5 pieces of up to 300 × 100 mm"),
        "{told}"
    );
    assert!(
        told.contains("for a cut 0.3 mm wide and end 0.225 mm before the parts"),
        "{told}"
    );
    assert!(!told.contains("kept as an offcut"), "{told}");
    let saved = &read(&nested.join("request.json"))["skeleton_cuts"];
    assert_eq!(saved, &json!({"direction": "horizontal", "pieces": 5}));
    let svg = fs::read_to_string(nested.join("sheet-0.svg")).unwrap();
    assert!(svg.contains(r#"<g id="SKELETON""#));

    // Other cuts for the same layout, without a new nest.
    let again = dir.join("again");
    let flags = [
        "--skeleton-cuts",
        "3",
        "--skeleton-direction",
        "vertical",
        "--skeleton-kerf",
        "1",
        "--offcut-line",
        "straight",
    ];
    let (_, said) = run(&[
        &["export", &path(&nested), "--out-dir", &path(&again)],
        &flags[..],
    ]
    .concat());
    assert!(said.contains("into 3 pieces of up to 100 × "), "{said}");
    let dxf = fs::read_to_string(again.join("sheet-0.dxf")).unwrap();
    assert!(dxf.rfind("\nSKELETON\n") < dxf.rfind("\nOFFCUT\n"));

    // Other pieces for the same machine: its width of cut stays.
    let wide = dir.join("wide");
    let export = |from: &Path, to: &Path, flags: &[&str]| {
        run(&[&["export", &path(from), "--out-dir", &path(to)], flags].concat()).1
    };
    let mut own = read(&nested.join("request.json"));
    own["skeleton_cuts"]["kerf_mm"] = json!(1.5);
    fs::create_dir(&wide).unwrap();
    for file in ["library.json", "layout.json"] {
        fs::copy(nested.join(file), wide.join(file)).unwrap();
    }
    fs::write(wide.join("request.json"), own.to_string()).unwrap();
    let said = export(&wide, &dir.join("wide-3"), &["--skeleton-cuts", "3"]);
    assert!(
        said.contains("into 3 pieces") && said.contains("for a cut 1.5 mm wide"),
        "{said}"
    );
    // Or another width of cut alone. A run without cuts has to be told how many pieces.
    let said = export(&wide, &dir.join("wide-2"), &["--skeleton-kerf", "2"]);
    assert!(
        said.contains("into 5 pieces") && said.contains("for a cut 2 mm wide"),
        "{said}"
    );
    own["skeleton_cuts"] = Value::Null;
    fs::write(wide.join("request.json"), own.to_string()).unwrap();
    let alone = nestbolt(&[
        "quote".as_ref(),
        wide.as_os_str(),
        "--skeleton-kerf".as_ref(),
        "2".as_ref(),
    ]);
    assert!(!alone.status.success());
    assert!(String::from_utf8_lossy(&alone.stderr).contains("add --skeleton-cuts"));

    let offcuts = |to: &str, flags: &[&str]| {
        let to = path(&dir.join(to));
        let (out, _) = run(&[
            &[
                "offcut",
                &path(&nested),
                "--mode",
                "exact",
                "--out-dir",
                &to,
            ],
            flags,
        ]
        .concat());
        serde_json::from_slice::<Value>(&out).unwrap()["report"].clone()
    };
    let none = offcuts("none", &[]);
    assert_eq!(
        (&none["remnants"], &none["cut_up"]),
        (&json!([]), &json!(["sheet-0"]))
    );
    let kept = offcuts("kept", &flags);
    assert_eq!(kept["remnants"].as_array().unwrap().len(), 1);
    let quote = |flags: &[&str]| {
        let (out, _) = run(&[
            &[
                "quote",
                &path(&nested),
                "--sheet-cost",
                "10",
                "--credit-offcut",
            ],
            flags,
        ]
        .concat());
        serde_json::from_slice::<Value>(&out).unwrap()
    };
    let (own, line) = (quote(&[]), quote(&flags));
    let credit = |q: &Value| q["costs"]["offcut_credit"].as_f64().unwrap();
    assert!(credit(&own) == 0.0 && credit(&line) > 0.0, "{own} {line}");
    assert_eq!(own["skeleton_cuts"]["cuts"], sheet["count"]);

    let refused = nestbolt(&[
        "export".as_ref(),
        nested.as_os_str(),
        "--out-dir".as_ref(),
        dir.join("no").as_os_str(),
        "--skeleton-cuts".as_ref(),
        "1".as_ref(),
    ]);
    assert!(!refused.status.success() && !dir.join("no").exists());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("pieces must be from 2 to 50"));
}

#[test]
fn a_run_with_leads_says_that_it_checks_them_after_the_search() {
    let dir = temp("leads-stage");
    let stages = |leads: &[&str], out: &str| -> Vec<String> {
        let (drawing, out) = (example("parts.svg"), dir.join(out));
        let mut args: Vec<&std::ffi::OsStr> = vec!["nest".as_ref(), drawing.as_os_str()];
        args.extend(["--out-dir".as_ref(), out.as_os_str()]);
        let more = "--sheet 1000x1000 --seconds 1 --repeatable --time-limit 30".split(' ');
        args.extend(more.chain(leads.iter().copied()).map(std::ffi::OsStr::new));
        let run = nestbolt(&args);
        let said = String::from_utf8_lossy(&run.stderr).into_owned();
        assert!(run.status.success(), "{said}");
        said.lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .map(|line| line["stage"].as_str().unwrap().to_owned())
            .collect()
    };
    let with = stages(&["--kerf", "0.2", "--lead-in"], "with");
    assert_eq!(with[with.len() - 2..], ["leads", "done"], "{with:?}");
    let without = stages(&[], "without");
    assert!(!without.contains(&"leads".into()), "{without:?}");
}
